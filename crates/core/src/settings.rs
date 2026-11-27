//! Ustawienia vaulta (w `.titanium/vault.toml`, synchronizują się razem z danymi),
//! kosz vaulta i instrukcja dla AI (`AGENTS.md`).

use crate::error::{Error, Result};
use crate::vault::{Vault, AGENTS_MD};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

/// Moduły, które można ukryć w ustawieniach.
pub const MODULE_KEYS: &[&str] = &["task", "note", "plan", "part", "log", "spec", "expense", "canvas"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VaultSettings {
    /// Kod waluty, np. `PLN`, `EUR`.
    pub currency: String,
    /// Regiony zakładane w nowym projekcie (tytuły).
    pub new_project_regions: Vec<String>,
    /// Ukryte moduły (klucze z [`MODULE_KEYS`]).
    pub hidden_modules: Vec<String>,
}

/// Zmiana ustawień: pola `None` zostają bez zmian.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SettingsPatch {
    pub currency: Option<String>,
    pub new_project_regions: Option<Vec<String>>,
    pub hidden_modules: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TrashInfo {
    /// Elementy w koszu (pliki i foldery na najwyższym poziomie).
    pub items: usize,
    /// Rozmiar w bajtach.
    pub bytes: u64,
}

impl Vault {
    pub fn settings(&self) -> VaultSettings {
        let c = self.config();
        VaultSettings {
            currency: c.currency.clone(),
            new_project_regions: c.new_project_regions.clone(),
            hidden_modules: c.hidden_modules.clone(),
        }
    }

    pub fn update_settings(&mut self, patch: SettingsPatch) -> Result<VaultSettings> {
        // Zmiany z innego urządzenia (iCloud) nie mogą przepaść przy zapisie.
        self.reload_config()?;
        let mut config = self.config().clone();
        if let Some(cur) = patch.currency {
            let cur = cur.trim().to_string();
            if cur.is_empty() || cur.chars().count() > 8 {
                return Err(Error::InvalidInput("waluta: od 1 do 8 znaków".into()));
            }
            config.currency = cur;
        }
        if let Some(regions) = patch.new_project_regions {
            let mut clean: Vec<String> = Vec::new();
            for r in regions {
                let r = r.trim().to_string();
                if !r.is_empty() && !clean.iter().any(|c| c.to_lowercase() == r.to_lowercase()) {
                    clean.push(r);
                }
            }
            if clean.len() > 40 {
                return Err(Error::InvalidInput("za dużo regionów (maks. 40)".into()));
            }
            config.new_project_regions = clean;
        }
        if let Some(hidden) = patch.hidden_modules {
            let mut clean: Vec<String> = Vec::new();
            for m in hidden {
                if !MODULE_KEYS.contains(&m.as_str()) {
                    return Err(Error::InvalidInput(format!("nieznany moduł: {m}")));
                }
                if !clean.contains(&m) {
                    clean.push(m);
                }
            }
            if clean.len() == MODULE_KEYS.len() {
                return Err(Error::InvalidInput("zostaw włączony co najmniej jeden moduł".into()));
            }
            config.hidden_modules = clean;
        }
        self.save_config(config)?;
        Ok(self.settings())
    }

    pub fn trash_info(&self) -> Result<TrashInfo> {
        let dir = self.trash_dir();
        if !dir.is_dir() {
            return Ok(TrashInfo { items: 0, bytes: 0 });
        }
        let items = fs::read_dir(&dir)?.count();
        let bytes = WalkDir::new(&dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| e.metadata().ok())
            .map(|m| m.len())
            .sum();
        Ok(TrashInfo { items, bytes })
    }

    /// Trwale usuwa zawartość kosza vaulta.
    pub fn empty_trash(&self) -> Result<()> {
        let dir = self.trash_dir();
        if !dir.is_dir() {
            return Ok(());
        }
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            remove_any(&path)?;
        }
        Ok(())
    }

    pub fn trash_dir(&self) -> std::path::PathBuf {
        self.root().join(".titanium").join("trash")
    }

    /// Nadpisuje `AGENTS.md` aktualną instrukcją z aplikacji.
    pub fn refresh_agents_md(&self) -> Result<()> {
        let path = self.root().join("AGENTS.md");
        let tmp = self.root().join(".AGENTS.md.tmp");
        fs::write(&tmp, AGENTS_MD)?;
        fs::rename(tmp, path)?;
        Ok(())
    }

    /// Czy `AGENTS.md` w vaulcie jest taki sam jak instrukcja z aplikacji.
    pub fn agents_md_current(&self) -> bool {
        fs::read_to_string(self.root().join("AGENTS.md"))
            .map(|s| s == AGENTS_MD)
            .unwrap_or(false)
    }
}

fn remove_any(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() {
        fs::remove_dir_all(path)?;
    } else {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault(tag: &str) -> (std::path::PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("tw-settings-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let vault = Vault::init(&dir).unwrap();
        (dir, vault)
    }

    #[test]
    fn updates_and_persists_settings() {
        let (dir, mut vault) = temp_vault("upd");
        assert_eq!(vault.settings().currency, "PLN");
        assert_eq!(vault.settings().new_project_regions.len(), 8);

        let s = vault
            .update_settings(SettingsPatch {
                currency: Some(" EUR ".into()),
                new_project_regions: Some(vec!["Kadłub".into(), " ".into(), "kadłub".into(), "Takielunek".into()]),
                hidden_modules: Some(vec!["canvas".into(), "spec".into(), "canvas".into()]),
            })
            .unwrap();
        assert_eq!(s.currency, "EUR");
        assert_eq!(s.new_project_regions, vec!["Kadłub", "Takielunek"]);
        assert_eq!(s.hidden_modules, vec!["canvas", "spec"]);

        let reopened = Vault::open(&dir).unwrap();
        assert_eq!(reopened.settings(), s);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn rejects_bad_settings_and_keeps_unknown_keys() {
        let (dir, _vault) = temp_vault("bad");
        let cfg = dir.join(".titanium/vault.toml");
        let src = fs::read_to_string(&cfg).unwrap() + "future_option = \"tak\"\n";
        fs::write(&cfg, src).unwrap();
        let mut vault2 = Vault::open(&dir).unwrap();

        assert!(vault2
            .update_settings(SettingsPatch { hidden_modules: Some(vec!["xyz".into()]), ..Default::default() })
            .is_err());
        let all = MODULE_KEYS.iter().map(|s| s.to_string()).collect();
        assert!(vault2
            .update_settings(SettingsPatch { hidden_modules: Some(all), ..Default::default() })
            .is_err());
        assert!(vault2
            .update_settings(SettingsPatch { currency: Some("".into()), ..Default::default() })
            .is_err());

        vault2
            .update_settings(SettingsPatch { currency: Some("USD".into()), ..Default::default() })
            .unwrap();
        assert!(fs::read_to_string(&cfg).unwrap().contains("future_option"));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn trash_info_and_empty() {
        let (dir, vault) = temp_vault("trash");
        assert_eq!(vault.trash_info().unwrap(), TrashInfo { items: 0, bytes: 0 });
        let trash = vault.trash_dir();
        fs::create_dir_all(trash.join("stary-projekt")).unwrap();
        fs::write(trash.join("stary-projekt/project.md"), "12345").unwrap();
        fs::write(trash.join("notatka.md"), "abc").unwrap();
        assert_eq!(vault.trash_info().unwrap(), TrashInfo { items: 2, bytes: 8 });
        vault.empty_trash().unwrap();
        assert_eq!(vault.trash_info().unwrap().items, 0);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn refreshes_agents_md() {
        let (dir, vault) = temp_vault("agents");
        fs::write(dir.join("AGENTS.md"), "stare").unwrap();
        assert!(!vault.agents_md_current());
        vault.refresh_agents_md().unwrap();
        assert!(vault.agents_md_current());
        let _ = fs::remove_dir_all(dir);
    }
}
