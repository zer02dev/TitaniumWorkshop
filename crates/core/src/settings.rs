//! Ustawienia vaulta (w `.titanium/vault.toml`, synchronizują się razem z danymi),
//! kosz vaulta i instrukcja dla AI (`AGENTS.md`).

use crate::error::{Error, Result};
use crate::fsutil::write_atomic;
use crate::model::{ObjectBase, ObjectPatch, ObjectType};
use crate::store::slugify;
use crate::vault::{default_task_statuses, RegionCategory, TaskStatus, Vault, AGENTS_MD, DEFAULT_TASK_STATUSES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

/// Moduły, które można ukryć w ustawieniach.
pub const MODULE_KEYS: &[&str] = &["task", "note", "plan", "part", "log", "spec", "expense", "storage", "canvas", "file"];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VaultSettings {
    /// Kod waluty, np. `PLN`, `EUR`.
    pub currency: String,
    /// Regiony zakładane w nowym projekcie (tytuły).
    pub new_project_regions: Vec<String>,
    /// Ukryte moduły (klucze z [`MODULE_KEYS`]).
    pub hidden_modules: Vec<String>,
    /// Kategorie regionów: własne i zmienione wbudowane.
    pub region_categories: Vec<RegionCategory>,
    /// Kolumny zadań w kolejności tablicy (wbudowane, jeśli vault nie ma własnych).
    pub task_statuses: Vec<TaskStatus>,
}

/// Zmiana ustawień: pola `None` zostają bez zmian.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SettingsPatch {
    pub currency: Option<String>,
    pub new_project_regions: Option<Vec<String>>,
    pub hidden_modules: Option<Vec<String>>,
    /// Dodaje kategorię albo zmienia tę o takim samym `id`. Pozostałe
    /// zostają, więc zmiana z innego urządzenia nie przepadnie.
    pub save_region_category: Option<RegionCategory>,
    /// Usuwa kategorię o tym `id` (wbudowana wraca do domyślnej listy).
    pub remove_region_category: Option<String>,
    /// Nowa lista kolumn zadań, w kolejności tablicy. Kolumna bez `key`
    /// jest nowa: klucz powstaje z nazwy.
    pub task_statuses: Option<Vec<TaskStatus>>,
    /// Przenosi zadania z usuniętych kolumn: stary klucz → nowy klucz.
    #[serde(default)]
    pub move_tasks: BTreeMap<String, String>,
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
            region_categories: c.region_categories.clone(),
            task_statuses: self.task_statuses(),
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
            config.new_project_regions = clean_regions(regions)?;
        }
        if let Some(new) = patch.save_region_category {
            save_category(&mut config.region_categories, new)?;
        }
        if let Some(id) = patch.remove_region_category {
            config.region_categories.retain(|c| c.id != id);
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
        if let Some(list) = patch.task_statuses {
            let list = clean_task_statuses(list)?;
            config.task_statuses = if list == default_task_statuses() { Vec::new() } else { list };
        }
        let keys: Vec<String> = match &config.task_statuses {
            l if l.is_empty() => default_task_statuses(),
            l => l.clone(),
        }
        .into_iter()
        .map(|s| s.key)
        .collect();
        for (from, to) in &patch.move_tasks {
            if !keys.contains(to) || keys.contains(from) {
                return Err(Error::InvalidInput(format!("nie można przenieść zadań z „{from}” do „{to}”")));
            }
        }
        self.save_config(config)?;
        for (from, to) in &patch.move_tasks {
            self.move_tasks(from, to)?;
        }
        Ok(self.settings())
    }

    /// Zmienia status wszystkich zadań z `from` na `to`. Zwraca ich liczbę.
    /// Zadanie, które w międzyczasie zmieniono gdzie indziej, zostaje.
    fn move_tasks(&self, from: &str, to: &str) -> Result<usize> {
        let mut moved = 0;
        for obj in self.scan()?.objects {
            if obj.meta.object_type != ObjectType::Task || obj.meta.status.as_deref() != Some(from) {
                continue;
            }
            let patch = ObjectPatch {
                status: Some(to.into()),
                base: Some(ObjectBase {
                    id: Some(obj.meta.id.clone()),
                    status: Some(from.into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            match self.update_object(&obj.path.to_string_lossy().replace('\\', "/"), patch) {
                Ok(_) => moved += 1,
                Err(Error::Conflict(_)) => {}
                Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(moved)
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
        Ok(write_atomic(&path, AGENTS_MD.as_bytes())?)
    }

    /// Czy `AGENTS.md` w vaulcie jest taki sam jak instrukcja z aplikacji.
    pub fn agents_md_current(&self) -> bool {
        fs::read_to_string(self.root().join("AGENTS.md"))
            .map(|s| s == AGENTS_MD)
            .unwrap_or(false)
    }
}

/// Nazwy regionów bez pustych i powtórzonych.
fn clean_regions(regions: Vec<String>) -> Result<Vec<String>> {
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
    Ok(clean)
}

fn save_category(list: &mut Vec<RegionCategory>, new: RegionCategory) -> Result<()> {
    let name = new.name.trim().to_string();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(Error::InvalidInput("nazwa kategorii: od 1 do 60 znaków".into()));
    }
    if new.id.trim().is_empty() {
        return Err(Error::InvalidInput("kategoria nie ma identyfikatora".into()));
    }
    if list.iter().any(|c| c.id != new.id && c.name.to_lowercase() == name.to_lowercase()) {
        return Err(Error::InvalidInput(format!("kategoria „{name}” już istnieje")));
    }
    let regions = clean_regions(new.regions)?;
    if let Some(old) = list.iter_mut().find(|c| c.id == new.id) {
        old.name = name;
        old.regions = regions;
    } else if list.len() >= 40 {
        return Err(Error::InvalidInput("za dużo kategorii (maks. 40)".into()));
    } else {
        list.push(RegionCategory { name, regions, ..new });
    }
    Ok(())
}

/// Nazwa kolumny; przy wbudowanej bez własnej nazwy jej nazwa domyślna.
fn shown_name(s: &TaskStatus) -> &str {
    match DEFAULT_TASK_STATUSES.iter().find(|(key, ..)| *key == s.key) {
        Some((_, name, _)) if s.name.is_empty() => name,
        _ => &s.name,
    }
}

/// Sprawdza kolumny zadań i nadaje klucze nowym.
fn clean_task_statuses(list: Vec<TaskStatus>) -> Result<Vec<TaskStatus>> {
    if list.is_empty() {
        return Err(Error::InvalidInput("zostaw co najmniej jedną kolumnę zadań".into()));
    }
    if list.len() > 20 {
        return Err(Error::InvalidInput("za dużo kolumn zadań (maks. 20)".into()));
    }
    let builtin = default_task_statuses();
    let mut out: Vec<TaskStatus> = Vec::new();
    for mut s in list {
        s.name = s.name.trim().to_string();
        s.key = s.key.trim().to_string();
        if s.name.chars().count() > 60 || s.name.chars().any(char::is_control) {
            return Err(Error::InvalidInput("nazwa kolumny: do 60 znaków, jeden wiersz".into()));
        }
        if s.name.is_empty() && !builtin.iter().any(|b| b.key == s.key) {
            return Err(Error::InvalidInput("kolumna musi mieć nazwę".into()));
        }
        let name = shown_name(&s).to_lowercase();
        if out.iter().any(|o| shown_name(o).to_lowercase() == name) {
            return Err(Error::InvalidInput(format!("kolumna „{}” już istnieje", shown_name(&s))));
        }
        if s.key.is_empty() {
            let base = Some(slugify(&s.name)).filter(|k| !k.is_empty()).unwrap_or_else(|| "kolumna".into());
            let mut key = base.clone();
            let mut n = 2;
            while out.iter().any(|o| o.key == key) || builtin.iter().any(|b| b.key == key) {
                key = format!("{base}-{n}");
                n += 1;
            }
            s.key = key;
        } else if s.key.chars().count() > 60 || s.key.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(Error::InvalidInput(format!("niepoprawny klucz kolumny: {}", s.key)));
        } else if out.iter().any(|o| o.key == s.key) {
            return Err(Error::InvalidInput(format!("kolumna {} występuje dwa razy", s.key)));
        }
        out.push(s);
    }
    Ok(out)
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
                ..Default::default()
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

    fn category(id: &str, name: &str, regions: &[&str]) -> SettingsPatch {
        SettingsPatch {
            save_region_category: Some(RegionCategory {
                id: id.into(),
                name: name.into(),
                regions: regions.iter().map(|r| r.to_string()).collect(),
                extra: toml::Table::new(),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn region_categories_are_saved_one_by_one() {
        let (dir, mut vault) = temp_vault("cat");
        let cfg = dir.join(".titanium/vault.toml");
        assert!(!fs::read_to_string(&cfg).unwrap().contains("region_categories"));
        let mut other = Vault::open(&dir).unwrap();

        vault.update_settings(category("a", " Łodzie ", &["Kadłub", " ", "kadłub", "Żagle"])).unwrap();
        // Drugie urządzenie nie zna jeszcze kategorii „a”, a i tak jej nie gubi.
        other.update_settings(category("b", "Ogród", &[])).unwrap();
        let s = vault.update_settings(SettingsPatch { currency: Some("EUR".into()), ..Default::default() }).unwrap();
        assert_eq!(s.region_categories.len(), 2);
        assert_eq!(s.region_categories[0].name, "Łodzie");
        assert_eq!(s.region_categories[0].regions, ["Kadłub", "Żagle"]);
        assert_eq!(s.new_project_regions.len(), 8);

        // Pola kategorii z nowszej wersji zostają po zmianie i po ponownym otwarciu.
        let src = fs::read_to_string(&cfg).unwrap().replace("id = \"a\"", "id = \"a\"\ncolor = \"red\"");
        fs::write(&cfg, src + "\n").unwrap();
        vault.update_settings(category("a", "Jachty", &["Maszt"])).unwrap();
        let reopened = Vault::open(&dir).unwrap().settings().region_categories;
        assert_eq!((reopened[0].name.as_str(), reopened[0].regions.len()), ("Jachty", 1));
        assert_eq!(reopened[0].extra["color"].as_str(), Some("red"));

        for bad in [category("c", "JACHTY", &[]), category("c", " ", &[]), category(" ", "X", &[])] {
            assert!(vault.update_settings(bad).is_err());
        }
        let s = vault
            .update_settings(SettingsPatch { remove_region_category: Some("a".into()), ..Default::default() })
            .unwrap();
        assert_eq!(s.region_categories.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["b"]);
        let _ = fs::remove_dir_all(dir);
    }

    fn column(key: &str, name: &str, done: bool) -> TaskStatus {
        TaskStatus { key: key.into(), name: name.into(), done, extra: toml::Table::new() }
    }

    fn columns(list: Vec<TaskStatus>) -> SettingsPatch {
        SettingsPatch { task_statuses: Some(list), ..Default::default() }
    }

    #[test]
    fn task_columns_default_add_rename_and_remove() {
        let (dir, mut vault) = temp_vault("cols");
        let cfg = dir.join(".titanium/vault.toml");
        let keys = |v: &Vault| v.task_statuses().into_iter().map(|s| s.key).collect::<Vec<_>>();
        assert_eq!(keys(&vault), ["do-zrobienia", "w-trakcie", "wstrzymane", "zrobione"]);
        assert!(vault.is_done_status(Some("zrobione")));
        assert!(!vault.is_done_status(Some("w-trakcie")) && !vault.is_done_status(None));

        // Nowa kolumna dostaje klucz z nazwy; kolejność i flagi są zapisane.
        let mut list = default_task_statuses();
        list.insert(1, column("", " Anulowane ", true));
        list.insert(2, column("", "Zrobione", false));
        assert!(vault.update_settings(columns(list.clone())).is_err(), "nazwa się powtarza");
        list.remove(2);
        let s = vault.update_settings(columns(list)).unwrap();
        assert_eq!(s.task_statuses[1], column("anulowane", "Anulowane", true));
        assert!(vault.is_done_status(Some("anulowane")));
        assert_eq!(vault.first_task_status(), "do-zrobienia");
        assert!(fs::read_to_string(&cfg).unwrap().contains("anulowane"));

        // Zmiana nazwy nie zmienia klucza.
        let mut list = vault.task_statuses();
        list[1].name = "Porzucone".into();
        vault.update_settings(columns(list)).unwrap();
        let reopened = Vault::open(&dir).unwrap();
        assert_eq!(reopened.task_statuses()[1], column("anulowane", "Porzucone", true));

        // Usunięcie kolumny przenosi jej zadania tam, gdzie wskaże użytkownik.
        let task = vault.create_object("e36", "silnik", ObjectType::Task, "Turbo", Some("anulowane".into()));
        let task = task.unwrap();
        let other = vault.create_object("e36", "silnik", ObjectType::Task, "Hamulce", Some("w-trakcie".into())).unwrap();
        let mut list = vault.task_statuses();
        list.remove(1);
        let bad = SettingsPatch { move_tasks: [("anulowane".into(), "nie-ma".into())].into(), ..columns(list.clone()) };
        assert!(vault.update_settings(bad).is_err());
        let patch = SettingsPatch { move_tasks: [("anulowane".into(), "zrobione".into())].into(), ..columns(list) };
        let s = vault.update_settings(patch).unwrap();
        assert_eq!(s.task_statuses.len(), 4);
        let rel = |o: &crate::Object| o.path.to_string_lossy().replace('\\', "/");
        assert_eq!(vault.read_object(&rel(&task)).unwrap().meta.status.as_deref(), Some("zrobione"));
        assert_eq!(vault.read_object(&rel(&other)).unwrap().meta.status.as_deref(), Some("w-trakcie"));
        // Lista znów równa wbudowanej nie zostaje w pliku.
        assert!(!fs::read_to_string(&cfg).unwrap().contains("task_statuses"));

        assert!(vault.update_settings(columns(vec![])).is_err());
        assert!(vault.update_settings(columns(vec![column("", " ", false)])).is_err());
        assert!(vault.update_settings(columns(vec![column("a", "A", false), column("a", "B", false)])).is_err());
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
