//! Pliki vaulta widziane przez silnik.

use crate::names::{ancestors, Names};
use crate::path::{key, SyncPath};
use crate::protocol::Blob;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};

/// Plik lub folder, którego nie można zsynchronizować.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub reason: String,
}

/// Wynik pełnego skanu vaulta.
#[derive(Debug, Clone, Default)]
pub struct Scan {
    pub files: BTreeMap<SyncPath, Blob>,
    /// Klucze plików i folderów, o których nic nie wiadomo (np. błąd odczytu).
    /// Ich brak w `files` nie oznacza usunięcia. Dotyczy też całej zawartości.
    pub held: BTreeSet<String>,
    pub problems: Vec<Problem>,
}

impl Scan {
    /// Zostawia plik lub folder w spokoju i zgłasza powód.
    pub fn hold(&mut self, path: &str, reason: impl Into<String>) {
        self.held.insert(key(path));
        self.problems.push(Problem { path: path.into(), reason: reason.into() });
    }

    pub fn is_held(&self, path: &SyncPath) -> bool {
        !self.held.is_empty()
            && (self.held.contains(&path.key()) || path.ancestor_keys().iter().any(|k| self.held.contains(k)))
    }

    /// Wstrzymuje pliki, które na innym komputerze miałyby tę samą nazwę.
    /// Na końcu w `files` nie ma wstrzymanych ścieżek.
    pub fn hold_clashes(&mut self) {
        let mut seen: BTreeMap<String, &str> = BTreeMap::new();
        let mut clashes: BTreeSet<String> = BTreeSet::new();
        for path in self.files.keys() {
            for name in ancestors(path).chain([path.as_str()]) {
                let first = *seen.entry(key(name)).or_insert(name);
                if first != name {
                    clashes.extend([first.to_string(), name.to_string()]);
                }
            }
        }
        for name in clashes {
            self.hold(&name, "nazwa różni się od innej tylko wielkością liter");
        }
        let files = std::mem::take(&mut self.files);
        self.files = files.into_iter().filter(|(path, _)| !self.is_held(path)).collect();
    }

    pub fn names(&self) -> Names {
        let mut names = Names::default();
        self.files.keys().for_each(|p| names.insert(p));
        names
    }
}

/// Treść zapisana już trwale obok vaulta, gotowa do podmiany pliku.
pub struct Staged {
    pub id: String,
    pub blob: Blob,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum Outcome {
    Done,
    /// Plik na dysku jest inny, niż oczekiwano. Nic nie zostało zmienione.
    Changed,
}

/// Wypełnia plik treścią. Błąd przerywa zapis.
pub type Fill<'a> = &'a mut dyn FnMut(&mut dyn Write) -> io::Result<()>;

pub trait VaultFs {
    /// Skanuje cały vault. Błąd oznacza niepełny skan, a wtedy synchronizacja
    /// musi się zatrzymać.
    fn scan(&mut self) -> io::Result<Scan>;

    /// Otwiera plik do odczytu. Nie podąża za dowiązaniami.
    fn open(&mut self, path: &SyncPath) -> io::Result<Box<dyn Read>>;

    /// Zapisuje treść do pliku roboczego. Błąd `InvalidData` oznacza, że ma
    /// inny skrót lub rozmiar niż `blob`.
    fn stage(&mut self, blob: &Blob, fill: Fill) -> io::Result<Staged>;

    /// Wstawia treść pod `path`, jeśli jest tam dokładnie `expected`
    /// (`None` = nic). Poprzednią wersję zachowuje w folderze odzyskiwania.
    fn put(&mut self, path: &SyncPath, staged: Staged, expected: Option<&Blob>) -> io::Result<Outcome>;

    /// Przenosi plik do kosza, jeśli ma treść `expected`.
    fn remove(&mut self, path: &SyncPath, expected: &Blob) -> io::Result<Outcome>;

    /// Zmienia nazwę pliku o treści `expected`. Niczego nie nadpisuje.
    fn rename(&mut self, from: &SyncPath, to: &SyncPath, expected: &Blob) -> io::Result<Outcome>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::Hash;

    #[test]
    fn clashing_names_are_held_not_deleted() {
        let p = |s: &str| SyncPath::new(s).unwrap();
        let mut scan = Scan::default();
        for name in ["inbox/a.md", "inbox/A.md", "inbox/b.md", "projects/X/1.md", "projects/x/2.md", "projects/y/3.md"] {
            scan.files.insert(p(name), Blob { hash: Hash::of(b""), size: 0 });
        }
        scan.hold("projects/y", "błąd odczytu");
        scan.hold_clashes();
        assert_eq!(scan.files.keys().map(SyncPath::as_str).collect::<Vec<_>>(), ["inbox/b.md"]);
        assert!(scan.is_held(&p("inbox/a.md")) && scan.is_held(&p("projects/x/nowy/plik.md")));
        assert!(scan.is_held(&p("projects/Y/3.md")) && !scan.is_held(&p("projects/yy/3.md")));
        assert_eq!(scan.problems.len(), 5);
    }
}
