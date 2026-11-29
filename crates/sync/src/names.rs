//! Kolizje nazw.
//!
//! Na macOS i Windows `A.md` i `a.md` to ten sam plik. Serwer nie dopuszcza
//! takich par, a klient sprawdza je przed zapisem. Dotyczy to też folderów:
//! w całym vaulcie folder ma jedną pisownię.

use crate::path::{key, SyncPath};
use std::collections::BTreeMap;

/// Istniejące pliki i foldery według klucza [`key`].
#[derive(Debug, Clone, Default)]
pub struct Names {
    files: BTreeMap<String, SyncPath>,
    /// Klucz folderu → (pisownia, liczba plików w środku).
    dirs: BTreeMap<String, (String, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clash {
    /// Plik o tej samej nazwie (inna wielkość liter) albo plik tam,
    /// gdzie potrzebny jest folder.
    File(SyncPath),
    /// Folder tam, gdzie ma być plik.
    Dir(String),
    /// Folder istnieje pod inną pisownią.
    Spelling(String),
}

impl Names {
    pub fn insert(&mut self, path: &SyncPath) {
        if self.files.insert(path.key(), path.clone()).is_none() {
            for dir in ancestors(path) {
                self.dirs.entry(key(dir)).or_insert_with(|| (dir.to_string(), 0)).1 += 1;
            }
        }
    }

    pub fn remove(&mut self, path: &SyncPath) {
        if self.files.get(&path.key()) != Some(path) {
            return;
        }
        self.files.remove(&path.key());
        for k in path.ancestor_keys() {
            if let Some(dir) = self.dirs.get_mut(&k) {
                dir.1 -= 1;
                if dir.1 == 0 {
                    self.dirs.remove(&k);
                }
            }
        }
    }

    /// Czy nazwa jest zajęta przez plik lub folder.
    pub fn taken(&self, path: &SyncPath) -> bool {
        self.files.contains_key(&path.key()) || self.dirs.contains_key(&path.key())
    }

    /// Co uniemożliwia istnienie pliku `path`.
    pub fn clash(&self, path: &SyncPath) -> Option<Clash> {
        let k = path.key();
        if let Some(other) = self.files.get(&k).filter(|o| *o != path) {
            return Some(Clash::File(other.clone()));
        }
        if let Some((dir, _)) = self.dirs.get(&k) {
            return Some(Clash::Dir(dir.clone()));
        }
        for dir in ancestors(path) {
            let k = key(dir);
            if let Some(file) = self.files.get(&k) {
                return Some(Clash::File(file.clone()));
            }
            if let Some((other, _)) = self.dirs.get(&k).filter(|(o, _)| o != dir) {
                return Some(Clash::Spelling(other.clone()));
            }
        }
        None
    }

    /// Ta sama ścieżka z pisownią folderów, które już istnieją.
    pub fn respell(&self, path: &SyncPath) -> SyncPath {
        let known = ancestors(path).filter_map(|dir| self.dirs.get(&key(dir)).map(|d| (dir, &d.0))).last();
        match known {
            Some((dir, spelling)) if dir != spelling => {
                let rest = &path.as_str()[dir.len()..];
                SyncPath::new(&format!("{spelling}{rest}")).unwrap_or_else(|_| path.clone())
            }
            _ => path.clone(),
        }
    }
}

/// Foldery nadrzędne, od najwyższego.
pub fn ancestors(path: &SyncPath) -> impl Iterator<Item = &str> {
    let s = path.as_str();
    s.match_indices('/').map(move |(i, _)| &s[..i])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> SyncPath {
        SyncPath::new(s).unwrap()
    }

    #[test]
    fn finds_clashes() {
        let mut n = Names::default();
        n.insert(&p("inbox/Ab/x.md"));
        n.insert(&p("inbox/plik"));
        assert_eq!(n.clash(&p("inbox/Ab/x.md")), None);
        assert_eq!(n.clash(&p("inbox/Ab/y.md")), None);
        assert_eq!(n.clash(&p("inbox/Ab/X.md")), Some(Clash::File(p("inbox/Ab/x.md"))));
        assert_eq!(n.clash(&p("inbox/PLIK/a")), Some(Clash::File(p("inbox/plik"))));
        assert_eq!(n.clash(&p("inbox/ab")), Some(Clash::Dir("inbox/Ab".into())));
        assert_eq!(n.clash(&p("inbox/ab/y.md")), Some(Clash::Spelling("inbox/Ab".into())));
        assert!(n.taken(&p("inbox/AB")) && n.taken(&p("inbox/PLIK")) && !n.taken(&p("inbox/inny")));

        assert_eq!(n.respell(&p("inbox/aB/c/y.md")), p("inbox/Ab/c/y.md"));
        assert_eq!(n.respell(&p("inbox/nowy/y.md")), p("inbox/nowy/y.md"));

        // Usunięcie innej pisowni nic nie zmienia, a właściwej zwalnia folder.
        n.remove(&p("inbox/Ab/X.md"));
        assert!(n.taken(&p("inbox/ab")));
        n.insert(&p("inbox/Ab/x.md"));
        n.remove(&p("inbox/Ab/x.md"));
        assert_eq!(n.clash(&p("inbox/ab/y.md")), None);
    }
}
