//! Zgody na dostęp AI (`mcp.json` w ustawieniach aplikacji).
//!
//! Plik leży poza vaultem, więc narzędzia MCP go nie zmienią i nie trafi
//! na inne urządzenia. Brak pliku, błąd lub inny vault pod tą samą ścieżką
//! oznacza brak dostępu.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use titanium_core::fsutil::write_atomic;
use titanium_core::Vault;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Access {
    /// AI może czytać vault.
    pub enabled: bool,
    /// AI może też zapisywać. Bez `enabled` nic nie daje.
    pub write: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct Settings {
    vaults: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    id: String,
    #[serde(flatten)]
    access: Access,
}

pub struct AccessFile(PathBuf);

impl AccessFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    fn load(&self) -> io::Result<Settings> {
        match fs::read(&self.0) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e),
        }
    }

    pub fn get(&self, vault: &Vault) -> Access {
        let (Ok(key), Ok(settings)) = (key(vault.root()), self.load()) else {
            return Access::default();
        };
        match settings.vaults.get(&key) {
            Some(entry) if entry.id == vault.config().id => entry.access,
            _ => Access::default(),
        }
    }

    pub fn set(&self, vault: &Vault, access: Access) -> io::Result<()> {
        // Uszkodzony plik i tak nie daje dostępu, więc zaczynamy od nowa.
        let mut settings = self.load().unwrap_or_default();
        settings.vaults.insert(key(vault.root())?, Entry { id: vault.config().id.clone(), access });
        self.save(&settings)
    }

    /// Cofa zgodę dla vaulta usuniętego z listy. Folder może już nie istnieć.
    pub fn forget(&self, root: &Path) -> io::Result<()> {
        let mut settings = self.load().unwrap_or_default();
        let key = key(root).unwrap_or_else(|_| root.to_string_lossy().into_owned());
        if settings.vaults.remove(&key).is_some() {
            self.save(&settings)?;
        }
        Ok(())
    }

    fn save(&self, settings: &Settings) -> io::Result<()> {
        if let Some(dir) = self.0.parent() {
            fs::create_dir_all(dir)?;
        }
        write_atomic(&self.0, &serde_json::to_vec_pretty(settings)?)
    }
}

fn key(root: &Path) -> io::Result<String> {
    Ok(fs::canonicalize(root)?.to_string_lossy().into_owned())
}
