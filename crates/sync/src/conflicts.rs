//! Przeglądanie i rozwiązywanie konfliktów zapisanych w vaulcie.
//!
//! Każda decyzja dotyczy dokładnie tych wersji, które użytkownik widział
//! (`seen`). Najpierw zapisujemy główny plik, a dopiero potem pliki konfliktu
//! trafiają do kosza. Po przerwaniu konflikt po prostu zostaje.

use crate::disk::DiskFs;
use crate::engine::vault_id;
use crate::fs::{Outcome, Scan, VaultFs};
use crate::hash::{Hash, Hasher};
use crate::path::{SyncPath, CONFLICTS, VAULT_TOML};
use crate::protocol::Blob;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Read};
use titanium_core::frontmatter;

/// Większych plików i danych binarnych nie pokazujemy jako tekst.
const MAX_TEXT: u64 = 1024 * 1024;
const MAX_INFO: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Edited,
    /// Usunięty na urządzeniu, które zapisało konflikt, a zmieniony gdzie indziej.
    DeletedHere,
    /// Zmieniony na urządzeniu, które zapisało konflikt, a usunięty gdzie indziej.
    DeletedThere,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Conflict {
    pub id: String,
    /// `None`, gdy opisu brakuje (może się jeszcze pobierać) albo jest zły.
    pub info: Option<Info>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub path: SyncPath,
    pub kind: Kind,
    pub reason: String,
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Version {
    pub file: SyncPath,
    pub size: u64,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Details {
    pub id: String,
    pub info: Info,
    /// Plik pod zwykłą ścieżką. `None` = nie istnieje.
    pub current: Option<Version>,
    /// Zachowane wersje. Zwykle jedna, a przy usunięciu może nie być żadnej.
    pub others: Vec<Version>,
    pub base: Option<Version>,
    /// Oznaczenie tych wersji. Trzeba je podać przy rozwiązywaniu.
    pub seen: String,
    /// Czy drugą wersję można zapisać obok jako osobny plik.
    pub can_keep_both: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "choice", rename_all = "snake_case")]
pub enum Choice {
    /// Zostaje plik pod zwykłą ścieżką.
    Current,
    /// Zachowana wersja zastępuje plik.
    Other { file: SyncPath },
    /// Ręcznie połączona treść zastępuje plik.
    Text { text: String },
    /// Zachowane wersje dostają własne nazwy obok pliku.
    KeepBoth,
    /// Plik jednak ma zniknąć (tylko konflikt z usunięciem).
    Delete,
}

#[derive(Debug, thiserror::Error)]
pub enum ConflictError {
    #[error("pliki zmieniły się w międzyczasie, porównaj wersje jeszcze raz")]
    Changed,
    #[error("{0}")]
    Refused(String),
    #[error("błąd plików vaulta: {0}")]
    Files(#[from] io::Error),
}

type Result<T> = std::result::Result<T, ConflictError>;

fn refused(message: &str) -> ConflictError {
    ConflictError::Refused(message.into())
}

/// Konflikty w vaulcie, także te bez czytelnego opisu.
pub fn list(fs: &mut DiskFs) -> Result<Vec<Conflict>> {
    let scan = fs.scan_conflicts()?;
    let mut found: BTreeMap<String, Option<Info>> = BTreeMap::new();
    for (path, blob) in &scan.files {
        let id = path.dir().rsplit('/').next().unwrap_or_default().to_string();
        let info = found.entry(id).or_default();
        if path.name() == "conflict.json" {
            *info = read_info(fs, path, blob)?;
        }
    }
    Ok(found.into_iter().map(|(id, info)| Conflict { id, info }).collect())
}

pub fn read(fs: &mut DiskFs, id: &str) -> Result<Details> {
    Ok(load(fs, id)?.details)
}

/// Wersje konfliktu razem z dokładną treścią plików.
struct Loaded {
    details: Details,
    current: Option<Blob>,
    /// Pliki z folderu konfliktu. Opis jest na końcu.
    files: Vec<(SyncPath, Blob)>,
}

fn load(fs: &mut DiskFs, id: &str) -> Result<Loaded> {
    let scan = fs.scan_conflicts()?;
    let dir = format!("{CONFLICTS}/{id}");
    if scan.held.iter().any(|held| held.starts_with(&crate::path::key(&dir))) {
        return Err(refused("nie można teraz odczytać wszystkich plików tego konfliktu"));
    }
    let Scan { files, .. } = scan;
    let mut files: Vec<_> = files.into_iter().filter(|(p, _)| p.dir() == dir).collect();
    files.sort_by_key(|(p, _)| p.name() == "conflict.json");
    let info = match files.last() {
        Some((path, blob)) if path.name() == "conflict.json" => read_info(fs, path, blob)?,
        Some(_) => None,
        None => return Err(refused("ten konflikt jest już rozwiązany")),
    };
    let info = info.ok_or_else(|| refused("opis konfliktu jeszcze się pobiera albo jest uszkodzony"))?;

    let current = blob_at(fs, &info.path)?;
    let mut h = Hasher::new();
    h.field(current.as_ref().map_or("", |b| b.hash.as_str()).as_bytes());
    for (path, blob) in &files {
        h.field(path.as_str().as_bytes());
        h.field(blob.hash.as_str().as_bytes());
    }
    let seen = h.finish().as_str().to_string();

    let current_version = match &current {
        Some(blob) => Some(version(fs, &info.path, blob)?),
        None => None,
    };
    let (mut others, mut base) = (Vec::new(), None);
    for (path, blob) in &files {
        match path.name() {
            name if name.starts_with("other") => others.push(version(fs, path, blob)?),
            name if name.starts_with("base") && base.is_none() => base = Some(version(fs, path, blob)?),
            _ => {}
        }
    }
    let object = info.path.stem_ext().1.eq_ignore_ascii_case("md");
    let can_keep_both = !others.is_empty() && current.is_some() && !object && info.path.is_content();
    let details =
        Details { id: id.into(), info, current: current_version, others, base, seen, can_keep_both };
    Ok(Loaded { details, current, files })
}

pub fn resolve(fs: &mut DiskFs, id: &str, seen: &str, choice: Choice) -> Result<()> {
    let Loaded { details, current, files } = load(fs, id)?;
    if details.seen != seen {
        return Err(ConflictError::Changed);
    }
    let path = &details.info.path;
    let deleted = matches!(details.info.kind, Kind::DeletedHere | Kind::DeletedThere);
    if !deleted && details.others.is_empty() {
        return Err(refused("druga wersja nie jest jeszcze pobrana, poczekaj na synchronizację"));
    }
    match choice {
        Choice::Current if current.is_none() && !deleted => {
            return Err(refused("pliku już nie ma, wybierz zachowaną wersję"));
        }
        Choice::Current => {}
        Choice::Other { file } => {
            let Some((_, blob)) = files.iter().find(|(p, _)| *p == file && p.name().starts_with("other")) else {
                return Err(refused("nie ma takiej wersji"));
            };
            if current.as_ref() != Some(blob) {
                copy(fs, &file, blob, path, current.as_ref())?;
            }
        }
        Choice::Text { text } => {
            check_text(&details, &text)?;
            let blob = Blob { hash: Hash::of(text.as_bytes()), size: text.len() as u64 };
            if current.as_ref() != Some(&blob) {
                let staged = fs.stage(&blob, &mut |out| out.write_all(text.as_bytes()))?;
                done(fs.put(path, staged, current.as_ref())?)?;
            }
        }
        Choice::KeepBoth if !details.can_keep_both => {
            return Err(refused("tego pliku nie można zachować w dwóch kopiach"));
        }
        Choice::KeepBoth => {
            for other in &details.others {
                if let Some((file, blob)) = files.iter().find(|(p, _)| *p == other.file) {
                    if current.as_ref() != Some(blob) {
                        keep_copy(fs, file, blob, path)?;
                    }
                }
            }
        }
        Choice::Delete if !deleted => return Err(refused("ten konflikt nie dotyczy usunięcia")),
        Choice::Delete => {
            if let Some(blob) = &current {
                done(fs.remove(path, blob)?)?;
            }
        }
    }
    for (path, blob) in &files {
        done(fs.remove(path, blob)?)?;
    }
    Ok(())
}

fn done(outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Done => Ok(()),
        Outcome::Changed => Err(ConflictError::Changed),
    }
}

fn copy(fs: &mut DiskFs, from: &SyncPath, blob: &Blob, to: &SyncPath, expected: Option<&Blob>) -> Result<()> {
    let mut source = fs.open(from)?;
    let staged = fs.stage(blob, &mut |out| io::copy(&mut source, out).map(drop)).map_err(|e| match e.kind() {
        ErrorKind::InvalidData => ConflictError::Changed,
        _ => e.into(),
    })?;
    done(fs.put(to, staged, expected)?)
}

/// Zapisuje wersję obok pliku pod pierwszą wolną nazwą.
fn keep_copy(fs: &mut DiskFs, from: &SyncPath, blob: &Blob, original: &SyncPath) -> Result<()> {
    let (stem, ext) = original.stem_ext();
    let ext = if ext.is_empty() { String::new() } else { format!(".{ext}") };
    for n in 2..100 {
        let name = format!("{}/{stem} ({n}){ext}", original.dir());
        let path = SyncPath::new(&name).map_err(|_| refused("za długa nazwa drugiej wersji"))?;
        match copy(fs, from, blob, &path, None) {
            Err(ConflictError::Changed) if blob_at(fs, from)?.as_ref() == Some(blob) => continue,
            result => return result,
        }
    }
    Err(refused("nie ma wolnej nazwy dla drugiej wersji"))
}

/// Ręczne połączenie nie może zepsuć pliku ani zmienić go w inny obiekt.
fn check_text(details: &Details, text: &str) -> Result<()> {
    let versions = || details.current.iter().chain(&details.others).filter_map(|v| v.text.as_deref());
    if versions().next().is_none() {
        return Err(refused("tego pliku nie można edytować jako tekst"));
    }
    if details.info.path.as_str() == VAULT_TOML {
        let id = versions().find_map(|v| vault_id(v.as_bytes()));
        if id.is_none() || vault_id(text.as_bytes()) != id {
            return Err(refused("nie można zmienić identyfikatora vaulta"));
        }
    }
    match details.info.path.stem_ext().1.to_ascii_lowercase().as_str() {
        "md" => {
            if let Some((old, _)) = versions().find_map(|v| frontmatter::parse(v).ok()) {
                let (new, _) = frontmatter::parse(text)
                    .map_err(|e| ConflictError::Refused(format!("niepoprawne pola na początku pliku: {e}")))?;
                if new.id != old.id || new.object_type != old.object_type {
                    return Err(refused("nie można zmienić pól id i type"));
                }
            }
        }
        "canvas" if !serde_json::from_str::<serde_json::Value>(text).is_ok_and(|v| v.is_object()) => {
            return Err(refused("tablica nie jest poprawnym plikiem JSON"));
        }
        _ => {}
    }
    Ok(())
}

fn blob_at(fs: &mut DiskFs, path: &SyncPath) -> Result<Option<Blob>> {
    match fs.open(path) {
        Ok(mut file) => {
            let (hash, size) = Hash::of_reader(&mut file)?;
            Ok(Some(Blob { hash, size }))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn read_info(fs: &mut DiskFs, path: &SyncPath, blob: &Blob) -> Result<Option<Info>> {
    if blob.size > MAX_INFO {
        return Ok(None);
    }
    let Some(content) = content(fs, path, blob)? else {
        return Err(ConflictError::Changed);
    };
    // Opis mógł przyjść z serwera. `SyncPath` nie wyjdzie poza vault.
    Ok(serde_json::from_slice::<Info>(&content).ok().filter(|info| !info.path.in_conflicts()))
}

fn version(fs: &mut DiskFs, path: &SyncPath, blob: &Blob) -> Result<Version> {
    let mut text = None;
    if blob.size <= MAX_TEXT {
        let content = content(fs, path, blob)?.ok_or(ConflictError::Changed)?;
        text = String::from_utf8(content).ok().filter(|t| !t.contains('\0'));
    }
    Ok(Version { file: path.clone(), size: blob.size, text })
}

/// Treść pliku albo `None`, jeśli nie jest już taka jak `blob`.
fn content(fs: &mut DiskFs, path: &SyncPath, blob: &Blob) -> Result<Option<Vec<u8>>> {
    let mut content = Vec::new();
    fs.open(path)?.take(blob.size + 1).read_to_end(&mut content)?;
    Ok((Hash::of(&content) == blob.hash).then_some(content))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs as files;
    use std::path::PathBuf;
    use std::sync::Arc;
    use ulid::Ulid;

    const ID: &str = "0123456789abcdef";

    struct Dir(PathBuf);

    impl Dir {
        fn new(path: &str, kind: &str) -> Self {
            let dir = Self(std::env::temp_dir().join(format!("tw-conflicts-{}", Ulid::new())));
            let info = serde_json::json!({
                "format": 1, "path": path, "kind": kind, "reason": "powód", "device_id": "mac", "base": null,
            });
            dir.write(&format!("{CONFLICTS}/{ID}/conflict.json"), &info.to_string());
            dir
        }

        fn write(&self, rel: &str, content: &str) {
            let full = self.0.join("vault").join(rel);
            files::create_dir_all(full.parent().unwrap()).unwrap();
            files::write(full, content).unwrap();
        }

        fn other(&self, name: &str, content: &str) -> SyncPath {
            let rel = format!("{CONFLICTS}/{ID}/{name}");
            self.write(&rel, content);
            SyncPath::new(&rel).unwrap()
        }

        fn read(&self, rel: &str) -> Option<String> {
            files::read_to_string(self.0.join("vault").join(rel)).ok()
        }

        fn fs(&self) -> DiskFs {
            DiskFs::attach(self.0.join("vault"), self.0.join("recovery"), Arc::default(), 1 << 20).unwrap()
        }

        fn resolve(&self, choice: Choice) -> Result<()> {
            let seen = read(&mut self.fs(), ID)?.seen;
            resolve(&mut self.fs(), ID, &seen, choice)
        }

        fn open(&self) -> usize {
            list(&mut self.fs()).unwrap().len()
        }

        /// Treści, które można odzyskać z kosza albo z folderu odzyskiwania.
        fn recoverable(&self, text: &str) -> bool {
            [self.0.join("recovery"), self.0.join("vault/.titanium/trash")].iter().any(|dir| {
                files::read_dir(dir).into_iter().flatten().flatten().any(|e| {
                    files::read_to_string(e.path()).is_ok_and(|t| t == text)
                })
            })
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = files::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn chosen_version_wins_and_the_rest_is_recoverable() {
        let dir = Dir::new("inbox/a.txt", "edited");
        dir.write("inbox/a.txt", "serwer");
        let other = dir.other("other.txt", "moja");
        let details = read(&mut dir.fs(), ID).unwrap();
        assert_eq!(details.current.unwrap().text.as_deref(), Some("serwer"));
        assert_eq!(details.others[0].text.as_deref(), Some("moja"));
        dir.resolve(Choice::Other { file: other }).unwrap();
        assert_eq!(dir.read("inbox/a.txt").as_deref(), Some("moja"));
        assert_eq!(dir.open(), 0);
        assert!(dir.recoverable("serwer") && dir.recoverable("moja"));

        let dir = Dir::new("inbox/a.txt", "edited");
        dir.write("inbox/a.txt", "serwer");
        dir.other("other.txt", "moja");
        dir.resolve(Choice::Current).unwrap();
        assert_eq!(dir.read("inbox/a.txt").as_deref(), Some("serwer"));
        assert!(dir.open() == 0 && dir.recoverable("moja"));
    }

    #[test]
    fn unseen_changes_stop_the_decision() {
        for late in ["inbox/a.txt", ".titanium/conflicts/0123456789abcdef/other-abc.txt"] {
            let dir = Dir::new("inbox/a.txt", "edited");
            dir.write("inbox/a.txt", "serwer");
            let other = dir.other("other.txt", "moja");
            let seen = read(&mut dir.fs(), ID).unwrap().seen;
            dir.write(late, "nowsza");
            let result = resolve(&mut dir.fs(), ID, &seen, Choice::Other { file: other });
            assert!(matches!(result, Err(ConflictError::Changed)));
            assert_eq!(dir.read(late).as_deref(), Some("nowsza"));
            assert_eq!(dir.open(), 1);
        }
    }

    /// Zapis to dowiązanie i usunięcie pliku roboczego, więc zmienia `ctime`.
    #[test]
    fn reading_is_not_disturbed_by_a_sync_that_is_writing() {
        let dir = Dir::new("inbox/a.txt", "edited");
        dir.write("inbox/a.txt", "serwer");
        dir.other("other.txt", &"x".repeat(500_000));
        let other = dir.0.join("vault").join(CONFLICTS).join(ID).join("other.txt");
        let tmp = dir.0.join("tmp");
        let lock = Arc::new(std::sync::Mutex::new(()));
        let mut fs = DiskFs::attach(dir.0.join("vault"), dir.0.join("recovery"), lock.clone(), 1 << 20).unwrap();
        let stop = std::sync::atomic::AtomicBool::new(false);
        let failed = std::thread::scope(|threads| {
            threads.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                    let guard = lock.lock().unwrap();
                    files::hard_link(&other, &tmp).unwrap();
                    files::remove_file(&tmp).unwrap();
                    drop(guard);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            });
            let failed = (0..50).filter(|_| read(&mut fs, ID).is_err()).count();
            stop.store(true, std::sync::atomic::Ordering::SeqCst);
            failed
        });
        assert_eq!(failed, 0);
    }

    #[test]
    fn missing_second_version_or_description_blocks_the_decision() {
        let dir = Dir::new("inbox/a.txt", "edited");
        dir.write("inbox/a.txt", "serwer");
        assert!(matches!(dir.resolve(Choice::Current), Err(ConflictError::Refused(_))));
        assert_eq!(dir.open(), 1);

        for bad in ["{", r#"{"path":"../x","kind":"edited","reason":"","device_id":""}"#] {
            dir.other("conflict.json", bad);
            assert_eq!(list(&mut dir.fs()).unwrap(), [Conflict { id: ID.into(), info: None }]);
            assert!(read(&mut dir.fs(), ID).is_err());
        }
        assert!(read(&mut dir.fs(), "../..").is_err());
    }

    #[test]
    fn deleted_file_stays_or_goes_to_the_trash() {
        for (kind, choice, stays) in [
            ("deleted_here", Choice::Current, true),
            ("deleted_there", Choice::Delete, false),
        ] {
            let dir = Dir::new("inbox/a.txt", kind);
            dir.write("inbox/a.txt", "zmieniona");
            dir.resolve(choice).unwrap();
            assert_eq!(dir.read("inbox/a.txt").is_some(), stays);
            assert!(dir.open() == 0 && dir.recoverable("zmieniona") != stays);
        }
        let dir = Dir::new("inbox/a.txt", "edited");
        dir.write("inbox/a.txt", "serwer");
        dir.other("other.txt", "moja");
        assert!(dir.resolve(Choice::Delete).is_err());
        assert_eq!(dir.read("inbox/a.txt").as_deref(), Some("serwer"));
    }

    #[test]
    fn merged_text_must_stay_the_same_object() {
        let note = |id: &str, body: &str| format!("---\nid: {id}\ntype: note\ntitle: A\n---\n{body}\n");
        let dir = Dir::new("projects/p/regions/r/notes/a.md", "edited");
        dir.write("projects/p/regions/r/notes/a.md", &note("1", "serwer"));
        dir.other("other.md", &note("1", "moja"));
        let bad = [note("2", "obie"), "bez pól".into(), note("1", "x").replace("note", "task")];
        for text in bad {
            assert!(matches!(dir.resolve(Choice::Text { text }), Err(ConflictError::Refused(_))));
        }
        assert!(matches!(dir.resolve(Choice::KeepBoth), Err(ConflictError::Refused(_))));
        let text = note("1", "serwer\nmoja");
        dir.resolve(Choice::Text { text: text.clone() }).unwrap();
        assert_eq!(dir.read("projects/p/regions/r/notes/a.md"), Some(text));
        assert!(dir.open() == 0 && dir.recoverable(&note("1", "moja")));
    }

    #[test]
    fn both_files_can_stay_without_overwriting_anything() {
        let dir = Dir::new("inbox/a.bin", "edited");
        dir.write("inbox/a.bin", "serwer");
        dir.write("inbox/a (2).bin", "zajęta nazwa");
        dir.other("other.bin", "moja");
        dir.resolve(Choice::KeepBoth).unwrap();
        for (name, text) in [("a.bin", "serwer"), ("a (2).bin", "zajęta nazwa"), ("a (3).bin", "moja")] {
            assert_eq!(dir.read(&format!("inbox/{name}")).as_deref(), Some(text));
        }
        assert_eq!(dir.open(), 0);
    }
}
