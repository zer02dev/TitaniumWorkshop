//! Eksport bazy, odtworzenie z niego i pełne sprawdzenie danych.

use crate::db::{check_integrity, now_ms, Db};
use crate::error::{Error, Result};
use crate::mirror;
use crate::storage::{copy_durable, create_dirs, sync_dir, Storage};
use rusqlite::{Connection, OpenFlags};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use titanium_sync::fs::VaultFs;
use titanium_sync::protocol::Blob;
use titanium_sync::{Hash, SyncPath};
use ulid::Ulid;

pub fn db_path(state: &Path) -> PathBuf {
    state.join("server.db")
}

/// Blokada na czas pracy serwera albo odtwarzania.
pub fn lock(state: &Path) -> Result<File> {
    let file = OpenOptions::new().create(true).truncate(false).write(true).open(state.join("lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(Error::Internal("serwer już działa w tym folderze".into())),
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

/// Zapisuje spójną i sprawdzoną kopię bazy na dysku z danymi. Poprzednia
/// zostaje, dopóki nowa nie jest gotowa.
pub fn export(state: &Path, storage: &Storage) -> Result<()> {
    // Eksport z serwera i z polecenia nie mogą się nałożyć.
    let turn = OpenOptions::new().create(true).truncate(false).write(true).open(state.join("export.lock"))?;
    turn.lock()?;
    storage.check_space(fs::metadata(db_path(state))?.len())?;
    let dir = create_dirs(&storage.data, Path::new(".server/db-export"))?;
    private(&dir, 0o700)?;
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().contains(".tmp") {
            fs::remove_file(entry.path())?;
        }
    }
    let tmp = dir.join(format!("{}.tmp", Ulid::new()));
    let source = Connection::open_with_flags(db_path(state), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.busy_timeout(std::time::Duration::from_secs(10))?;
    source.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])?;
    {
        let copy = Connection::open(&tmp)?;
        // Jeden plik, bez dodatkowych plików WAL.
        copy.pragma_update(None, "journal_mode", "DELETE")?;
        check_integrity(&copy)?;
    }
    private(&tmp, 0o600)?;
    File::open(&tmp)?.sync_all()?;
    fs::rename(&tmp, dir.join("server.db"))?;
    Ok(sync_dir(&dir)?)
}

/// Odtwarza bazę z eksportu. Starą bazę odkłada, a wszystkie urządzenia
/// odłącza, bo starsza kopia mogłaby przywrócić dostęp odłączonym.
pub fn restore(from: &Path, state: &Path, storage: &Storage, allow_missing: bool) -> Result<String> {
    let _lock = lock(state)?;
    let new = state.join(format!("restore-{}", Ulid::new()));
    fs::create_dir(&new)?;
    private(&new, 0o700)?;
    let prepared = prepare(from, &new, storage, allow_missing);
    let summary = match prepared {
        Ok(summary) => summary,
        Err(e) => {
            let _ = fs::remove_dir_all(&new);
            return Err(e);
        }
    };
    let old = state.join(format!("before-restore-{}", Ulid::new()));
    fs::create_dir(&old)?;
    private(&old, 0o700)?;
    // Plik WAL musi być odłożony razem ze swoją bazą.
    for name in ["server.db-wal", "server.db-shm", "server.db"] {
        match fs::rename(state.join(name), old.join(name)) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    sync_dir(&old)?;
    sync_dir(state)?;
    fs::rename(new.join("server.db"), db_path(state))?;
    sync_dir(state)?;
    let _ = fs::remove_dir_all(&new);
    Ok(format!("{summary}\nPoprzednia baza: {}", old.display()))
}

fn prepare(from: &Path, dir: &Path, storage: &Storage, allow_missing: bool) -> Result<String> {
    let path = dir.join("server.db");
    copy_durable(&mut File::open(from)?, &path)?;
    private(&path, 0o600)?;
    check_integrity(&Connection::open(&path)?)?;
    let db = Db::open(&path)?;
    storage.check_instance(&db)?;

    let mut missing = 0;
    let mut entries = 0;
    let vaults = db.vault_ids()?;
    for vault in &vaults {
        let mut blobs = BTreeMap::new();
        db.check_log(vault, &mut |entry| {
            entries += 1;
            blobs.extend(entry.op.blob.iter().map(|b| (b.hash.clone(), b.size)));
        })?;
        for (hash, size) in blobs {
            missing += usize::from(!storage.has(vault, &Blob { hash, size })?);
        }
    }
    if missing > 0 && !allow_missing {
        return Err(Error::Internal(format!("brakuje {missing} treści (mimo to odtwórz: --allow-missing)")));
    }
    db.revoke_everything(now_ms())?;
    // Kopia plików może być nowsza niż ta baza, więc trzeba ją zbudować od
    // nowa. Starą odłoży serwer przy starcie, już z nową bazą.
    db.forget_mirror(mirror::SET_ASIDE, &Ulid::new().to_string())?;
    db.checkpoint()?;
    drop(db);
    File::open(&path)?.sync_all()?;
    Ok(format!("Vaulty: {}, wpisy: {entries}, brakujące treści: {missing}", vaults.len()))
}

/// Sprawdza bazę, historię, każdą treść i czytelną kopię. Danych użytkownika
/// nie zmienia. Zwraca listę problemów.
pub fn verify(state: &Path, storage: &Storage) -> Result<Vec<String>> {
    if !db_path(state).is_file() {
        return Err(Error::Internal("brakuje pliku server.db".into()));
    }
    let db = Db::open(&db_path(state))?;
    storage.check_instance(&db)?;
    check_integrity(&Connection::open_with_flags(db_path(state), OpenFlags::SQLITE_OPEN_READ_ONLY)?)?;

    let mut problems = Vec::new();
    for vault in db.vault_ids()? {
        let mut blobs = BTreeSet::new();
        let mut files: BTreeMap<SyncPath, Option<Blob>> = BTreeMap::new();
        let log = db.check_log(&vault, &mut |entry| {
            blobs.extend(entry.op.blob.iter().map(|b| (b.hash.clone(), b.size)));
            files.insert(entry.op.path.clone(), entry.op.blob.clone());
        });
        if let Err(e) = log {
            problems.push(e.to_string());
            continue;
        }
        for (hash, size) in blobs {
            let read = File::open(storage.blob_path(&vault, &hash)).and_then(|mut f| Hash::of_reader(&mut f));
            match read {
                Ok(found) if found == (hash.clone(), size) => {}
                Ok(_) => problems.push(format!("{vault}: uszkodzona treść {hash}")),
                Err(e) => problems.push(format!("{vault}: treść {hash}: {e}")),
            }
        }
        let waiting: BTreeSet<SyncPath> = db.mirror_tasks(&vault)?.into_iter().map(|t| t.path).collect();
        let scan = mirror::open(storage, &vault)?.scan()?;
        problems.extend(scan.problems.iter().map(|p| format!("{vault}/files/{}: {}", p.path, p.reason)));
        let expected: BTreeMap<SyncPath, Blob> = files.into_iter().filter_map(|(p, b)| Some((p, b?))).collect();
        let paths: BTreeSet<&SyncPath> = expected.keys().chain(scan.files.keys()).collect();
        for path in paths.into_iter().filter(|p| !waiting.contains(*p) && !scan.is_held(p)) {
            if expected.get(path) != scan.files.get(path) {
                problems.push(format!("{vault}/files/{path}: inny niż w historii"));
            }
        }
    }
    Ok(problems)
}

/// Ogranicza dostęp do właściciela.
pub fn private(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    Ok(fs::set_permissions(path, fs::Permissions::from_mode(mode))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{op, TestDb};
    use titanium_sync::api::{ErrorCode, HistoryQuery};
    use titanium_sync::protocol::Version;

    fn setup() -> (TestDb, Storage) {
        let t = TestDb::new();
        let data = t.dir.join("data");
        fs::create_dir_all(&data).unwrap();
        let s = Storage { data, max_blob: 100, reserve: 0 };
        s.check_instance(&t.db).unwrap();
        (t, s)
    }

    fn add(t: &TestDb, s: &Storage, id: &str, content: &str) {
        let full = s.blob_path("V1", &Hash::of(content.as_bytes()));
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        fs::write(full, content).unwrap();
        let op = op(id, &format!("inbox/{id}.md"), None, Some(content));
        t.push(&t.admin, "V1", &Version::genesis("V1"), vec![op]).unwrap();
    }

    #[test]
    fn export_restores_to_an_older_state_without_devices() {
        let (t, s) = setup();
        add(&t, &s, "1", "a");
        fs::write(create_dirs(&s.data, Path::new(".server/db-export")).unwrap().join("x.tmp"), "").unwrap();
        export(&t.dir, &s).unwrap();
        export(&t.dir, &s).unwrap();
        assert_eq!(fs::read_dir(s.export_dir()).unwrap().count(), 1);
        add(&t, &s, "2", "b");
        mirror::refresh(&t.db, &s, "V1").unwrap();
        assert_eq!(verify(&t.dir, &s).unwrap(), [""; 0]);

        let from = s.export_dir().join("server.db");
        let running = lock(&t.dir).unwrap();
        assert!(restore(&from, &t.dir, &s, false).is_err());
        drop(running);
        t.db.checkpoint().unwrap();
        restore(&from, &t.dir, &s, false).unwrap();

        let db = Db::open(&db_path(&t.dir)).unwrap();
        s.check_instance(&db).unwrap();
        assert_eq!(db.vault_ids().unwrap().len(), 2);
        assert_eq!(db.check_access(&t.admin, "V1").unwrap_err().code(), ErrorCode::Unauthorized);
        // Nowszy plik w czytelnej kopii nie ginie, tylko jest odkładany.
        let mut entries = 0;
        db.check_log("V1", &mut |_| entries += 1).unwrap();
        assert_eq!(entries, 1);
        // Poprzednia baza jest odłożona w całości.
        let old = fs::read_dir(&t.dir).unwrap().map(|e| e.unwrap().path());
        let old = old.into_iter().find(|p| p.to_string_lossy().contains("before-restore")).unwrap();
        let old = Db::open(&old.join("server.db")).unwrap();
        assert_eq!(old.history(&t.admin, "V1", &HistoryQuery::default()).unwrap().len(), 2);
    }

    #[test]
    fn restore_keeps_newer_readable_files_and_builds_a_new_copy() {
        let (t, s) = setup();
        add(&t, &s, "1", "a");
        // W eksporcie jest już zapisane, że kopia pliku jest aktualna.
        mirror::refresh(&t.db, &s, "V1").unwrap();
        export(&t.dir, &s).unwrap();
        add(&t, &s, "2", "b");
        mirror::refresh(&t.db, &s, "V1").unwrap();
        let files = s.vault_dir("V1").join("files");
        fs::write(files.join("inbox/1.md"), "nowsza treść").unwrap();
        // Vault, którego nie ma jeszcze w eksporcie.
        let unknown = s.vault_dir("V3").join("files/inbox");
        fs::create_dir_all(&unknown).unwrap();
        fs::write(unknown.join("x.md"), "x").unwrap();

        t.db.checkpoint().unwrap();
        restore(&s.export_dir().join("server.db"), &t.dir, &s, false).unwrap();
        let db = Db::open(&db_path(&t.dir)).unwrap();
        let aside = || {
            let mut found = Vec::new();
            for vault in ["V1", "V3"] {
                for entry in fs::read_dir(s.vault_dir(vault)).unwrap() {
                    let path = entry.unwrap().path();
                    if path.file_name().unwrap().to_string_lossy().starts_with("files-before-restore-") {
                        found.push(path);
                    }
                }
            }
            found
        };
        // Awaria po zmianie nazwy pierwszego folderu, a przed zapisem w bazie.
        let id = db.meta(mirror::SET_ASIDE).unwrap().unwrap();
        fs::rename(&files, s.vault_dir("V1").join(format!("files-before-restore-{id}"))).unwrap();
        for _ in 0..2 {
            mirror::set_aside(&db, &s).unwrap();
            mirror::refresh(&db, &s, "V1").unwrap();
            assert_eq!(fs::read_to_string(files.join("inbox/1.md")).unwrap(), "a");
            assert!(!files.join("inbox/2.md").exists());
            let old = aside();
            assert_eq!(old.len(), 2);
            assert_eq!(fs::read_to_string(old[0].join("inbox/1.md")).unwrap(), "nowsza treść");
            assert_eq!(fs::read_to_string(old[0].join("inbox/2.md")).unwrap(), "b");
            assert_eq!(fs::read_to_string(old[1].join("inbox/x.md")).unwrap(), "x");
        }
        drop(db);
        assert_eq!(verify(&t.dir, &s).unwrap(), [""; 0]);
    }

    #[test]
    fn bad_exports_change_nothing() {
        let (t, s) = setup();
        add(&t, &s, "1", "a");
        export(&t.dir, &s).unwrap();
        let from = s.export_dir().join("server.db");

        let lost = s.blob_path("V1", &Hash::of(b"a"));
        fs::rename(&lost, t.dir.join("a")).unwrap();
        assert!(restore(&from, &t.dir, &s, false).is_err());
        fs::rename(t.dir.join("a"), &lost).unwrap();

        let other = TestDb::new();
        assert!(restore(&other.dir.join("server.db"), &t.dir, &s, false).is_err());
        let mut bytes = fs::read(&from).unwrap();
        bytes.truncate(bytes.len() / 2);
        let cut = t.dir.join("cut.db");
        fs::write(&cut, bytes).unwrap();
        assert!(restore(&cut, &t.dir, &s, false).is_err());

        t.db.check_access(&t.admin, "V1").unwrap();
        assert!(fs::read_dir(&t.dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().contains("restore")));
    }

    #[test]
    fn verify_finds_damage() {
        let (t, s) = setup();
        for (id, content) in [("1", "a"), ("2", "b"), ("3", "c")] {
            add(&t, &s, id, content);
        }
        mirror::refresh(&t.db, &s, "V1").unwrap();
        fs::write(s.blob_path("V1", &Hash::of(b"a")), "X").unwrap();
        fs::remove_file(s.blob_path("V1", &Hash::of(b"b"))).unwrap();
        fs::write(s.vault_dir("V1").join("files/inbox/3.md"), "ręcznie").unwrap();
        fs::write(s.vault_dir("V1").join("files/inbox/obcy.md"), "x").unwrap();
        let problems = verify(&t.dir, &s).unwrap();
        assert_eq!(problems.len(), 4, "{problems:#?}");
    }
}
