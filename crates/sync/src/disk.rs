//! Vault na prawdziwym dysku.
//!
//! Nigdy nie podążamy za dowiązaniami, także w folderach nadrzędnych. Pliki
//! zmieniamy pod blokadą wspólną z aplikacją i dopiero po ponownym
//! sprawdzeniu ich treści.

use crate::fs::{Fill, Outcome, Problem, Scan, Staged, VaultFs};
use crate::hash::{Hash, HashingWriter};
use crate::path::{key, nfc, PathError, SyncPath, AGENTS_MD, CONFLICTS, ROOTS, VAULT_TOML};
use crate::protocol::Blob;
use std::collections::HashMap;
use std::fs::{self, File, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};
use titanium_core::fsutil::{lock_vault, move_to_trash, name_tail, sync_parent, VaultLock};
use ulid::Ulid;

/// Domyślny limit pliku, taki sam jak na serwerze.
pub const MAX_FILE_SIZE: u64 = 200 * 1024 * 1024;

/// Jak długo trzymamy wersje zastąpione przez synchronizację.
const KEEP_RECOVERY: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Tak świeżym zmianom nie ufamy: kolejna mogłaby mieć ten sam czas.
const FRESH: Duration = Duration::from_secs(3);

pub struct DiskFs {
    root: PathBuf,
    /// Folder poza vaultem na wersje zastąpione przez synchronizację.
    recovery: PathBuf,
    /// Ta sama blokada, której aplikacja używa przy zapisie.
    lock: Arc<Mutex<()>>,
    max_size: u64,
    /// Skróty plików, które nie zmieniły się od poprzedniego skanu.
    cache: HashMap<PathBuf, (Stamp, Blob)>,
}

/// Cechy pliku, po których poznajemy zmianę bez czytania treści.
#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
    /// Na Uniksie numer pliku i czas zmiany wpisu, których programy nie
    /// przywracają razem z datą modyfikacji.
    unix: Option<(u64, i64, i64)>,
}

impl Stamp {
    fn new(meta: &Metadata) -> Self {
        #[cfg(unix)]
        let unix = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.ino(), meta.ctime(), meta.ctime_nsec()))
        };
        #[cfg(not(unix))]
        let unix = None;
        Self { size: meta.len(), modified: meta.modified().ok(), unix }
    }

    fn is_fresh(&self, now: SystemTime) -> bool {
        // Brak czasu lub czas z przyszłości też traktujemy jak świeżą zmianę.
        self.modified.and_then(|m| now.duration_since(m).ok()).is_none_or(|age| age < FRESH)
    }
}

impl DiskFs {
    pub fn new(
        root: impl Into<PathBuf>,
        recovery: impl Into<PathBuf>,
        lock: Arc<Mutex<()>>,
        max_size: u64,
    ) -> io::Result<Self> {
        let disk = Self::attach(root, recovery, lock, max_size)?;
        disk.clean()?;
        Ok(disk)
    }

    /// Jak `new`, ale bez sprzątania. Można używać w trakcie synchronizacji,
    /// bo nie usuwa jej plików roboczych.
    pub fn attach(
        root: impl Into<PathBuf>,
        recovery: impl Into<PathBuf>,
        lock: Arc<Mutex<()>>,
        max_size: u64,
    ) -> io::Result<Self> {
        let disk = Self { root: root.into(), recovery: recovery.into(), lock, max_size, cache: HashMap::new() };
        if !fs::metadata(&disk.root)?.is_dir() {
            return Err(io::Error::new(ErrorKind::NotADirectory, "vault nie jest folderem"));
        }
        fs::create_dir_all(&disk.recovery)?;
        Ok(disk)
    }

    /// Skanuje tylko folder konfliktów. Synchronizacja może w tym czasie
    /// zapisywać pliki, dlatego nieudany odczyt powtarzamy pod blokadą.
    pub fn scan_conflicts(&mut self) -> io::Result<Scan> {
        match self.try_scan_conflicts() {
            Ok(scan) if scan.held.is_empty() => Ok(scan),
            _ => {
                let lock = Arc::clone(&self.lock);
                let _guard = locked(&lock, &self.root)?;
                self.try_scan_conflicts()
            }
        }
    }

    fn try_scan_conflicts(&mut self) -> io::Result<Scan> {
        let mut scan = Scan::default();
        if let Some(dir) = self.find_dir(CONFLICTS)? {
            self.scan_dir_conflicts(&dir, &mut scan, &mut HashMap::new())?;
        }
        Ok(scan)
    }

    /// Usuwa pliki robocze po przerwanym przebiegu i stare kopie.
    fn clean(&self) -> io::Result<()> {
        if let Some(tmp) = self.find_dir(".titanium/tmp")? {
            for entry in fs::read_dir(tmp)? {
                let entry = entry?;
                if entry.file_type()?.is_file() && ulid_time(&entry.file_name().to_string_lossy()).is_some() {
                    fs::remove_file(entry.path())?;
                }
            }
        }
        let now = SystemTime::now();
        for entry in fs::read_dir(&self.recovery)? {
            let entry = entry?;
            let old = ulid_time(&entry.file_name().to_string_lossy())
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > KEEP_RECOVERY);
            if old && entry.file_type()?.is_file() {
                fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Prawdziwy folder na dysku albo `None`, jeśli nie istnieje. Nazwa może
    /// mieć inną wielkość liter lub zapis Unicode. Dowiązanie jest błędem.
    fn find_dir(&self, rel: &str) -> io::Result<Option<PathBuf>> {
        let mut dir = self.root.clone();
        for part in rel.split('/').filter(|p| !p.is_empty()) {
            match find(&dir, |name| name == part)?.or(find(&dir, |name| key(name) == key(part))?) {
                Some(found) => dir = found,
                None => return Ok(None),
            }
            if !fs::symlink_metadata(&dir)?.is_dir() {
                return Err(io::Error::new(ErrorKind::NotADirectory, "w ścieżce jest plik lub dowiązanie"));
            }
        }
        Ok(Some(dir))
    }

    /// Jak `find_dir`, ale tworzy brakujące foldery.
    fn make_dir(&self, rel: &str) -> io::Result<PathBuf> {
        let mut done = String::new();
        let mut dir = self.root.clone();
        for part in rel.split('/').filter(|p| !p.is_empty()) {
            done = if done.is_empty() { part.into() } else { format!("{done}/{part}") };
            dir = match self.find_dir(&done)? {
                Some(found) => found,
                None => {
                    let new = dir.join(part);
                    fs::create_dir(&new)?;
                    sync_parent(&new);
                    new
                }
            };
        }
        Ok(dir)
    }

    /// Prawdziwa ścieżka zwykłego pliku albo `None`, jeśli nie istnieje.
    fn find_file(&self, path: &SyncPath) -> io::Result<Option<PathBuf>> {
        let Some(dir) = self.find_dir(path.dir())? else {
            return Ok(None);
        };
        let Some(full) = find(&dir, |name| name == path.name())? else {
            return Ok(None);
        };
        if fs::symlink_metadata(&full)?.is_file() {
            Ok(Some(full))
        } else {
            Err(io::Error::new(ErrorKind::InvalidInput, "to nie jest zwykły plik"))
        }
    }

    /// Plik, jeśli ma dokładnie oczekiwaną treść.
    fn expect(&self, path: &SyncPath, expected: &Blob) -> io::Result<Option<PathBuf>> {
        match self.find_file(path)? {
            Some(full) if has_content(&full, expected)? => Ok(Some(full)),
            _ => Ok(None),
        }
    }

    /// Zachowuje wersję, którą zaraz zastąpimy. Dowiązanie twarde do starego
    /// pliku obejmie też zmianę zapisaną w ostatniej chwili.
    fn keep_for_recovery(&self, full: &Path) -> io::Result<PathBuf> {
        let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let copy = self.recovery.join(format!("{}-{}", Ulid::new(), name_tail(&name, 200)));
        if fs::hard_link(full, &copy).is_err() {
            let mut out = OpenOptions::new().write(true).create_new(true).open(&copy)?;
            io::copy(&mut File::open(full)?, &mut out)?;
            out.sync_all()?;
        }
        sync_parent(&copy);
        Ok(copy)
    }

    fn put_locked(&self, path: &SyncPath, tmp: &Path, expected: Option<&Blob>) -> io::Result<Outcome> {
        let Some(expected) = expected else {
            let dir = self.make_dir(path.dir())?;
            if let Some(found) = find(&dir, |name| key(name) == key(path.name()))? {
                if !fs::symlink_metadata(&found)?.is_dir() {
                    return Ok(Outcome::Changed);
                }
                // Pusty folder nie jest synchronizowany, więc może ustąpić miejsca.
                fs::remove_dir(&found)
                    .map_err(|e| io::Error::new(e.kind(), "w miejscu pliku jest folder"))?;
            }
            let full = dir.join(path.name());
            // Dowiązanie twarde, w przeciwieństwie do zmiany nazwy, niczego nie nadpisze.
            match fs::hard_link(tmp, &full) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(Outcome::Changed),
                Err(_) if fs::symlink_metadata(&full).is_ok() => return Ok(Outcome::Changed),
                Err(_) => fs::rename(tmp, &full)?,
            }
            sync_parent(&full);
            return Ok(Outcome::Done);
        };
        let Some(full) = self.find_file(path)? else {
            return Ok(Outcome::Changed);
        };
        fs::set_permissions(tmp, fs::metadata(&full)?.permissions())?;
        let copy = self.keep_for_recovery(&full)?;
        // Ostatnie sprawdzenie tuż przed podmianą.
        if !has_content(&full, expected)? {
            fs::remove_file(copy)?;
            return Ok(Outcome::Changed);
        }
        fs::rename(tmp, &full)?;
        sync_parent(&full);
        Ok(Outcome::Done)
    }

    /// Usuwa puste foldery po pliku `full`. `projects`, `inbox`
    /// i `.titanium` zostają.
    fn remove_empty_dirs(&self, full: &Path) {
        let mut dir = full.parent();
        while let Some(d) = dir.filter(|d| d.parent().is_some_and(|p| p != self.root && p.starts_with(&self.root))) {
            if fs::remove_dir(d).is_err() {
                break;
            }
            dir = d.parent();
        }
    }

    fn scan_dir(&mut self, dir: &Path, rel: &str, scan: &mut Scan, cache: &mut HashMap<PathBuf, (Stamp, Blob)>) -> io::Result<()> {
        for entry in fs::read_dir(dir).map_err(|e| in_dir(rel, e))? {
            let entry = entry.map_err(|e| in_dir(rel, e))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                let shown = join(rel, &name.to_string_lossy());
                scan.problems.push(Problem { path: shown, reason: "nazwa nie jest w UTF-8".into() });
                continue;
            };
            // Plik iCloud, którego nie ma na tym komputerze: `.nazwa.icloud`.
            if let Some(real) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
                scan.hold(&join(rel, &nfc(real)), "plik nie jest pobrany z iCloud");
                continue;
            }
            let rel = join(rel, &nfc(name));
            let path = match SyncPath::new(&rel) {
                Ok(path) => path,
                Err(PathError::Ignored) => continue,
                Err(e) => {
                    scan.problems.push(Problem { path: rel, reason: e.to_string() });
                    continue;
                }
            };
            let full = entry.path();
            let kind = entry.file_type().map_err(|e| in_dir(&rel, e))?;
            if kind.is_dir() {
                self.scan_dir(&full, &rel, scan, cache)?;
            } else {
                self.scan_file(full, path, scan, cache);
            }
        }
        Ok(())
    }

    fn scan_file(&mut self, full: PathBuf, path: SyncPath, scan: &mut Scan, cache: &mut HashMap<PathBuf, (Stamp, Blob)>) {
        let result = (|| {
            let before = fs::symlink_metadata(&full).map_err(|e| e.to_string())?;
            if !before.is_file() {
                return Err("dowiązania i pliki specjalne nie są synchronizowane".to_string());
            }
            if before.len() > self.max_size {
                return Err(format!("plik jest większy niż {} MB", self.max_size / 1024 / 1024));
            }
            let stamp = Stamp::new(&before);
            if let Some((_, blob)) = self.cache.get(&full).filter(|(s, _)| *s == stamp) {
                return Ok((stamp, blob.clone(), false));
            }
            let now = SystemTime::now();
            let (hash, size) = File::open(&full)
                .and_then(|mut f| Hash::of_reader(&mut f))
                .map_err(|e| format!("nie można odczytać pliku: {e}"))?;
            let after = fs::symlink_metadata(&full).map_err(|e| e.to_string())?;
            if Stamp::new(&after) != stamp || size != stamp.size {
                return Err("plik zmienił się w trakcie odczytu".to_string());
            }
            let fresh = stamp.is_fresh(now);
            Ok((stamp, Blob { hash, size }, fresh))
        })();
        match result {
            Ok((stamp, blob, fresh)) => {
                if !fresh {
                    cache.insert(full, (stamp, blob.clone()));
                }
                // Ta sama nazwa w dwóch zapisach Unicode (możliwe na Linuksie).
                if scan.files.insert(path.clone(), blob).is_some() {
                    scan.hold(path.as_str(), "dwa pliki o tej samej nazwie w różnym zapisie Unicode");
                }
            }
            Err(reason) => scan.hold(path.as_str(), reason),
        }
    }
}

impl VaultFs for DiskFs {
    fn scan(&mut self) -> io::Result<Scan> {
        let mut scan = Scan::default();
        let mut cache = HashMap::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let (full, kind) = (entry.path(), entry.file_type()?);
            let dir = kind.is_dir();
            match name.as_str() {
                ".titanium" if dir => {}
                AGENTS_MD if !dir => {
                    if let Ok(path) = SyncPath::new(AGENTS_MD) {
                        self.scan_file(full, path, &mut scan, &mut cache);
                    }
                }
                root if ROOTS.contains(&root) && dir => self.scan_dir(&full, root, &mut scan, &mut cache)?,
                root if [".titanium", AGENTS_MD, "projects", "inbox"].iter().any(|r| key(r) == key(root)) => {
                    scan.hold(root, "zła wielkość liter w nazwie albo nieprawidłowy typ");
                }
                ".AGENTS.md.icloud" => scan.hold(AGENTS_MD, "plik nie jest pobrany z iCloud"),
                hidden if hidden.starts_with('.') => {}
                _ => scan.problems.push(Problem { path: name, reason: "poza folderami projects i inbox".into() }),
            }
        }
        if let Some(dir) = self.find_dir(".titanium")? {
            for name in [VAULT_TOML, CONFLICTS] {
                let name = name.trim_start_matches(".titanium/");
                let Some(full) = find(&dir, |n| n == name)? else {
                    if find(&dir, |n| n == format!(".{name}.icloud"))?.is_some() {
                        scan.hold(&format!(".titanium/{name}"), "plik nie jest pobrany z iCloud");
                    }
                    continue;
                };
                let is_dir = fs::symlink_metadata(&full)?.is_dir();
                match SyncPath::new(VAULT_TOML) {
                    Ok(path) if name == "vault.toml" => self.scan_file(full, path, &mut scan, &mut cache),
                    _ if is_dir => self.scan_dir_conflicts(&full, &mut scan, &mut cache)?,
                    _ => scan.hold(CONFLICTS, "to nie jest folder"),
                }
            }
        }
        self.cache = cache;
        scan.hold_clashes();
        Ok(scan)
    }

    fn open(&mut self, path: &SyncPath) -> io::Result<Box<dyn Read>> {
        match self.find_file(path)? {
            Some(full) => Ok(Box::new(File::open(full)?)),
            None => Err(ErrorKind::NotFound.into()),
        }
    }

    fn stage(&mut self, blob: &Blob, fill: Fill) -> io::Result<Staged> {
        let id = Ulid::new().to_string();
        let tmp = self.make_dir(".titanium/tmp")?.join(&id);
        let file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        let mut out = HashingWriter::new(Limited { inner: file, left: blob.size });
        let result = fill(&mut out).and_then(|()| {
            let (limited, hash, size) = out.finish();
            if hash != blob.hash || size != blob.size {
                return Err(ErrorKind::InvalidData.into());
            }
            limited.inner.sync_all()
        });
        match result {
            Ok(()) => Ok(Staged { id, blob: blob.clone() }),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(e)
            }
        }
    }

    fn put(&mut self, path: &SyncPath, staged: Staged, expected: Option<&Blob>) -> io::Result<Outcome> {
        let tmp = self.make_dir(".titanium/tmp")?.join(&staged.id);
        let lock = Arc::clone(&self.lock);
        let _guard = locked(&lock, &self.root)?;
        let result = self.put_locked(path, &tmp, expected);
        let _ = fs::remove_file(&tmp);
        result
    }

    fn remove(&mut self, path: &SyncPath, expected: &Blob) -> io::Result<Outcome> {
        let lock = Arc::clone(&self.lock);
        let _guard = locked(&lock, &self.root)?;
        let Some(full) = self.expect(path, expected)? else {
            return Ok(Outcome::Changed);
        };
        let trash = self.make_dir(".titanium/trash")?;
        move_to_trash(&trash, &full)?;
        self.remove_empty_dirs(&full);
        Ok(Outcome::Done)
    }

    fn rename(&mut self, from: &SyncPath, to: &SyncPath, expected: &Blob) -> io::Result<Outcome> {
        let lock = Arc::clone(&self.lock);
        let _guard = locked(&lock, &self.root)?;
        let Some(full) = self.expect(from, expected)? else {
            return Ok(Outcome::Changed);
        };
        let dir = self.make_dir(to.dir())?;
        if find(&dir, |name| key(name) == key(to.name()))?.is_some() {
            return Ok(Outcome::Changed);
        }
        let target = dir.join(to.name());
        fs::rename(&full, &target)?;
        sync_parent(&target);
        sync_parent(&full);
        self.remove_empty_dirs(&full);
        Ok(Outcome::Done)
    }
}

impl DiskFs {
    /// Jak `stage`, ale treść bierze z pliku. Na Btrfs i APFS `fs::copy`
    /// współdzieli jego miejsce na dysku, a gdzie indziej zwyczajnie kopiuje.
    /// Późniejsza zmiana jednego pliku nie zmienia drugiego.
    pub fn stage_copy(&mut self, blob: &Blob, source: &Path) -> io::Result<Staged> {
        let id = Ulid::new().to_string();
        let tmp = self.make_dir(".titanium/tmp")?.join(&id);
        let result = fs::copy(source, &tmp).and_then(|_| {
            // Sprawdzamy gotową kopię, bo `source` mógł być uszkodzony.
            if !has_content(&tmp, blob)? {
                return Err(ErrorKind::InvalidData.into());
            }
            OpenOptions::new().write(true).open(&tmp)?.sync_all()
        });
        if let Err(e) = result {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(Staged { id, blob: blob.clone() })
    }

    /// Konflikty leżą w ukrytym folderze, a dozwolone jest tylko `<id>/<plik>`.
    fn scan_dir_conflicts(&mut self, dir: &Path, scan: &mut Scan, cache: &mut HashMap<PathBuf, (Stamp, Blob)>) -> io::Result<()> {
        for entry in fs::read_dir(dir).map_err(|e| in_dir(CONFLICTS, e))? {
            let entry = entry.map_err(|e| in_dir(CONFLICTS, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = join(CONFLICTS, &nfc(&name));
            if let Some(real) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")) {
                scan.hold(&join(CONFLICTS, &nfc(real)), "plik nie jest pobrany z iCloud");
            } else if name.starts_with('.') {
                continue;
            } else if entry.file_type().map_err(|e| in_dir(&rel, e))?.is_dir() {
                self.scan_dir(&entry.path(), &rel, scan, cache)?;
            } else {
                scan.hold(&rel, "nieoczekiwany plik w folderze konfliktów");
            }
        }
        Ok(())
    }
}

/// Szuka w folderze wpisu o nazwie (w postaci NFC) spełniającej warunek.
fn find(dir: &Path, matches: impl Fn(&str) -> bool) -> io::Result<Option<PathBuf>> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| matches(&nfc(name))) {
            return Ok(Some(entry.path()));
        }
    }
    Ok(None)
}

fn has_content(full: &Path, expected: &Blob) -> io::Result<bool> {
    let mut file = File::open(full)?;
    if file.metadata()?.len() != expected.size {
        return Ok(false);
    }
    let (hash, size) = Hash::of_reader(&mut file)?;
    Ok(hash == expected.hash && size == expected.size)
}

/// Blokada chroni pliki, a nie dane w pamięci, więc panika innego wątku
/// nie psuje jej zawartości.
///
/// Druga blokada działa między procesami. Jest pierwsza w krotce, więc
/// zwalnia się przed `Mutex`.
fn locked<'a>(lock: &'a Mutex<()>, root: &Path) -> io::Result<(Option<VaultLock>, MutexGuard<'a, ()>)> {
    let guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    Ok((lock_vault(root)?, guard))
}

fn join(rel: &str, name: &str) -> String {
    format!("{rel}/{name}")
}

fn in_dir(rel: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("nie można odczytać {rel}: {e}"))
}

/// Czas z nazwy zaczynającej się od ULID.
fn ulid_time(name: &str) -> Option<SystemTime> {
    Some(Ulid::from_string(name.get(..26)?).ok()?.datetime())
}

/// Nie zapisze więcej, niż zapowiedziano.
struct Limited<W> {
    inner: W,
    left: u64,
}

impl<W: Write> Write for Limited<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() as u64 > self.left {
            return Err(ErrorKind::InvalidData.into());
        }
        let n = self.inner.write(buf)?;
        self.left -= n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Temp {
        base: PathBuf,
        fs: DiskFs,
    }

    impl Temp {
        fn new() -> Self {
            let base = std::env::temp_dir().join(format!("tw-disk-{}", Ulid::new()));
            for dir in ["vault/.titanium", "vault/projects", "vault/inbox"] {
                fs::create_dir_all(base.join(dir)).unwrap();
            }
            fs::write(base.join("vault/.titanium/vault.toml"), "id = \"V\"").unwrap();
            let fs = DiskFs::new(base.join("vault"), base.join("recovery"), Arc::default(), 1000).unwrap();
            Self { base, fs }
        }

        fn full(&self, rel: &str) -> PathBuf {
            self.base.join("vault").join(rel)
        }

        fn write(&self, rel: &str, content: &str) {
            fs::create_dir_all(self.full(rel).parent().unwrap()).unwrap();
            fs::write(self.full(rel), content).unwrap();
        }

        fn read(&self, rel: &str) -> String {
            fs::read_to_string(self.full(rel)).unwrap()
        }

        fn stage(&mut self, content: &str) -> Staged {
            self.fs.stage(&blob(content), &mut |w| w.write_all(content.as_bytes())).unwrap()
        }

        fn put(&mut self, rel: &str, content: &str, expected: Option<&str>) -> io::Result<Outcome> {
            let staged = self.stage(content);
            let result = self.fs.put(&p(rel), staged, expected.map(blob).as_ref());
            assert_eq!(fs::read_dir(self.full(".titanium/tmp")).unwrap().count(), 0, "został plik roboczy");
            result
        }

        fn recovered(&self) -> Vec<String> {
            let entries = fs::read_dir(self.base.join("recovery")).unwrap();
            entries.map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect()
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn blob(content: &str) -> Blob {
        Blob { hash: Hash::of(content.as_bytes()), size: content.len() as u64 }
    }

    fn p(s: &str) -> SyncPath {
        SyncPath::new(s).unwrap()
    }

    fn paths(scan: &Scan) -> Vec<&str> {
        scan.files.keys().map(SyncPath::as_str).collect()
    }

    #[test]
    fn scans_only_synced_files() {
        let mut t = Temp::new();
        for rel in [
            "AGENTS.md",
            "projects/a/project.md",
            "projects/a/.hidden/x.md",
            "inbox/.DS_Store",
            "inbox/z\u{0301}ro\u{0301}dło.md",
            ".titanium/trash/x.md",
            ".titanium/conflicts/c1/conflict.json",
            "notatka.md",
        ] {
            t.write(rel, "x");
        }
        t.write("inbox/big.bin", &"x".repeat(1001));
        t.write("inbox/.chmura.md.icloud", "");
        let scan = t.fs.scan().unwrap();
        assert_eq!(
            paths(&scan),
            [".titanium/conflicts/c1/conflict.json", VAULT_TOML, AGENTS_MD, "inbox/źródło.md", "projects/a/project.md"]
        );
        assert!(scan.is_held(&p("inbox/big.bin")) && scan.is_held(&p("inbox/chmura.md")));
        assert!(scan.problems.iter().any(|x| x.path == "notatka.md"));
        // Nazwę zapisaną jako NFD nadal da się otworzyć i usunąć.
        let source = p("inbox/źródło.md");
        assert!(t.fs.open(&source).is_ok());
        assert_eq!(t.fs.remove(&source, &blob("x")).unwrap(), Outcome::Done);
    }

    #[test]
    fn scan_notices_every_change() {
        let mut t = Temp::new();
        t.write("inbox/a.md", "1111");
        let old = SystemTime::now() - Duration::from_secs(60);
        let set_time = |t: &Temp| {
            File::options().write(true).open(t.full("inbox/a.md")).unwrap().set_modified(old).unwrap()
        };
        set_time(&t);
        assert_eq!(t.fs.scan().unwrap().files[&p("inbox/a.md")], blob("1111"));
        assert!(t.fs.cache.contains_key(&t.full("inbox/a.md")));
        assert_eq!(t.fs.scan().unwrap().files[&p("inbox/a.md")], blob("1111"));
        // Ten sam rozmiar i przywrócona data modyfikacji.
        t.write("inbox/a.md", "2222");
        #[cfg(unix)]
        set_time(&t);
        assert_eq!(t.fs.scan().unwrap().files[&p("inbox/a.md")], blob("2222"));
    }

    #[test]
    fn put_never_overwrites_unexpected_content() {
        let mut t = Temp::new();
        assert_eq!(t.put("projects/a/b/x.md", "1", None).unwrap(), Outcome::Done);
        assert_eq!(t.put("projects/a/b/x.md", "2", None).unwrap(), Outcome::Changed);
        assert_eq!(t.put("projects/a/b/x.md", "2", Some("inne")).unwrap(), Outcome::Changed);
        assert_eq!(t.put("projects/a/b/brak.md", "2", Some("1")).unwrap(), Outcome::Changed);
        assert!(t.recovered().is_empty());
        assert_eq!(t.put("projects/a/b/x.md", "2", Some("1")).unwrap(), Outcome::Done);
        assert_eq!((t.read("projects/a/b/x.md"), t.recovered()), ("2".into(), vec!["1".into()]));
        // Inna wielkość liter w nazwie pliku to kolizja, a w folderze ten sam folder.
        assert_eq!(t.put("projects/a/b/X.md", "3", None).unwrap(), Outcome::Changed);
        assert_eq!(t.put("projects/A/b/y.md", "3", None).unwrap(), Outcome::Done);
        assert_eq!(t.read("projects/a/b/y.md"), "3");
        // Pusty folder ustępuje miejsca, a niepusty nie.
        fs::create_dir(t.full("inbox/f")).unwrap();
        assert_eq!(t.put("inbox/f", "4", None).unwrap(), Outcome::Done);
        t.write("inbox/g/x.md", "");
        assert!(t.put("inbox/g", "4", None).is_err());
    }

    #[test]
    fn bad_downloads_leave_nothing() {
        let mut t = Temp::new();
        for sent in ["abd", "ab", "abcd"] {
            let staged = t.fs.stage(&blob("abc"), &mut |w| w.write_all(sent.as_bytes()));
            assert_eq!(staged.err().map(|e| e.kind()), Some(ErrorKind::InvalidData), "{sent}");
        }
        assert!(t.fs.stage(&blob("abc"), &mut |_| Err(ErrorKind::StorageFull.into())).is_err());
        assert_eq!(fs::read_dir(t.full(".titanium/tmp")).unwrap().count(), 0);
        // Plik po przerwanym przebiegu znika przy następnym uruchomieniu.
        t.stage("abc");
        DiskFs::new(t.full(""), t.base.join("recovery"), Arc::default(), 1000).unwrap();
        assert_eq!(fs::read_dir(t.full(".titanium/tmp")).unwrap().count(), 0);
    }

    #[test]
    fn remove_goes_to_trash_and_cleans_empty_dirs() {
        let mut t = Temp::new();
        t.write("projects/a/b/x.md", "1");
        assert_eq!(t.fs.remove(&p("projects/a/b/x.md"), &blob("2")).unwrap(), Outcome::Changed);
        assert_eq!(t.fs.remove(&p("projects/a/b/x.md"), &blob("1")).unwrap(), Outcome::Done);
        assert_eq!(t.fs.remove(&p("projects/a/b/x.md"), &blob("1")).unwrap(), Outcome::Changed);
        assert!(!t.full("projects/a").exists() && t.full("projects").exists());
        let trashed = fs::read_dir(t.full(".titanium/trash")).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read_to_string(trashed).unwrap(), "1");
    }

    #[test]
    fn rename_never_overwrites() {
        let mut t = Temp::new();
        t.write("inbox/a.md", "1");
        t.write("inbox/B.md", "2");
        assert_eq!(t.fs.rename(&p("inbox/a.md"), &p("inbox/b.md"), &blob("1")).unwrap(), Outcome::Changed);
        assert_eq!(t.fs.rename(&p("inbox/a.md"), &p("inbox/c.md"), &blob("x")).unwrap(), Outcome::Changed);
        assert_eq!(t.fs.rename(&p("inbox/a.md"), &p("inbox/c.md"), &blob("1")).unwrap(), Outcome::Done);
        assert_eq!((t.read("inbox/c.md"), t.read("inbox/B.md")), ("1".into(), "2".into()));
    }

    #[test]
    fn missing_or_renamed_roots() {
        let mut t = Temp::new();
        fs::rename(t.full("projects"), t.full("projects2")).unwrap();
        fs::rename(t.full("projects2"), t.full("Projects")).unwrap();
        assert!(t.fs.scan().unwrap().is_held(&p("projects/a/x.md")));
        fs::rename(t.full(""), t.base.join("gdzie-indziej")).unwrap();
        assert!(t.fs.scan().is_err());
        fs::rename(t.base.join("gdzie-indziej"), t.full("")).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_never_followed() {
        use std::os::unix::fs::symlink;
        let mut t = Temp::new();
        let outside = t.base.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("x.md"), "1").unwrap();
        symlink(&outside, t.full("projects/link")).unwrap();
        symlink(outside.join("x.md"), t.full("inbox/x.md")).unwrap();

        let scan = t.fs.scan().unwrap();
        assert_eq!(paths(&scan), [VAULT_TOML]);
        assert!(scan.is_held(&p("projects/link/x.md")) && scan.is_held(&p("inbox/x.md")));
        for rel in ["projects/link/x.md", "inbox/x.md"] {
            assert!(t.fs.open(&p(rel)).is_err(), "{rel}");
            assert!(t.put(rel, "2", Some("1")).is_err(), "{rel}");
            assert!(t.fs.remove(&p(rel), &blob("1")).is_err(), "{rel}");
        }
        assert!(t.put("projects/link/new.md", "2", None).is_err());
        assert_eq!(t.put("inbox/x.md", "2", None).unwrap(), Outcome::Changed);
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        assert_eq!(fs::read_to_string(outside.join("x.md")).unwrap(), "1");
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folder_stops_the_scan_and_file_is_held() {
        use std::os::unix::fs::PermissionsExt;
        let mut t = Temp::new();
        t.write("inbox/a.md", "1");
        t.write("projects/a/x.md", "1");
        let mode = |t: &Temp, rel: &str, m| fs::set_permissions(t.full(rel), fs::Permissions::from_mode(m)).unwrap();
        mode(&t, "inbox/a.md", 0o000);
        let readable_anyway = File::open(t.full("inbox/a.md")).is_ok();
        if !readable_anyway {
            assert!(t.fs.scan().unwrap().is_held(&p("inbox/a.md")));
            mode(&t, "projects/a", 0o000);
            assert!(t.fs.scan().is_err());
            mode(&t, "projects/a", 0o755);
        }
    }
}
