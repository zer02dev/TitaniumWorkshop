//! Czytelna kopia bieżących plików (`files/`), do awaryjnego odzyskania.
//!
//! Źródłem prawdy są dziennik i treści. Kopię można w każdej chwili
//! odtworzyć, więc jej odświeżanie nie opóźnia synchronizacji. Plik zmieniony
//! w niej ręcznie odkładamy do `changed/` i zgłaszamy, a nie nadpisujemy.

use crate::db::{Db, MirrorTask};
use crate::error::{Error, Result};
use crate::storage::{copy_durable, create_dirs, sync_dir, Storage};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::Arc;
use titanium_core::fsutil::name_tail;
use titanium_sync::api::valid_vault_id;
use titanium_sync::disk::DiskFs;
use titanium_sync::fs::{Outcome, VaultFs};
use titanium_sync::protocol::Blob;
use titanium_sync::{Hash, SyncPath};
use ulid::Ulid;

/// Tyle plików zapisujemy w bazie za jednym razem.
const BATCH: usize = 100;

/// Otwiera czytelną kopię z ochroną przed dowiązaniami, jak w aplikacji.
pub fn open(storage: &Storage, vault: &str) -> Result<DiskFs> {
    let files = create_dirs(&storage.data, &Path::new(vault).join("files"))?;
    Ok(DiskFs::new(files, storage.vault_dir(vault).join("replaced"), Arc::default(), u64::MAX)?)
}

/// Klucz w bazie: czytelne kopie trzeba odłożyć pod nazwą z tym identyfikatorem.
pub const SET_ASIDE: &str = "set_aside_files";

/// Po odtworzeniu bazy odkłada dotychczasowe `files/` wszystkich vaultów.
/// Mogą zawierać pliki nowsze niż baza, także z vaultów, których ona nie zna.
/// Trzeba to wywołać przed pierwszym [`refresh`]. Po awarii można ponowić.
pub fn set_aside(db: &Db, storage: &Storage) -> Result<()> {
    let Some(id) = db.meta(SET_ASIDE)?.filter(|id| !id.is_empty()) else {
        return Ok(());
    };
    for entry in fs::read_dir(&storage.data)? {
        let entry = entry?;
        let known = entry.file_name().to_str().is_some_and(valid_vault_id);
        if !known || !entry.file_type()?.is_dir() {
            continue;
        }
        let vault = entry.path();
        let target = vault.join(format!("files-before-restore-{id}"));
        // Cel już jest = ten folder odłożyliśmy przed awarią.
        if !target.try_exists()? && vault.join("files").try_exists()? {
            fs::rename(vault.join("files"), &target)?;
        }
        sync_dir(&vault)?;
    }
    db.add_event("mirror_set_aside", &format!("files-before-restore-{id}"))?;
    db.set_meta(SET_ASIDE, "")
}

/// Odświeża kopię vaulta. Zwraca problemy z pojedynczymi plikami.
pub fn refresh(db: &Db, storage: &Storage, vault: &str) -> Result<Vec<String>> {
    let tasks = db.mirror_tasks(vault)?;
    if tasks.is_empty() {
        return Ok(Vec::new());
    }
    let mut disk = open(storage, vault)?;
    let mut problems = Vec::new();
    for tasks in tasks.chunks(BATCH) {
        let mut done = Vec::new();
        for task in tasks {
            match update(db, storage, vault, &mut disk, task) {
                Ok(()) => done.push(task),
                Err(e) => problems.push(format!("{vault}/{}: {e}", task.path)),
            }
        }
        // Każdy trwały zapis zatrzymuje inne żądania, więc jest wspólny.
        // Po awarii pliki już odświeżone poznamy po treści.
        db.mirror_done(vault, &done)?;
    }
    // Usunięte z kopii pliki są w treściach albo w `changed/`.
    match fs::remove_dir_all(storage.vault_dir(vault).join("files/.titanium/trash")) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
        _ => Ok(problems),
    }
}

fn update(db: &Db, storage: &Storage, vault: &str, disk: &mut DiskFs, task: &MirrorTask) -> Result<()> {
    for _ in 0..3 {
        let found = current(disk, &task.path)?;
        if found == task.wanted {
            return Ok(());
        }
        if let Some(found) = found.as_ref().filter(|f| Some(*f) != task.written.as_ref()) {
            // Treść z historii to nie ręczna zmiana, tylko ślad po awarii.
            if !storage.has(vault, found)? {
                keep_changed(db, storage, vault, disk, &task.path)?;
            }
        }
        let outcome = match (&task.wanted, &found) {
            (Some(wanted), _) => {
                storage.check_space(wanted.size)?;
                let staged = disk.stage_copy(wanted, &storage.blob_path(vault, &wanted.hash))?;
                disk.put(&task.path, staged, found.as_ref())?
            }
            (None, Some(found)) => disk.remove(&task.path, found)?,
            (None, None) => return Ok(()),
        };
        if outcome == Outcome::Done {
            return Ok(());
        }
    }
    Err(Error::Internal("plik ciągle się zmienia".into()))
}

fn current(disk: &mut DiskFs, path: &SyncPath) -> Result<Option<Blob>> {
    match disk.open(path) {
        Ok(mut file) => {
            let (hash, size) = Hash::of_reader(&mut file)?;
            Ok(Some(Blob { hash, size }))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn keep_changed(db: &Db, storage: &Storage, vault: &str, disk: &mut DiskFs, path: &SyncPath) -> Result<()> {
    let dir = create_dirs(&storage.data, &Path::new(vault).join("changed"))?;
    let name = format!("{}-{}", Ulid::new(), name_tail(path.name(), 200));
    copy_durable(&mut disk.open(path)?, &dir.join(&name))?;
    db.add_event("mirror_changed", &format!("{vault}/{path} → changed/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::{op, TestDb};
    use titanium_sync::protocol::{OpResult, Version};

    struct Setup {
        t: TestDb,
        s: Storage,
        n: usize,
    }

    impl Setup {
        fn new() -> Self {
            let t = TestDb::new();
            let data = t.dir.join("data");
            fs::create_dir_all(&data).unwrap();
            Self { s: Storage { data, max_blob: 100, reserve: 0 }, t, n: 0 }
        }

        fn change(&mut self, path: &str, parent: Option<&Version>, content: Option<&str>) -> Version {
            if let Some(c) = content {
                let full = self.s.blob_path("V1", &Hash::of(c.as_bytes()));
                fs::create_dir_all(full.parent().unwrap()).unwrap();
                fs::write(full, c).unwrap();
            }
            self.n += 1;
            let op = op(&self.n.to_string(), path, parent, content);
            match self.t.push(&self.t.admin, "V1", &Version::genesis("V1"), vec![op]).unwrap().remove(0) {
                OpResult::Accepted { entry } => entry.version,
                other => panic!("{other:?}"),
            }
        }

        fn refresh(&self) -> Vec<String> {
            refresh(&self.t.db, &self.s, "V1").unwrap()
        }

        fn file(&self, rel: &str) -> std::path::PathBuf {
            self.s.vault_dir("V1").join("files").join(rel)
        }

        fn changed(&self) -> Vec<String> {
            let dir = fs::read_dir(self.s.vault_dir("V1").join("changed"));
            dir.map(|d| d.map(|e| fs::read_to_string(e.unwrap().path()).unwrap()).collect()).unwrap_or_default()
        }
    }

    #[test]
    fn follows_the_log_and_keeps_manual_changes() {
        let mut x = Setup::new();
        let a = x.change("inbox/a.md", None, Some("a"));
        let b = x.change("inbox/b", None, Some("b"));
        let c = x.change("projects/p/c.md", None, Some("c"));
        assert_eq!(x.refresh(), [""; 0]);
        assert_eq!(fs::read_to_string(x.file("inbox/a.md")).unwrap(), "a");
        assert!(x.t.db.mirror_tasks("V1").unwrap().is_empty());

        // Plik zastąpiony folderem, ręczna zmiana i ręczne usunięcie.
        x.change("inbox/b", Some(&b), None);
        x.change("inbox/b/x.md", None, Some("x"));
        fs::write(x.file("inbox/a.md"), "ręcznie").unwrap();
        x.change("inbox/a.md", Some(&a), Some("a2"));
        fs::remove_file(x.file("projects/p/c.md")).unwrap();
        x.change("projects/p/c.md", Some(&c), Some("c2"));
        assert_eq!(x.refresh(), [""; 0]);
        assert_eq!(fs::read_to_string(x.file("inbox/a.md")).unwrap(), "a2");
        assert_eq!(fs::read_to_string(x.file("inbox/b/x.md")).unwrap(), "x");
        assert_eq!(fs::read_to_string(x.file("projects/p/c.md")).unwrap(), "c2");
        assert_eq!(x.changed(), ["ręcznie"]);
        assert_eq!(x.t.db.events(&x.t.admin, None).unwrap()[0].kind, "mirror_changed");
        assert!(!x.file(".titanium/trash").exists());
    }

    #[test]
    fn interrupted_refresh_is_finished_later() {
        let mut x = Setup::new();
        let a = x.change("inbox/a.md", None, Some("a"));
        x.refresh();
        // Awaria po podmianie pliku, a przed zapisem w bazie.
        let b = x.change("inbox/a.md", Some(&a), Some("a2"));
        fs::write(x.file("inbox/a.md"), "a2").unwrap();
        x.refresh();
        // To samo, ale przed ponowieniem przyszła jeszcze nowsza wersja.
        let c = x.change("inbox/a.md", Some(&b), Some("a3"));
        fs::write(x.file("inbox/a.md"), "a3").unwrap();
        x.change("inbox/a.md", Some(&c), Some("a4"));
        x.refresh();
        assert_eq!(fs::read_to_string(x.file("inbox/a.md")).unwrap(), "a4");
        assert!(x.changed().is_empty() && x.t.db.mirror_tasks("V1").unwrap().is_empty());
    }

    #[test]
    fn one_bad_file_does_not_stop_the_rest() {
        let mut x = Setup::new();
        x.change("inbox/a.md", None, Some("a"));
        x.change("inbox/b.md", None, Some("b"));
        let lost = x.s.blob_path("V1", &Hash::of(b"a"));
        fs::remove_file(&lost).unwrap();
        assert_eq!(x.refresh().len(), 1);
        assert!(x.file("inbox/b.md").exists() && !x.file("inbox/a.md").exists());
        fs::write(lost, "a").unwrap();
        assert_eq!(x.refresh(), [""; 0]);
        assert!(x.file("inbox/a.md").exists());
    }

    #[test]
    fn copy_is_independent_and_damaged_content_is_not_used() {
        let mut x = Setup::new();
        let a = x.change("inbox/a.md", None, Some("aaaa"));
        x.refresh();
        // Zmiana pliku w miejscu nie może dotrzeć do historii.
        use std::io::Write;
        let mut file = fs::OpenOptions::new().write(true).open(x.file("inbox/a.md")).unwrap();
        file.write_all(b"X").unwrap();
        assert_eq!(fs::read_to_string(x.file("inbox/a.md")).unwrap(), "Xaaa");
        assert_eq!(fs::read_to_string(x.s.blob_path("V1", &Hash::of(b"aaaa"))).unwrap(), "aaaa");

        // Uszkodzona treść (ten sam rozmiar) nie zastępuje pliku w kopii.
        x.change("inbox/a.md", Some(&a), Some("bbbb"));
        fs::write(x.s.blob_path("V1", &Hash::of(b"bbbb")), "bbbX").unwrap();
        assert_eq!(x.refresh().len(), 1);
        assert_eq!(fs::read_to_string(x.file("inbox/a.md")).unwrap(), "Xaaa");
        assert_eq!(fs::read_dir(x.file(".titanium/tmp")).unwrap().count(), 0);
    }
}
