//! Scalanie trójstronne: wersja bazowa, lokalna i z serwera.
//!
//! Scalamy cały plik albo nic. Znaczników konfliktu nigdy nie zapisujemy
//! w plikach: gdy czegokolwiek nie da się bezpiecznie połączyć, wynikiem
//! jest konflikt, a silnik zachowuje obie wersje.
//!
//! Moduł nie używa plików, sieci ani zegara.

mod canvas;
mod config;
mod object;
mod text;

use crate::path::{SyncPath, VAULT_TOML};

pub use text::merge_lines;

/// Większych plików nie scalamy (i nie wczytujemy w całości do pamięci).
pub const MAX_MERGE_SIZE: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Merge {
    Merged(Vec<u8>),
    /// Powód, pokazywany użytkownikowi.
    Conflict(String),
}

type Result<T> = std::result::Result<T, String>;

/// Czy pliki tego typu i rozmiaru da się scalać.
pub fn is_mergeable(path: &SyncPath, size: u64) -> bool {
    if size > MAX_MERGE_SIZE || path.in_conflicts() {
        return false;
    }
    let ext = path.stem_ext().1.to_lowercase();
    path.as_str() == VAULT_TOML || matches!(ext.as_str(), "md" | "txt" | "canvas")
}

pub fn merge(path: &SyncPath, base: &[u8], local: &[u8], remote: &[u8]) -> Merge {
    if local == remote || base == remote {
        return Merge::Merged(local.to_vec());
    }
    if base == local {
        return Merge::Merged(remote.to_vec());
    }
    if [base, local, remote].iter().any(|c| !is_mergeable(path, c.len() as u64)) {
        return Merge::Conflict("plików tego typu lub rozmiaru nie łączymy automatycznie".into());
    }
    match merge_text(path, base, local, remote) {
        Ok(text) => Merge::Merged(text.into_bytes()),
        Err(reason) => Merge::Conflict(reason),
    }
}

fn merge_text(path: &SyncPath, base: &[u8], local: &[u8], remote: &[u8]) -> Result<String> {
    let utf8 = |b| std::str::from_utf8(b).map_err(|_| "plik nie jest tekstem UTF-8".to_string());
    let (base, local, remote) = (utf8(base)?, utf8(local)?, utf8(remote)?);

    if path.as_str() == VAULT_TOML {
        return config::merge(base, local, remote);
    }
    match path.stem_ext().1.to_lowercase().as_str() {
        "canvas" => canvas::merge(base, local, remote),
        // Wystarczy, że jedna wersja wygląda na obiekt: wtedy wszystkie muszą nim być.
        "md" if [base, local, remote].iter().any(|s| object::has_frontmatter(s)) => {
            object::merge(base, local, remote)
        }
        _ => merge_lines(base, local, remote).ok_or_else(|| "zmieniono te same albo sąsiednie linie".into()),
    }
}

/// Zwykła reguła trójstronna. `Err` = obie strony zmieniły wartość różnie.
fn three_way<T: PartialEq>(base: T, local: T, remote: T) -> std::result::Result<T, ()> {
    if local == remote || local == base {
        Ok(remote)
    } else if remote == base {
        Ok(local)
    } else {
        Err(())
    }
}

/// Kolejność `primary` uzupełniona o elementy tylko z `secondary`: każdy
/// trafia za swojego poprzednika. Zostają tylko elementy z `keep`.
fn interleave(primary: &[&str], secondary: &[&str], keep: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = primary.iter().filter(|k| keep(k)).map(|k| k.to_string()).collect();
    let mut at = 0;
    for k in secondary {
        if let Some(i) = out.iter().position(|o| o == k) {
            at = i + 1;
        } else if keep(k) {
            out.insert(at, k.to_string());
            at += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> SyncPath {
        SyncPath::new(s).unwrap()
    }

    #[test]
    fn one_sided_changes_never_need_parsing() {
        let path = p("projects/a/x.jpg");
        assert_eq!(merge(&path, b"1", b"1", b"\xff"), Merge::Merged(b"\xff".to_vec()));
        assert_eq!(merge(&path, b"1", b"\xfe", b"1"), Merge::Merged(b"\xfe".to_vec()));
        assert_eq!(merge(&path, b"1", b"2", b"2"), Merge::Merged(b"2".to_vec()));
        assert!(matches!(merge(&path, b"1", b"2", b"3"), Merge::Conflict(_)));
    }

    #[test]
    fn only_small_text_is_mergeable() {
        assert!(is_mergeable(&p("AGENTS.md"), 10));
        assert!(is_mergeable(&p("projects/a/x.MD"), MAX_MERGE_SIZE));
        assert!(!is_mergeable(&p("projects/a/x.md"), MAX_MERGE_SIZE + 1));
        assert!(!is_mergeable(&p(".titanium/conflicts/x/other.md"), 1));
        assert!(!is_mergeable(&p("projects/a/x.pdf"), 1));
        assert!(matches!(merge(&p("inbox/a.txt"), b"a", b"\xff", b"b"), Merge::Conflict(_)));
    }

    #[test]
    fn plain_text_is_merged_by_lines() {
        let m = merge(&p("AGENTS.md"), b"1\n2\n3\n", b"L\n2\n3\n", b"1\n2\nR\n");
        assert_eq!(m, Merge::Merged(b"L\n2\nR\n".to_vec()));
    }

    #[test]
    fn interleave_keeps_both_orders() {
        let all = |_: &str| true;
        assert_eq!(interleave(&["a", "b", "c"], &["x", "a", "y", "z", "c"], all), ["x", "a", "y", "z", "b", "c"]);
        assert_eq!(interleave(&["a", "b"], &["a", "c", "b"], |k| k != "a"), ["c", "b"]);
    }
}
