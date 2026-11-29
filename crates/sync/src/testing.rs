//! Vault, stan i serwer w pamięci, z awariami w dowolnym kroku.

use crate::engine::{self, Approval, Paused, Report, SyncError, SyncResult};
use crate::fs::{Fill, Outcome, Scan, Staged, VaultFs};
use crate::hash::Hash;
use crate::names::{Clash, Names};
use crate::path::{key, SyncPath, VAULT_TOML};
use crate::protocol::{Blob, Changes, Entry, Op, OpResult, Remote, RemoteError, RemoteResult, Version};
use crate::state::{Change, Join, State, StateError, StateResult, StateStore};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Cursor, ErrorKind, Read, Write};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

pub const VAULT: &str = "V1";
pub const TOML: &str = "id = \"V1\"\nschema = 1\ncurrency = \"PLN\"\n";

pub type Shared<T> = Rc<RefCell<T>>;
pub type Disk = Shared<BTreeMap<String, Vec<u8>>>;

pub fn p(s: &str) -> SyncPath {
    SyncPath::new(s).unwrap()
}

pub fn blob(content: &[u8]) -> Blob {
    Blob { hash: Hash::of(content), size: content.len() as u64 }
}

/// Powtarzalne liczby losowe.
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

type Hook = Box<dyn FnOnce()>;

/// Kroki jednego urządzenia. Każda operacja na plikach, stanie i serwerze
/// ma krok przed wykonaniem i po nim (np. utracona odpowiedź).
#[derive(Default)]
pub struct Faults {
    pub step: usize,
    /// Od tego kroku nic już nie działa, jak po wyłączeniu komputera.
    pub crash_at: Option<usize>,
    /// Zmiana wprowadzona przez użytkownika w danym kroku.
    pub hook: Option<(usize, Hook)>,
    /// Co ile kroków (losowo) serwer nie odpowiada.
    pub flaky: Option<(usize, Rng)>,
}

impl Faults {
    fn hit(faults: &Shared<Self>) -> bool {
        let (hook, crashed) = {
            let mut f = faults.borrow_mut();
            f.step += 1;
            let step = f.step;
            (f.hook.take_if(|(at, _)| *at == step), f.crash_at.is_some_and(|at| step >= at))
        };
        if let Some((_, change)) = hook {
            change();
        }
        crashed
    }

    fn io(faults: &Shared<Self>) -> io::Result<()> {
        if Self::hit(faults) {
            return Err(io::Error::other("awaria"));
        }
        Ok(())
    }

    fn net(faults: &Shared<Self>) -> RemoteResult<()> {
        let crashed = Self::hit(faults);
        let lost = faults.borrow_mut().flaky.as_mut().is_some_and(|(n, rng)| rng.below(*n) == 0);
        if crashed || lost {
            return Err(RemoteError::Offline("awaria".into()));
        }
        Ok(())
    }
}

// --- Pliki ---

pub struct MemFs {
    pub disk: Disk,
    faults: Shared<Faults>,
    staged: BTreeMap<String, Vec<u8>>,
    held: Shared<BTreeSet<String>>,
    unseen: Shared<BTreeSet<String>>,
}

impl MemFs {
    /// Jak na dysku: folder pasuje mimo innej wielkości liter, plik nie.
    fn find(&self, path: &SyncPath) -> Option<String> {
        let disk = self.disk.borrow();
        let same = |k: &&String| {
            k.rsplit('/').next() == Some(path.name()) && key(k) == path.key()
        };
        disk.keys().find(same).cloned()
    }

    fn expect(&self, path: &SyncPath, expected: &Blob) -> Option<String> {
        self.find(path).filter(|name| blob(&self.disk.borrow()[name]) == *expected)
    }

    /// Nazwa nowego pliku z pisownią istniejących folderów albo `Changed`.
    fn free(&self, path: &SyncPath) -> io::Result<Option<String>> {
        let mut names = Names::default();
        self.disk.borrow().keys().filter_map(|k| SyncPath::new(k).ok()).for_each(|k| names.insert(&k));
        match names.clash(path) {
            _ if self.find(path).is_some() => Ok(None),
            None => Ok(Some(path.to_string())),
            Some(Clash::Spelling(_)) => Ok(Some(names.respell(path).to_string())),
            Some(Clash::File(f)) if f.key() == path.key() => Ok(None),
            Some(_) => Err(ErrorKind::NotADirectory.into()),
        }
    }
}

impl VaultFs for MemFs {
    fn scan(&mut self) -> io::Result<Scan> {
        Faults::io(&self.faults)?;
        let mut scan = Scan::default();
        for (name, content) in self.disk.borrow().iter() {
            if let Some(path) = SyncPath::new(name).ok().filter(|_| !self.unseen.borrow().contains(name)) {
                scan.files.insert(path, blob(content));
            }
        }
        for name in self.held.borrow().iter() {
            scan.hold(name, "wstrzymany");
        }
        scan.hold_clashes();
        Ok(scan)
    }

    fn open(&mut self, path: &SyncPath) -> io::Result<Box<dyn Read>> {
        Faults::io(&self.faults)?;
        let name = self.find(path).ok_or(ErrorKind::NotFound)?;
        Ok(Box::new(Cursor::new(self.disk.borrow()[&name].clone())))
    }

    fn stage(&mut self, expected: &Blob, fill: Fill) -> io::Result<Staged> {
        Faults::io(&self.faults)?;
        let mut content = Vec::new();
        fill(&mut content)?;
        if blob(&content) != *expected {
            return Err(ErrorKind::InvalidData.into());
        }
        let id = self.staged.len().to_string();
        self.staged.insert(id.clone(), content);
        Ok(Staged { id, blob: expected.clone() })
    }

    fn put(&mut self, path: &SyncPath, staged: Staged, expected: Option<&Blob>) -> io::Result<Outcome> {
        Faults::io(&self.faults)?;
        let content = self.staged[&staged.id].clone();
        let name = match expected {
            Some(expected) => self.expect(path, expected),
            None => self.free(path)?,
        };
        let Some(name) = name else {
            return Ok(Outcome::Changed);
        };
        self.disk.borrow_mut().insert(name, content);
        Faults::io(&self.faults)?;
        Ok(Outcome::Done)
    }

    fn remove(&mut self, path: &SyncPath, expected: &Blob) -> io::Result<Outcome> {
        Faults::io(&self.faults)?;
        let Some(name) = self.expect(path, expected) else {
            return Ok(Outcome::Changed);
        };
        self.disk.borrow_mut().remove(&name);
        Faults::io(&self.faults)?;
        Ok(Outcome::Done)
    }

    fn rename(&mut self, from: &SyncPath, to: &SyncPath, expected: &Blob) -> io::Result<Outcome> {
        Faults::io(&self.faults)?;
        let (Some(from), Some(to)) = (self.expect(from, expected), self.free(to)?) else {
            return Ok(Outcome::Changed);
        };
        let content = self.disk.borrow_mut().remove(&from).unwrap();
        self.disk.borrow_mut().insert(to, content);
        Faults::io(&self.faults)?;
        Ok(Outcome::Done)
    }
}

// --- Stan ---

#[derive(Default)]
pub struct Saved {
    pub state: Option<State>,
    pub bases: BTreeMap<Hash, Vec<u8>>,
}

pub struct MemStore {
    pub saved: Shared<Saved>,
    faults: Shared<Faults>,
    /// Po błędzie zapisu trzeba najpierw wczytać stan.
    loaded: bool,
}

impl MemStore {
    fn write(&mut self, change: impl FnOnce(&mut Saved)) -> StateResult<()> {
        let loaded = std::mem::replace(&mut self.loaded, false);
        Faults::io(&self.faults)?;
        change(&mut self.saved.borrow_mut());
        Faults::io(&self.faults)?;
        self.loaded = loaded;
        Ok(())
    }
}

impl StateStore for MemStore {
    fn load(&mut self) -> StateResult<Option<State>> {
        Faults::io(&self.faults)?;
        self.loaded = true;
        Ok(self.saved.borrow().state.clone())
    }

    fn save(&mut self, state: &State) -> StateResult<()> {
        self.write(|s| s.state = Some(state.clone()))?;
        self.loaded = true;
        Ok(())
    }

    fn append(&mut self, changes: &[Change]) -> StateResult<()> {
        if !self.loaded {
            return Err(StateError::Corrupted("stan nie jest wczytany".into()));
        }
        // Przez JSON, jak na dysku.
        let json = serde_json::to_string(changes).unwrap();
        let changes: Vec<Change> = serde_json::from_str(&json).unwrap();
        self.write(|s| {
            let state = s.state.as_mut().unwrap();
            changes.into_iter().for_each(|c| state.apply(c));
            // Każda treść bazowa musi być zapisana przed stanem, który jej używa.
            for (path, file) in &state.files {
                if let Some(b) = file.base_blob().filter(|b| crate::merge::is_mergeable(path, b.size)) {
                    assert!(s.bases.contains_key(&b.hash), "brak bazy dla {path}");
                }
            }
        })
    }

    fn is_long(&self) -> bool {
        false
    }

    fn put_base(&mut self, content: &[u8]) -> StateResult<()> {
        let loaded = self.loaded;
        self.write(|s| drop(s.bases.insert(Hash::of(content), content.to_vec())))?;
        self.loaded = loaded;
        Ok(())
    }

    fn base(&mut self, hash: &Hash) -> Option<Vec<u8>> {
        self.saved.borrow().bases.get(hash).filter(|c| Hash::of(c) == *hash).cloned()
    }

    fn retain_bases(&mut self, keep: &BTreeSet<Hash>) -> StateResult<()> {
        self.write(|s| s.bases.retain(|h, _| keep.contains(h)))
    }
}

// --- Serwer ---

#[derive(Clone, Default)]
pub struct Server {
    pub log: Vec<Entry>,
    pub blobs: BTreeMap<Hash, Vec<u8>>,
    pub max_size: Option<u64>,
    /// Puste = [`VAULT`].
    pub vault_id: String,
}

impl Server {
    pub fn current(&self) -> BTreeMap<SyncPath, &Entry> {
        self.log.iter().map(|e| (e.op.path.clone(), e)).collect()
    }

    /// Bieżące pliki z treścią.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let live = self.current().into_iter().filter_map(|(path, e)| Some((path, e.op.blob.clone()?)));
        live.map(|(path, b)| (path.to_string(), self.blobs[&b.hash].clone())).collect()
    }

    fn genesis(&self) -> Version {
        Version::genesis(if self.vault_id.is_empty() { VAULT } else { &self.vault_id })
    }

    fn tip(&self) -> Version {
        self.log.last().map_or_else(|| self.genesis(), |e| e.version.clone())
    }

    fn knows(&self, v: &Version) -> RemoteResult<()> {
        let known = *v == self.genesis() || self.log.iter().any(|e| e.version == *v);
        if known { Ok(()) } else { Err(RemoteError::HistoryMismatch) }
    }

    fn push(&mut self, op: &Op, device: &str) -> OpResult {
        let rejected = |reason: &str| OpResult::Rejected { reason: reason.into() };
        if let Some(entry) = self.log.iter().find(|e| e.op.op_id == op.op_id) {
            return if entry.op == *op && entry.device_id == device {
                OpResult::Accepted { entry: entry.clone() }
            } else {
                rejected("inna operacja o tym samym op_id")
            };
        }
        if self.current().get(&op.path).map(|e| &e.version) != op.parent.as_ref() {
            return OpResult::Stale;
        }
        match &op.blob {
            None if op.path.as_str() == VAULT_TOML => return rejected("nie można usunąć vault.toml"),
            None => {}
            Some(b) if !self.blobs.contains_key(&b.hash) => return OpResult::MissingBlob,
            Some(_) => {
                let mut names = Names::default();
                self.current().iter().filter(|(_, e)| e.op.blob.is_some()).for_each(|(p, _)| names.insert(p));
                if names.clash(&op.path).is_some() {
                    return rejected("kolizja nazw");
                }
            }
        }
        let entry = Entry::next(&self.tip(), op.clone(), device, self.log.len() as i64);
        self.log.push(entry.clone());
        OpResult::Accepted { entry }
    }
}

pub struct MemRemote {
    pub server: Shared<Server>,
    pub device: String,
    pub faults: Shared<Faults>,
    /// Stan urządzenia, jeśli jest w pamięci.
    pub saved: Option<Shared<Saved>>,
}

impl Remote for MemRemote {
    fn changes(&mut self, cursor: &Version, tip: &Version) -> RemoteResult<Changes> {
        Faults::net(&self.faults)?;
        let server = self.server.borrow();
        server.knows(cursor)?;
        server.knows(tip)?;
        let rest = &server.log[cursor.seq as usize..];
        let entries = rest.iter().take(5).cloned().collect();
        Ok(Changes { entries, more: rest.len() > 5 })
    }

    fn missing_blobs(&mut self, blobs: &[Blob]) -> RemoteResult<Vec<Hash>> {
        Faults::net(&self.faults)?;
        let server = self.server.borrow();
        Ok(blobs.iter().map(|b| b.hash.clone()).filter(|h| !server.blobs.contains_key(h)).collect())
    }

    fn put_blob(&mut self, expected: &Blob, content: &mut dyn Read) -> RemoteResult<()> {
        Faults::net(&self.faults)?;
        let mut bytes = Vec::new();
        content.read_to_end(&mut bytes).map_err(|e| RemoteError::Offline(e.to_string()))?;
        if blob(&bytes) != *expected {
            return Err(RemoteError::BlobMismatch);
        }
        let mut server = self.server.borrow_mut();
        if server.max_size.is_some_and(|max| expected.size > max) {
            return Err(RemoteError::BlobRejected("plik jest za duży".into()));
        }
        server.blobs.insert(expected.hash.clone(), bytes);
        drop(server);
        Faults::net(&self.faults)
    }

    fn get_blob(&mut self, hash: &Hash, out: &mut dyn Write) -> RemoteResult<()> {
        Faults::net(&self.faults)?;
        let server = self.server.borrow();
        let content = server.blobs.get(hash).ok_or_else(|| RemoteError::BlobNotFound(hash.clone()))?;
        out.write_all(content).map_err(|e| RemoteError::Offline(e.to_string()))
    }

    fn push(&mut self, tip: &Version, ops: &[Op]) -> RemoteResult<Vec<OpResult>> {
        Faults::net(&self.faults)?;
        if let Some(saved) = &self.saved {
            let saved = saved.borrow();
            let queued = &saved.state.as_ref().unwrap().outbox;
            assert!(ops.iter().all(|op| queued.contains(op)), "operacja wysłana przed zapisaniem kolejki");
        }
        self.server.borrow().knows(tip)?;
        let mut results = Vec::new();
        for op in ops {
            results.push(self.server.borrow_mut().push(op, &self.device));
            // Serwer może paść także w połowie paczki.
            Faults::net(&self.faults)?;
        }
        Ok(results)
    }
}

// --- Urządzenie ---

pub struct Device {
    pub id: String,
    pub disk: Disk,
    pub saved: Shared<Saved>,
    pub faults: Shared<Faults>,
    pub held: Shared<BTreeSet<String>>,
    /// Pliki, które skan przeoczy, choć są na dysku (np. właśnie przenoszone).
    pub unseen: Shared<BTreeSet<String>>,
    pub server: Shared<Server>,
}

impl Device {
    /// Urządzenie z pustym folderem, gotowe do pierwszego połączenia.
    pub fn new(id: &str, server: &Shared<Server>) -> Self {
        let device = Self {
            id: id.into(),
            disk: Rc::default(),
            saved: Rc::default(),
            faults: Rc::default(),
            held: Rc::default(),
            unseen: Rc::default(),
            server: server.clone(),
        };
        engine::connect(&mut device.store(), VAULT, id).unwrap();
        device
    }

    pub fn with_files(id: &str, server: &Shared<Server>, files: &[(&str, &str)]) -> Self {
        let device = Self::new(id, server);
        device.write(VAULT_TOML, TOML);
        files.iter().for_each(|(name, content)| device.write(name, content));
        device
    }

    /// To samo urządzenie po ponownym sparowaniu.
    pub fn pair_again(&mut self, id: &str) {
        self.restart();
        self.id = id.into();
        engine::connect(&mut self.store(), VAULT, id).unwrap();
    }

    fn store(&self) -> MemStore {
        MemStore { saved: self.saved.clone(), faults: self.faults.clone(), loaded: false }
    }

    pub fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        self.disk.borrow_mut().insert(name.into(), content.as_ref().to_vec());
    }

    pub fn delete(&self, name: &str) {
        self.disk.borrow_mut().remove(name).unwrap_or_else(|| panic!("brak {name}"));
    }

    pub fn read(&self, name: &str) -> Option<String> {
        self.disk.borrow().get(name).map(|c| String::from_utf8_lossy(c).into_owned())
    }

    /// Nazwy plików poza folderem konfliktów.
    pub fn names(&self) -> Vec<String> {
        let disk = self.disk.borrow();
        disk.keys().filter(|k| !k.starts_with(".titanium/")).cloned().collect()
    }

    /// Treści zachowane w folderach konfliktów pod nazwą `other`.
    pub fn others(&self) -> Vec<String> {
        let disk = self.disk.borrow();
        let others = disk.iter().filter(|(k, _)| k.contains("conflicts/") && k.contains("/other"));
        others.map(|(_, v)| String::from_utf8_lossy(v).into_owned()).collect()
    }

    pub fn conflict_count(&self) -> usize {
        self.disk.borrow().keys().filter(|k| k.ends_with("/conflict.json")).count()
    }

    /// Jeden przebieg.
    pub fn run(&self, approval: &Approval) -> Result<SyncResult, SyncError> {
        let mut fs = MemFs {
            disk: self.disk.clone(),
            faults: self.faults.clone(),
            staged: BTreeMap::new(),
            held: self.held.clone(),
            unseen: self.unseen.clone(),
        };
        let mut remote = MemRemote {
            server: self.server.clone(),
            device: self.id.clone(),
            faults: self.faults.clone(),
            saved: Some(self.saved.clone()),
        };
        engine::sync(&mut fs, &mut remote, &mut self.store(), approval, &AtomicBool::new(false))
    }

    /// Przebieg, w którym użytkownik zgadza się na wszystko.
    pub fn sync(&self) -> Result<Report, SyncError> {
        let mut approval = Approval::default();
        for _ in 0..10 {
            match self.run(&approval)? {
                SyncResult::Done(report) => return Ok(report),
                SyncResult::Paused(Paused::Join { kind, .. }) => approval.join = Some(kind),
                SyncResult::Paused(Paused::DeleteHere(paths)) => approval.delete_here = paths,
                SyncResult::Paused(Paused::DeleteThere(paths)) => approval.delete_there = paths,
                SyncResult::Paused(Paused::HistoryMismatch) => engine::reset(&mut self.store())?,
            }
        }
        panic!("ciągle czeka na zgodę");
    }

    /// Wyłącza awarie, jak po ponownym uruchomieniu komputera.
    pub fn restart(&self) {
        *self.faults.borrow_mut() = Faults::default();
    }

    /// Skąd można odzyskać treść: dysk urządzenia albo historia serwera.
    pub fn can_recover(&self, marker: &str) -> bool {
        let has = |content: &Vec<u8>| content.windows(marker.len()).any(|w| w == marker.as_bytes());
        self.disk.borrow().values().any(has) || self.server.borrow().blobs.values().any(has)
    }
}

/// Synchronizuje wszystkich do skutku i sprawdza, że mają to samo.
pub fn converge(devices: &[Device]) {
    for device in devices {
        device.restart();
    }
    let mut last = Vec::new();
    for _ in 0..4 {
        last = devices.iter().map(|d| d.sync().unwrap_or_else(|e| panic!("{}: {e}", d.id))).collect();
    }
    let expected = devices[0].server.borrow().files();
    for (device, report) in devices.iter().zip(last) {
        let idle = Report { problems: report.problems.clone(), ..Report::default() };
        assert_eq!(report, idle, "{}: po uzgodnieniu nadal coś się zmienia", device.id);
        assert_eq!(report.problems, [], "{}", device.id);
        let disk = device.disk.borrow();
        assert_eq!(disk.keys().collect::<Vec<_>>(), expected.keys().collect::<Vec<_>>(), "{}", device.id);
        assert!(*disk == expected, "{}: inne treści", device.id);
        let saved = device.saved.borrow();
        let state = saved.state.as_ref().unwrap();
        assert!(state.outbox.is_empty() && state.join == Join::Done);
        assert!(state.files.values().all(|f| f.settled()));
    }
}
