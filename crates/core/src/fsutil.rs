//! Bezpieczny zapis plików i kosz, wspólne dla rdzenia i synchronizacji.
//!
//! Nowa treść trafia najpierw do pliku tymczasowego o unikalnej nazwie,
//! jest wypychana na dysk (`fsync`) i dopiero wtedy podmienia plik docelowy.
//! Po awarii w pliku jest cała stara albo cała nowa treść.

use crate::model::new_id;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

/// Najdłuższe czekanie na inny proces. Jeden zapis trwa ułamek sekundy.
const LOCK_TIMEOUT: Duration = Duration::from_secs(3);

/// Blokada zapisu między procesami (aplikacja i serwer MCP).
/// Zwalnia się sama, także po awarii procesu.
#[derive(Debug)]
pub struct VaultLock(#[allow(dead_code)] File);

fn lock_path(root: &Path) -> PathBuf {
    root.join(".titanium").join("write.lock")
}

/// Zakłada plik blokady. Jest lokalny: synchronizacja go pomija.
/// Istniejącego nie zmienia, bo inny proces może trzymać na nim blokadę.
pub fn create_vault_lock(root: &Path) -> io::Result<()> {
    OpenOptions::new().append(true).create(true).open(lock_path(root)).map(drop)
}

/// Blokuje vault dla innych procesów. `None` oznacza, że pliku blokady nie ma
/// (np. w kopii na serwerze) albo system plików nie obsługuje blokad.
///
/// W jednym procesie trzeba najpierw wziąć wspólny `Mutex`. Blokady nie wolno
/// brać drugi raz w tym samym wątku.
pub fn lock_vault(root: &Path) -> io::Result<Option<VaultLock>> {
    let Ok(file) = OpenOptions::new().read(true).append(true).open(lock_path(root)) else {
        return Ok(None);
    };
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(Some(VaultLock(file))),
            Err(TryLockError::Error(_)) => return Ok(None),
            Err(TryLockError::WouldBlock) if start.elapsed() >= LOCK_TIMEOUT => {
                return Err(io::Error::new(
                    ErrorKind::TimedOut,
                    "inny program zapisuje teraz w tym vaulcie, spróbuj ponownie",
                ));
            }
            Err(TryLockError::WouldBlock) => thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Zapisuje plik atomowo i trwale.
pub fn write_atomic(path: &Path, content: &[u8]) -> io::Result<()> {
    let tmp = TempFile::write(path, content)?;
    tmp.replace(path)
}

/// Podmienia plik tylko wtedy, gdy nadal zawiera `expected`.
///
/// Plik sprawdzamy po zapisaniu i `fsync` pliku tymczasowego, tuż przed
/// podmianą, bo Obsidian, iCloud czy AI nie korzystają z blokady aplikacji.
/// Zwraca `false`, gdy plik się zmienił (nic nie zostało nadpisane).
pub(crate) fn replace_if_unchanged(path: &Path, expected: &[u8], content: &[u8]) -> io::Result<bool> {
    let tmp = TempFile::write(path, content)?;
    if fs::read(path)? != expected {
        return Ok(false);
    }
    tmp.replace(path)?;
    Ok(true)
}

/// Plik tymczasowy obok docelowego. Znika, jeśli nie doszło do podmiany.
struct TempFile {
    path: PathBuf,
    done: bool,
}

impl TempFile {
    fn write(target: &Path, content: &[u8]) -> io::Result<Self> {
        // Krótka nazwa niezależna od docelowej: nie przekroczy limitu długości.
        let path = target.with_file_name(format!(".tw-{}.tmp", new_id()));
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        let tmp = Self { path, done: false };
        file.write_all(content)?;
        file.sync_all()?;
        Ok(tmp)
    }

    fn replace(mut self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)?;
        self.done = true;
        sync_parent(target);
        Ok(())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if !self.done {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Utrwala zmianę nazwy w katalogu. Plik jest już podmieniony, a nie każdy
/// system plików (i Windows) to obsługuje, więc błąd nie unieważnia zapisu.
pub fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let _ = fs::File::open(dir).and_then(|d| d.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Przenosi plik lub folder do kosza. Nazwa zaczyna się od ULID, więc nic
/// w koszu nie zostanie nadpisane.
pub fn move_to_trash(trash: &Path, full: &Path) -> io::Result<()> {
    fs::create_dir_all(trash)?;
    let name = full.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let target = trash.join(format!("{}-{}", new_id(), name_tail(&name, 200)));
    fs::rename(full, &target)?;
    sync_parent(&target);
    sync_parent(full);
    Ok(())
}

/// Końcówka nazwy (z rozszerzeniem) o długości co najwyżej `max` bajtów.
pub fn name_tail(name: &str, max: usize) -> &str {
    let mut start = name.len().saturating_sub(max);
    while !name.is_char_boundary(start) {
        start += 1;
    }
    &name[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("titanium-fs-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_and_leaves_no_temp_files() {
        let dir = temp_dir();
        let file = dir.join("a.md");
        write_atomic(&file, b"1").unwrap();
        write_atomic(&file, b"2").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"2");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);

        // Nieudana podmiana (cel jest folderem) też po sobie sprząta.
        let sub = dir.join("folder");
        fs::create_dir_all(sub.join("x")).unwrap();
        assert!(write_atomic(&sub, b"3").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn vault_lock_is_optional_exclusive_and_released() {
        let dir = temp_dir();
        fs::create_dir_all(dir.join(".titanium")).unwrap();
        assert!(lock_vault(&dir).unwrap().is_none());
        assert!(!lock_path(&dir).exists());

        create_vault_lock(&dir).unwrap();
        let held = lock_vault(&dir).unwrap().unwrap();
        create_vault_lock(&dir).unwrap();
        let other = {
            let dir = dir.clone();
            thread::spawn(move || lock_vault(&dir).unwrap().is_some())
        };
        thread::sleep(Duration::from_millis(100));
        assert!(!other.is_finished());
        drop(held);
        assert!(other.join().unwrap());

        let _held = lock_vault(&dir).unwrap().unwrap();
        assert_eq!(lock_vault(&dir).unwrap_err().kind(), ErrorKind::TimedOut);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replace_refuses_changed_file() {
        let dir = temp_dir();
        let file = dir.join("a.md");
        fs::write(&file, b"z zewnatrz").unwrap();
        assert!(!replace_if_unchanged(&file, b"stare", b"nowe").unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"z zewnatrz");
        assert!(replace_if_unchanged(&file, b"z zewnatrz", b"nowe").unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"nowe");

        // Usuniętego pliku nie odtwarzamy po cichu.
        fs::remove_file(&file).unwrap();
        assert!(replace_if_unchanged(&file, b"nowe", b"x").is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(dir).unwrap();
    }
}
