//! Stan synchronizacji na dysku.
//!
//! ```text
//! <folder>/state.json        cały stan i numer jego dziennika
//! <folder>/journal-<n>.jsonl zmiany po zapisaniu state.json
//! <folder>/bases/<sha256>    treści bazowe do scalania
//! <folder>/lock              blokada: jeden proces na vault
//! ```

use crate::hash::Hash;
use crate::state::{Change, State, StateError, StateResult, StateStore};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use titanium_core::fsutil::{sync_parent, write_atomic};

const FORMAT: u32 = 1;
/// Powyżej tego rozmiaru dziennik warto zastąpić nowym `state.json`.
const LONG_JOURNAL: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Snapshot {
    format: u32,
    journal: u64,
    state: State,
}

pub struct DiskStore {
    dir: PathBuf,
    /// Otwarty dziennik. `None` = trzeba najpierw wczytać stan.
    journal: Option<Journal>,
    /// Trzymany do końca, razem z blokadą.
    _lock: File,
}

struct Journal {
    file: File,
    len: u64,
}

impl DiskStore {
    /// Otwiera folder stanu i blokuje go dla innych procesów.
    pub fn open(dir: impl Into<PathBuf>) -> StateResult<Self> {
        let dir = dir.into();
        fs::create_dir_all(dir.join("bases"))?;
        let lock = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Self { dir, journal: None, _lock: lock }),
            Err(TryLockError::WouldBlock) => Err(StateError::Locked),
            Err(TryLockError::Error(e)) => Err(e.into()),
        }
    }

    fn state_path(&self) -> PathBuf {
        self.dir.join("state.json")
    }

    fn journal_path(&self, number: u64) -> PathBuf {
        self.dir.join(format!("journal-{number}.jsonl"))
    }

    fn base_path(&self, hash: &Hash) -> PathBuf {
        self.dir.join("bases").join(hash.as_str())
    }

    /// Dzienniki na dysku (numer i ścieżka).
    fn journals(&self) -> StateResult<Vec<(u64, PathBuf)>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let name = entry.file_name();
            let number = name
                .to_str()
                .and_then(|n| n.strip_prefix("journal-")?.strip_suffix(".jsonl")?.parse().ok());
            if let Some(number) = number {
                found.push((number, entry.path()));
            }
        }
        Ok(found)
    }
}

impl StateStore for DiskStore {
    fn load(&mut self) -> StateResult<Option<State>> {
        self.journal = None;
        let text = match fs::read(self.state_path()) {
            Ok(text) => text,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                // Pusty dziennik może zostać po przerwanym pierwszym zapisie.
                for (_, path) in self.journals()? {
                    if fs::metadata(path)?.len() > 0 {
                        return Err(corrupted("brakuje state.json"));
                    }
                }
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        let snapshot: Snapshot = serde_json::from_slice(&unseal(&text).ok_or_else(|| corrupted("state.json"))?)
            .map_err(|e| corrupted(&format!("state.json: {e}")))?;
        if snapshot.format != FORMAT {
            return Err(corrupted("nieznana wersja formatu"));
        }
        let mut state = snapshot.state;
        let path = self.journal_path(snapshot.journal);
        let bytes = fs::read(&path).map_err(|e| match e.kind() {
            ErrorKind::NotFound => corrupted("brakuje dziennika"),
            _ => e.into(),
        })?;

        let mut valid = 0;
        let mut lines = bytes.split_inclusive(|b| *b == b'\n').peekable();
        while let Some(line) = lines.next() {
            let batch = unseal(line).and_then(|b| serde_json::from_slice::<Vec<Change>>(&b).ok());
            match batch {
                Some(batch) => {
                    batch.into_iter().for_each(|c| state.apply(c));
                    valid += line.len() as u64;
                }
                // Przerwany ostatni zapis. Nikt nie dostał potwierdzenia, że się udał.
                None if lines.peek().is_none() => break,
                None => return Err(corrupted("błędny wpis w środku dziennika")),
            }
        }
        if valid < bytes.len() as u64 {
            // Nowy wpis nie może się skleić z urwanym.
            // Windows nie pozwala skrócić pliku otwartego tylko do dopisywania.
            let file = OpenOptions::new().write(true).open(&path)?;
            file.set_len(valid)?;
            file.sync_all()?;
        }
        let file = OpenOptions::new().append(true).open(&path)?;
        self.journal = Some(Journal { file, len: valid });
        Ok(Some(state))
    }

    fn save(&mut self, state: &State) -> StateResult<()> {
        let newest = self.journals()?.into_iter().map(|(n, _)| n).max().unwrap_or(0);
        let number = newest + 1;
        self.journal = None;
        // Pusty dziennik musi istnieć, zanim wskaże go state.json.
        let path = self.journal_path(number);
        let file = OpenOptions::new().create_new(true).append(true).open(&path)?;
        file.sync_all()?;
        sync_parent(&path);

        let json = serde_json::to_vec(&Snapshot { format: FORMAT, journal: number, state: state.clone() })
            .map_err(|e| corrupted(&e.to_string()))?;
        write_atomic(&self.state_path(), &seal(&json))?;
        self.journal = Some(Journal { file, len: 0 });
        for (old, path) in self.journals()? {
            if old != number {
                let _ = fs::remove_file(path);
            }
        }
        Ok(())
    }

    fn append(&mut self, changes: &[Change]) -> StateResult<()> {
        // Po błędzie nie wiadomo, co trafiło na dysk: najpierw trzeba wczytać stan.
        let mut journal = self.journal.take().ok_or_else(|| corrupted("stan nie jest wczytany"))?;
        let json = serde_json::to_vec(changes).map_err(|e| corrupted(&e.to_string()))?;
        let line = seal(&json);
        journal.file.write_all(&line)?;
        journal.file.sync_data()?;
        journal.len += line.len() as u64;
        self.journal = Some(journal);
        Ok(())
    }

    fn is_long(&self) -> bool {
        self.journal.as_ref().is_some_and(|j| j.len > LONG_JOURNAL)
    }

    fn put_base(&mut self, content: &[u8]) -> StateResult<()> {
        let hash = Hash::of(content);
        if self.base(&hash).is_none() {
            write_atomic(&self.base_path(&hash), content)?;
        }
        Ok(())
    }

    fn base(&mut self, hash: &Hash) -> Option<Vec<u8>> {
        fs::read(self.base_path(hash)).ok().filter(|content| Hash::of(content) == *hash)
    }

    fn retain_bases(&mut self, keep: &BTreeSet<Hash>) -> StateResult<()> {
        for entry in fs::read_dir(self.dir.join("bases"))? {
            let entry = entry?;
            let wanted = entry
                .file_name()
                .to_str()
                .and_then(|n| Hash::try_from(n.to_string()).ok())
                .is_some_and(|h| keep.contains(&h));
            if !wanted {
                remove_file(&entry.path())?;
            }
        }
        Ok(())
    }
}

fn remove_file(path: &Path) -> StateResult<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

fn corrupted(what: &str) -> StateError {
    StateError::Corrupted(what.into())
}

/// `<sha256> <json>\n`
fn seal(json: &[u8]) -> Vec<u8> {
    let mut line = format!("{} ", Hash::of(json)).into_bytes();
    line.extend_from_slice(json);
    line.push(b'\n');
    line
}

fn unseal(line: &[u8]) -> Option<Vec<u8>> {
    let line = line.strip_suffix(b"\n")?;
    let (sum, json) = (line.get(..64)?, line.get(65..)?);
    (line[64] == b' ' && Hash::of(json).as_str().as_bytes() == sum).then(|| json.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::SyncPath;
    use crate::protocol::{Blob, Version};
    use crate::state::{FileState, Join, JoinKind, Rev};

    fn temp_dir() -> PathBuf {
        std::env::temp_dir().join(format!("tw-state-{}", ulid::Ulid::new()))
    }

    fn file_change(name: &str, content: &[u8]) -> Change {
        let rev = Rev {
            version: Version::genesis("V"),
            blob: Some(Blob { hash: Hash::of(content), size: content.len() as u64 }),
        };
        let path = SyncPath::new(&format!("inbox/{name}")).unwrap();
        Change::File(path, FileState { base: Some(rev.clone()), remote: Some(rev) })
    }

    #[test]
    fn survives_reopen_and_compaction() {
        let dir = temp_dir();
        let mut store = DiskStore::open(&dir).unwrap();
        assert!(store.load().unwrap().is_none());
        assert!(matches!(DiskStore::open(&dir), Err(StateError::Locked)));
        assert!(store.append(&[]).is_err());

        let mut state = State::new("V", "D");
        store.save(&state).unwrap();
        for batch in [vec![Change::Join(Join::Running(JoinKind::Merge)), file_change("a.md", b"1")], vec![file_change("b.md", b"2")]] {
            store.append(&batch).unwrap();
            batch.into_iter().for_each(|c| state.apply(c));
        }
        drop(store);

        let mut store = DiskStore::open(&dir).unwrap();
        assert_eq!(store.load().unwrap().as_ref(), Some(&state));
        store.save(&state).unwrap();
        store.append(&[Change::Join(Join::Done)]).unwrap();
        state.apply(Change::Join(Join::Done));
        assert_eq!(store.load().unwrap(), Some(state));
        assert_eq!(store.journals().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn torn_write_at_any_byte_keeps_earlier_batches() {
        let dir = temp_dir();
        let mut store = DiskStore::open(&dir).unwrap();
        let start = State::new("V", "D");
        store.save(&start).unwrap();
        store.append(&[file_change("a.md", b"1")]).unwrap();
        let path = store.journal_path(1);
        let first = fs::read(&path).unwrap().len();
        store.append(&[file_change("b.md", b"2"), Change::Join(Join::Done)]).unwrap();
        let full = fs::read(&path).unwrap();

        for cut in first..full.len() {
            fs::write(&path, &full[..cut]).unwrap();
            let state = store.load().unwrap().unwrap();
            assert_eq!((state.files.len(), state.join), (1, Join::Pending), "cut {cut}");
            // Po urwanym wpisie można bezpiecznie dopisywać dalej.
            store.append(&[file_change("c.md", b"3")]).unwrap();
            assert_eq!(store.load().unwrap().unwrap().files.len(), 2);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damage_is_reported() {
        let dir = temp_dir();
        let mut store = DiskStore::open(&dir).unwrap();
        store.save(&State::new("V", "D")).unwrap();
        store.append(&[file_change("a.md", b"1")]).unwrap();
        store.append(&[file_change("b.md", b"2")]).unwrap();
        let journal = store.journal_path(1);
        let good = fs::read(&journal).unwrap();

        let mut bad = good.clone();
        bad[80] ^= 1;
        fs::write(&journal, bad).unwrap();
        assert!(matches!(store.load(), Err(StateError::Corrupted(_))));
        assert!(store.append(&[]).is_err(), "bez wczytanego stanu nie wolno dopisywać");

        fs::remove_file(&journal).unwrap();
        assert!(matches!(store.load(), Err(StateError::Corrupted(_))));
        fs::write(&journal, &good).unwrap();
        assert!(store.load().is_ok());

        let mut snapshot = fs::read(store.state_path()).unwrap();
        snapshot[70] ^= 1;
        fs::write(store.state_path(), snapshot).unwrap();
        assert!(matches!(store.load(), Err(StateError::Corrupted(_))));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn interrupted_save_keeps_the_old_state() {
        let dir = temp_dir();
        let mut store = DiskStore::open(&dir).unwrap();
        // Przerwany pierwszy zapis: jest dziennik, nie ma stanu.
        fs::write(store.journal_path(1), "").unwrap();
        fs::write(store.journal_path(2), "").unwrap();
        assert!(store.load().unwrap().is_none());
        let state = State::new("V", "D");
        store.save(&state).unwrap();
        // Przerwany kolejny zapis: nowy dziennik bez nowego state.json.
        fs::write(store.journal_path(9), "śmieci").unwrap();
        assert_eq!(store.load().unwrap(), Some(state.clone()));
        store.save(&state).unwrap();
        assert_eq!(store.load().unwrap(), Some(state));
        assert_eq!(store.journals().unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn bases_are_checked_and_cleaned() {
        let dir = temp_dir();
        let mut store = DiskStore::open(&dir).unwrap();
        let (a, b) = (Hash::of(b"a"), Hash::of(b"b"));
        store.put_base(b"a").unwrap();
        store.put_base(b"b").unwrap();
        fs::write(store.base_path(&b), "uszkodzone").unwrap();
        assert_eq!(store.base(&a).as_deref(), Some(&b"a"[..]));
        assert_eq!(store.base(&b), None);
        store.put_base(b"b").unwrap();
        assert!(store.base(&b).is_some());
        store.retain_bases(&BTreeSet::from([b.clone()])).unwrap();
        assert!(store.base(&a).is_none() && store.base(&b).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
}
