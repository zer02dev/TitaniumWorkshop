//! Lista znanych vaultów: zapisana w folderze konfiguracji aplikacji
//! (`vaults.json`), żeby apka pamiętała vaulty i ostatnio otwarty.
//! Same dane zostają w folderach vaultów; tu są tylko ścieżki.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Serialize, Deserialize)]
struct Registry {
    #[serde(default)]
    vaults: Vec<String>,
    #[serde(default)]
    last: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct KnownVault {
    pub path: String,
    pub name: String,
    /// Folder istnieje i jest vaultem (np. iCloud mógł go jeszcze nie pobrać).
    pub available: bool,
}

#[derive(Debug, Serialize)]
pub struct VaultList {
    pub vaults: Vec<KnownVault>,
    pub last: Option<String>,
}

pub struct Vaults {
    file: PathBuf,
}

impl Vaults {
    pub fn new(config_dir: PathBuf) -> Self {
        Self { file: config_dir.join("vaults.json") }
    }

    fn load(&self) -> Registry {
        fs::read_to_string(&self.file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save(&self, reg: &Registry) -> std::io::Result<()> {
        if let Some(dir) = self.file.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(reg).unwrap_or_default())?;
        fs::rename(tmp, &self.file)
    }

    pub fn list(&self) -> VaultList {
        let reg = self.load();
        let mut vaults: Vec<KnownVault> = reg
            .vaults
            .iter()
            .map(|p| KnownVault {
                path: p.clone(),
                name: name_of(Path::new(p)),
                available: Path::new(p).join(".titanium/vault.toml").is_file(),
            })
            .collect();
        vaults.sort_by_key(|v| v.name.to_lowercase());
        VaultList { vaults, last: reg.last }
    }

    /// Dopisuje vault do listy (jeśli go nie ma) i ustawia jako ostatnio otwarty.
    pub fn remember(&self, path: &Path) -> std::io::Result<()> {
        let path = path.to_string_lossy().into_owned();
        let mut reg = self.load();
        if !reg.vaults.contains(&path) {
            reg.vaults.push(path.clone());
        }
        reg.last = Some(path);
        self.save(&reg)
    }

    /// Usuwa vault z listy (folder zostaje nietknięty).
    pub fn forget(&self, path: &str) -> std::io::Result<()> {
        let mut reg = self.load();
        reg.vaults.retain(|p| p != path);
        if reg.last.as_deref() == Some(path) {
            reg.last = None;
        }
        self.save(&reg)
    }
}

pub fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Sprawdza nazwę nowego vaulta (to nazwa folderu).
pub fn check_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Podaj nazwę vaulta".into());
    }
    if name == "." || name == ".." || name.starts_with('.') {
        return Err("Nazwa nie może zaczynać się od kropki".into());
    }
    if name.chars().any(|c| matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()) {
        return Err("Nazwa nie może zawierać znaków / \\ : * ? \" < > |".into());
    }
    if name.chars().count() > 120 {
        return Err("Nazwa jest za długa".into());
    }
    Ok(name)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
}

/// Foldery synchronizowane przez iCloud Drive: sam iCloud Drive oraz foldery,
/// które macOS do niego podpina (Biurko i Dokumenty przy włączonej opcji
/// „Foldery Biurko i Dokumenty” są w iCloud Drive dowiązaniami do ~/Desktop i ~/Documents).
/// Każda pozycja to (prawdziwa ścieżka, nazwa widoczna w iCloud Drive).
pub fn icloud_dirs() -> Vec<(String, String)> {
    let Some(home) = home_dir() else { return Vec::new() };
    let cloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    if !cloud.is_dir() {
        return Vec::new();
    }
    let mut dirs = vec![(cloud.to_string_lossy().into_owned(), String::new())];
    if let Ok(entries) = fs::read_dir(&cloud) {
        for e in entries.flatten() {
            let is_link = e.file_type().map(|t| t.is_symlink()).unwrap_or(false);
            if !is_link {
                continue;
            }
            if let Ok(target) = fs::canonicalize(e.path()) {
                if target.is_dir() {
                    dirs.push((
                        target.to_string_lossy().into_owned(),
                        e.file_name().to_string_lossy().into_owned(),
                    ));
                }
            }
        }
    }
    dirs
}

/// Domyślne miejsce na nowy vault: iCloud Drive (jeśli jest), potem Dokumenty.
#[cfg(desktop)]
pub fn default_location() -> Option<String> {
    let home = home_dir()?;
    let candidates = [
        home.join("Library/Mobile Documents/com~apple~CloudDocs"),
        home.join("Documents"),
        home.clone(),
    ];
    candidates
        .into_iter()
        .find(|p| p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
}

/// Folder na vaulty w prywatnej pamięci aplikacji na telefonie. Inne
/// aplikacje go nie widzą, a odinstalowanie aplikacji go usuwa.
#[cfg(mobile)]
pub fn mobile_location(app: &tauri::AppHandle) -> Option<String> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().ok()?.join("vaults");
    fs::create_dir_all(&dir).ok()?;
    Some(dir.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tw-vaults-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn remembers_and_forgets() {
        let dir = temp_dir("reg");
        let v = Vaults::new(dir.clone());
        assert!(v.list().vaults.is_empty());

        v.remember(Path::new("/x/Warsztat")).unwrap();
        v.remember(Path::new("/y/Auto")).unwrap();
        v.remember(Path::new("/x/Warsztat")).unwrap();
        let list = v.list();
        assert_eq!(list.vaults.len(), 2);
        assert_eq!(list.vaults[0].name, "Auto");
        assert_eq!(list.last.as_deref(), Some("/x/Warsztat"));
        assert!(!list.vaults[0].available);

        v.forget("/x/Warsztat").unwrap();
        let list = v.list();
        assert_eq!(list.vaults.len(), 1);
        assert_eq!(list.last, None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn validates_names() {
        assert_eq!(check_name("  Warsztat "), Ok("Warsztat"));
        assert!(check_name("").is_err());
        assert!(check_name(".ukryty").is_err());
        assert!(check_name("a/b").is_err());
        assert!(check_name("E36: turbo").is_err());
    }
}
