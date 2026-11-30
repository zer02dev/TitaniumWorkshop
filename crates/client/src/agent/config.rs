//! Ustawienia synchronizacji na tym urządzeniu. Nie ma tu sekretów.

use super::{text, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use titanium_core::fsutil::write_atomic;
use titanium_sync::api::Me;
use titanium_sync::Hash;
use ulid::Ulid;

const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Server {
    pub address: String,
    pub fingerprint: Hash,
    /// Nazwa wpisu z tokenem w magazynie haseł.
    pub key: String,
    pub me: Me,
}

/// Rozpoczęte parowanie: token jest zapisany, ale nie ma jeszcze odpowiedzi.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pending {
    pub code_id: String,
    pub key: String,
}

/// Folder połączony z vaultem na serwerze.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub id: String,
    pub vault_id: String,
    pub root: PathBuf,
    /// Cechy folderu z chwili połączenia (zob. [`folder_id`]).
    pub folder: String,
}

impl Link {
    pub fn new(vault_id: &str, root: &Path) -> Result<Self> {
        Ok(Self {
            id: Ulid::new().to_string(),
            vault_id: vault_id.into(),
            root: root.into(),
            folder: folder_id(root).map_err(text)?,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    format: u32,
    pub server: Option<Server>,
    pub pending: Option<Pending>,
    pub links: Vec<Link>,
}

impl Config {
    pub fn load(dir: &Path) -> Result<Self> {
        let bad = |e: String| format!("Nie można odczytać ustawień synchronizacji: {e}");
        let config: Self = match fs::read(dir.join("config.json")) {
            Ok(json) => serde_json::from_slice(&json).map_err(|e| bad(e.to_string()))?,
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Self { format: FORMAT, server: None, pending: None, links: Vec::new() }
            }
            Err(e) => return Err(bad(e.to_string())),
        };
        match config.format {
            FORMAT => Ok(config),
            _ => Err(bad("pochodzą z innej wersji aplikacji".into())),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(text)?;
        write_atomic(&dir.join("config.json"), &json)
            .map_err(|e| format!("Nie można zapisać ustawień synchronizacji: {e}"))
    }

    pub fn link(&self, root: &Path) -> Option<&Link> {
        self.links.iter().find(|l| l.root == root)
    }

    /// Usuwa stan połączeń, których już nie ma. Dopiero przy starcie, bo
    /// wcześniej mógł z niego jeszcze korzystać kończący się przebieg.
    pub fn remove_old_states(&self, dir: &Path) {
        for entry in fs::read_dir(dir.join("state")).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
            if is_dir && Ulid::from_string(&name).is_ok() && !self.links.iter().any(|l| l.id == name) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// Rozpoznaje, że w tym samym miejscu jest inny folder, np. odtworzony
/// z kopii. Ze starym stanem jego starsze pliki wyglądałyby jak nowe zmiany.
pub fn folder_id(root: &Path) -> std::io::Result<String> {
    let meta = fs::metadata(root)?;
    let created = meta.created().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis());
    #[cfg(unix)]
    let inode = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let inode = 0;
    Ok(format!("{inode}-{created}"))
}

/// Popularna usługa, która synchronizuje ten folder, rozpoznana po ścieżce
/// albo po plikach Syncthinga. To pomoc, a nie pełne sprawdzenie.
pub fn cloud_service(root: &Path) -> Option<&'static str> {
    // Folder może jeszcze nie istnieć, więc rozwijamy dowiązania od pierwszego,
    // który istnieje. Sprawdzamy też podaną ścieżkę.
    let real = root.ancestors().find_map(|dir| {
        let rest = root.strip_prefix(dir).ok()?;
        Some(fs::canonicalize(dir).ok()?.join(rest))
    });
    service_of(root).or_else(|| service_of(&real?))
}

fn service_of(path: &Path) -> Option<&'static str> {
    for dir in path.ancestors() {
        let name = dir.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let parent = dir.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase());
        let in_library = parent.as_deref() == Some("library");
        if (in_library && name == "mobile documents") || name == "iclouddrive" || name == "icloud drive" {
            return Some("iCloud Drive");
        }
        let starts = |service: &str| {
            name.strip_prefix(service).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-']))
        };
        if starts("dropbox") {
            return Some("Dropbox");
        }
        if starts("onedrive") {
            return Some("OneDrive");
        }
        if starts("googledrive") || starts("google drive") {
            return Some("Dysk Google");
        }
        if in_library && name == "cloudstorage" {
            return Some("dysk w chmurze");
        }
        if dir.join(".stfolder").exists() {
            return Some("Syncthing");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_other_sync_services() {
        for (path, service) in [
            ("/Users/x/Library/Mobile Documents/com~apple~CloudDocs/V", Some("iCloud Drive")),
            ("/Users/x/Library/CloudStorage/Dropbox/V", Some("Dropbox")),
            ("/Users/x/Library/CloudStorage/OneDrive-Firma/V", Some("OneDrive")),
            ("/Users/x/Library/CloudStorage/GoogleDrive-a@b.c/V", Some("Dysk Google")),
            ("/Users/x/Library/CloudStorage/Box/V", Some("dysk w chmurze")),
            ("/home/x/Dropbox (Firma)/V", Some("Dropbox")),
            ("/Users/x/Vaults/V", None),
            ("/Users/x/Dropboxowe notatki/V", None),
        ] {
            assert_eq!(service_of(Path::new(path)), service, "{path}");
        }
        let dir = std::env::temp_dir().join(format!("tw-config-{}", Ulid::new()));
        fs::create_dir_all(dir.join(".stfolder")).unwrap();
        assert_eq!(cloud_service(&dir.join("a/jeszcze nie ma")), Some("Syncthing"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn damaged_settings_are_an_error_and_old_states_go_away() {
        let dir = std::env::temp_dir().join(format!("tw-config-{}", Ulid::new()));
        fs::create_dir_all(&dir).unwrap();
        let mut config = Config::load(&dir).unwrap();
        let link = Link::new("V1", &dir).unwrap();
        let old = Ulid::new().to_string();
        for name in [&link.id, &old, "inne"] {
            fs::create_dir_all(dir.join("state").join(name)).unwrap();
        }
        config.links.push(link.clone());
        config.save(&dir).unwrap();
        let config = Config::load(&dir).unwrap();
        assert_eq!(config.link(&dir), Some(&link));
        config.remove_old_states(&dir);
        let left = |name: &str| dir.join("state").join(name).exists();
        assert!(left(&link.id) && left("inne") && !left(&old));

        fs::write(dir.join("config.json"), "{").unwrap();
        assert!(Config::load(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn replaced_folder_is_noticed() {
        let dir = std::env::temp_dir().join(format!("tw-config-{}", Ulid::new()));
        fs::create_dir_all(&dir).unwrap();
        let before = folder_id(&dir).unwrap();
        fs::write(dir.join("a"), "1").unwrap();
        assert_eq!(folder_id(&dir).unwrap(), before);
        let old = dir.with_extension("old");
        fs::rename(&dir, &old).unwrap();
        fs::create_dir_all(&dir).unwrap();
        assert_ne!(folder_id(&dir).unwrap(), before);
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(old).unwrap();
    }
}
