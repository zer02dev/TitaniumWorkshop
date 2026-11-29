//! Ścieżki, które wolno synchronizować.
//!
//! Serwer i aplikacja sprawdzają je niezależnie. [`SyncPath`] da się utworzyć
//! tylko z poprawnej ścieżki, więc reszta kodu nie musi sprawdzać jej ponownie.

use serde::{Deserialize, Serialize};
use std::fmt;
use unicode_normalization::UnicodeNormalization;

pub const VAULT_TOML: &str = ".titanium/vault.toml";
pub const AGENTS_MD: &str = "AGENTS.md";
pub const CONFLICTS: &str = ".titanium/conflicts";
/// Foldery z danymi użytkownika.
pub const ROOTS: [&str; 2] = ["projects", "inbox"];

const MAX_COMPONENT_BYTES: usize = 255;
const MAX_PATH_BYTES: usize = 900;

/// Względna ścieżka pliku: `/`, UTF-8 w postaci NFC, bezpieczna na
/// macOS, Windows i Linuksie.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SyncPath(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// Celowo pomijane: pliki ukryte, kosz, pliki tymczasowe.
    #[error("plik ukryty lub roboczy")]
    Ignored,
    #[error("{0}")]
    Invalid(&'static str),
}

impl SyncPath {
    /// Sprawdza ścieżkę z protokołu. Musi już być w postaci NFC.
    pub fn new(s: &str) -> Result<Self, PathError> {
        use PathError::{Ignored, Invalid};
        if s.is_empty() || s.len() > MAX_PATH_BYTES {
            return Err(Invalid("pusta albo za długa ścieżka"));
        }
        if !s.nfc().eq(s.chars()) {
            return Err(Invalid("nazwa nie jest w postaci NFC"));
        }
        for part in s.split('/') {
            check_component(part)?;
        }
        if s == AGENTS_MD || s == VAULT_TOML {
            return Ok(Self(s.to_string()));
        }
        let parts: Vec<&str> = s.split('/').collect();
        if let Some(rest) = s.strip_prefix(CONFLICTS).and_then(|r| r.strip_prefix('/')) {
            // Dokładnie <id>/<plik>, bez ukrytych nazw.
            return match rest.split('/').collect::<Vec<_>>()[..] {
                [id, file] if !id.starts_with('.') && !file.starts_with('.') => Ok(Self(s.to_string())),
                _ => Err(Ignored),
            };
        }
        if parts.iter().any(|p| p.starts_with('.')) {
            return Err(Ignored);
        }
        if parts.len() < 2 || !ROOTS.contains(&parts[0]) {
            return Err(Invalid("plik poza folderami projects i inbox"));
        }
        Ok(Self(s.to_string()))
    }

    /// Ścieżka z dysku: macOS i inne programy mogą zapisać nazwę jako NFD.
    pub fn from_disk(s: &str) -> Result<Self, PathError> {
        Self::new(&nfc(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }

    /// Folder pliku (pusty dla `AGENTS.md`).
    pub fn dir(&self) -> &str {
        self.0.rsplit_once('/').map_or("", |(dir, _)| dir)
    }

    /// (nazwa bez rozszerzenia, rozszerzenie bez kropki).
    pub fn stem_ext(&self) -> (&str, &str) {
        match self.name().rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, ext),
            _ => (self.name(), ""),
        }
    }

    /// Dwie ścieżki o tym samym kluczu to na macOS i Windows ten sam plik.
    pub fn key(&self) -> String {
        key(&self.0)
    }

    /// Klucze folderów nadrzędnych, od najwyższego.
    pub fn ancestor_keys(&self) -> Vec<String> {
        let key = self.key();
        key.match_indices('/').map(|(i, _)| key[..i].to_string()).collect()
    }

    /// Plik w folderze konfliktów (`.titanium/conflicts/`).
    pub fn in_conflicts(&self) -> bool {
        self.0.starts_with(".titanium/conflicts/")
    }

    /// Dane użytkownika, a nie pliki, które aplikacja tworzy sama.
    pub fn is_content(&self) -> bool {
        ROOTS.iter().any(|r| self.0.strip_prefix(r).is_some_and(|rest| rest.starts_with('/')))
    }

    /// Plik o stałej nazwie: przy kolizji nie można mu nadać innej.
    pub fn has_fixed_name(&self) -> bool {
        !self.is_content() || matches!(self.name(), "project.md" | "region.md")
    }
}

/// Klucz porównywania nazw: bez różnic w wielkości liter i zapisie Unicode.
pub fn key(s: &str) -> String {
    s.nfc().collect::<String>().to_lowercase().nfc().collect()
}

pub fn nfc(s: &str) -> String {
    s.nfc().collect()
}

fn check_component(part: &str) -> Result<(), PathError> {
    use PathError::Invalid;
    if part.is_empty() || part == "." || part == ".." {
        return Err(Invalid("niedozwolona ścieżka"));
    }
    if part.len() > MAX_COMPONENT_BYTES {
        return Err(Invalid("za długa nazwa"));
    }
    if part.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\')) {
        return Err(Invalid("nazwa zawiera znak niedozwolony w Windows"));
    }
    if part.ends_with(['.', ' ']) {
        return Err(Invalid("nazwa kończy się kropką lub spacją"));
    }
    // Windows rezerwuje te nazwy także z rozszerzeniem („con.md”).
    let stem = part.split('.').next().unwrap_or(part).trim_end().to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| matches!(n, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"))
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT") {
        return Err(Invalid("nazwa zarezerwowana w Windows"));
    }
    Ok(())
}

impl TryFrom<String> for SyncPath {
    type Error = PathError;

    fn try_from(s: String) -> Result<Self, PathError> {
        Self::new(&s)
    }
}

impl From<SyncPath> for String {
    fn from(p: SyncPath) -> String {
        p.0
    }
}

impl fmt::Display for SyncPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl fmt::Debug for SyncPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_synced_files() {
        for ok in [
            "projects/e36/project.md",
            "projects/e36/regions/silnik/files/Zdjęcie 1.jpg",
            "inbox/pomysł.md",
            "AGENTS.md",
            ".titanium/vault.toml",
            ".titanium/conflicts/abc/conflict.json",
            "projects/e36/console.md",
            "projects/com10/x.md",
        ] {
            assert!(SyncPath::new(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn ignores_hidden_and_working_files() {
        for hidden in [
            "projects/e36/.tw-1.tmp",
            "projects/.obsidian/app.json",
            ".DS_Store",
            ".titanium/trash/x.md",
            ".titanium/tmp/x",
            ".titanium/conflicts/x",
            ".titanium/conflicts/a/b/c",
            ".titanium/conflicts/a/.x",
            ".Titanium/vault.toml",
        ] {
            assert_eq!(SyncPath::new(hidden), Err(PathError::Ignored), "{hidden}");
        }
    }

    #[test]
    fn rejects_unsafe_paths() {
        let long = format!("inbox/{}", "a".repeat(256));
        for bad in [
            "", "/etc/passwd", "projects/../x.md", "../x", "projects//x", "projects/x/", "projects/./x",
            "projects\\x.md", "projects/a:b", "projects/a?.md", "projects/a\n.md", "projects/nul",
            "projects/Con.md", "projects/LPT1.txt", "projects/com¹", "projects/x.", "projects/x ",
            "projects", "README.md", "Projects/x.md", "C:/x", ".titanium/conflicts/../vault.toml", &long,
        ] {
            assert!(matches!(SyncPath::new(bad), Err(PathError::Invalid(_))), "{bad}");
        }
        assert!(serde_json::from_str::<SyncPath>("\"projects/../x\"").is_err());
    }

    #[test]
    fn unicode_forms_and_case() {
        let nfd = "inbox/z\u{0301}ro\u{0301}dło.md";
        assert!(SyncPath::new(nfd).is_err());
        let p = SyncPath::from_disk(nfd).unwrap();
        assert_eq!(p.as_str(), "inbox/źródło.md");
        assert_eq!(p.key(), SyncPath::new("inbox/ŹRÓDŁO.md").unwrap().key());
        assert_eq!(SyncPath::new("projects/A/b.md").unwrap().ancestor_keys(), ["projects", "projects/a"]);
    }

    #[test]
    fn name_parts() {
        let p = SyncPath::new("projects/e36/a.tar.gz").unwrap();
        assert_eq!((p.dir(), p.stem_ext()), ("projects/e36", ("a.tar", "gz")));
        assert!(SyncPath::new("projects/e36/project.md").unwrap().has_fixed_name());
        assert!(SyncPath::new("AGENTS.md").unwrap().has_fixed_name());
        assert!(!p.has_fixed_name());
    }
}
