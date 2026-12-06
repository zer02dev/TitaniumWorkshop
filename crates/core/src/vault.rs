//! Vault: folder z danymi użytkownika.
//!
//! ```text
//! <vault>/
//! ├── .titanium/vault.toml
//! ├── AGENTS.md
//! ├── inbox/
//! └── projects/<projekt>/
//!     ├── project.md
//!     ├── assumptions/
//!     └── regions/<region>/
//!         ├── region.md
//!         └── assumptions/ plans/ tasks/ notes/ parts/ ...
//! ```
//!
//! Pliki są źródłem prawdy. Indeks (SQLite) będzie trzymany poza vaultem.

use crate::error::{Error, Result};
use crate::files::file_region;
use crate::frontmatter;
use crate::fsutil::write_atomic;
use crate::model::{new_id, Object, ObjectRef, ObjectType};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

pub const DEFAULT_REGIONS: &[&str] = &[
    "silnik",
    "naped",
    "zawieszenie",
    "hamulce",
    "elektryka",
    "nadwozie",
    "wnetrze",
    "ogolne",
];

const SCHEMA_VERSION: u32 = 1;

/// Instrukcja dla AI zapisywana w każdym nowym vaulcie (ta sama co w przykładowym).
pub const AGENTS_MD: &str = include_str!("../../../examples/vault/AGENTS.md");

/// Regiony zakładane w nowym projekcie, dopóki użytkownik nie zmieni ich w ustawieniach.
pub const NEW_PROJECT_REGIONS: &[&str] = &[
    "Silnik",
    "Napęd",
    "Zawieszenie",
    "Hamulce",
    "Elektryka",
    "Nadwozie",
    "Wnętrze",
    "Ogólne",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VaultConfig {
    pub id: String,
    pub schema: u32,
    /// Kolejność regionów (slugi) na liście.
    #[serde(default = "default_regions")]
    pub default_regions: Vec<String>,
    /// Kod waluty kwot w vaulcie.
    #[serde(default = "default_currency")]
    pub currency: String,
    /// Regiony zakładane w nowym projekcie (tytuły).
    #[serde(default = "default_new_project_regions")]
    pub new_project_regions: Vec<String>,
    /// Moduły ukryte w aplikacji.
    #[serde(default)]
    pub hidden_modules: Vec<String>,
    /// Kategorie regionów: własne i zmienione wbudowane. Lista motoryzacyjna
    /// jest w `new_project_regions`, więc znają ją też starsze wersje aplikacji.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub region_categories: Vec<RegionCategory>,
    /// Kolumny zadań (statusy) w kolejności tablicy. Pusta lista = wbudowane
    /// [`DEFAULT_TASK_STATUSES`], więc stare vaulty działają bez zmian.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub task_statuses: Vec<TaskStatus>,
    /// Pola, których ta wersja aplikacji nie zna: zostają przy zapisie.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// Nazwana lista regionów do wyboru w nowym projekcie.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegionCategory {
    /// Stały identyfikator (klucz wbudowanej kategorii albo losowy).
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub regions: Vec<String>,
    /// Pola z nowszej wersji aplikacji: zostają przy zapisie.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// Kolumna tablicy zadań. W pliku zadania zapisujemy `status: <key>`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskStatus {
    /// Stały klucz w polu `status`. Zmiana nazwy kolumny go nie zmienia.
    pub key: String,
    /// Nazwa kolumny. Pusta przy wbudowanej, której nazwy nie zmieniono:
    /// aplikacja pokazuje wtedy nazwę w bieżącym języku.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Zadania w tej kolumnie są ukończone.
    #[serde(default)]
    pub done: bool,
    /// Pola z nowszej wersji aplikacji: zostają przy zapisie.
    #[serde(flatten)]
    pub extra: toml::Table,
}

/// Wbudowane kolumny zadań: klucz, nazwa, czy ukończone.
pub const DEFAULT_TASK_STATUSES: &[(&str, &str, bool)] = &[
    ("do-zrobienia", "Do zrobienia", false),
    ("w-trakcie", "W trakcie", false),
    ("wstrzymane", "Wstrzymane", false),
    ("zrobione", "Zrobione", true),
];

pub fn default_task_statuses() -> Vec<TaskStatus> {
    DEFAULT_TASK_STATUSES
        .iter()
        .map(|(key, _, done)| TaskStatus { key: key.to_string(), name: String::new(), done: *done, extra: toml::Table::new() })
        .collect()
}

fn default_regions() -> Vec<String> {
    DEFAULT_REGIONS.iter().map(|s| s.to_string()).collect()
}

fn default_currency() -> String {
    "PLN".into()
}

fn default_new_project_regions() -> Vec<String> {
    NEW_PROJECT_REGIONS.iter().map(|s| s.to_string()).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScanError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Default)]
pub struct ScanReport {
    pub objects: Vec<Object>,
    pub errors: Vec<ScanError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VaultSummary {
    pub id: String,
    pub root: String,
    pub projects: Vec<ProjectSummary>,
    pub errors: Vec<ScanError>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummary {
    pub slug: String,
    pub title: String,
    /// Nazwa ikony (pole `icon` w project.md). Brak = ikona domyślna.
    pub icon: Option<String>,
    pub status: Option<String>,
    /// Projekt zarchiwizowany (pole `archived` w project.md).
    pub archived: bool,
    pub assumptions: Vec<ObjectRef>,
    pub regions: Vec<RegionSummary>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RegionSummary {
    pub slug: String,
    pub title: String,
    /// Region zarchiwizowany (pole `archived` w region.md).
    pub archived: bool,
    pub assumptions: Vec<ObjectRef>,
    /// Liczba obiektów każdego typu w regionie (bez założeń).
    pub counts: BTreeMap<ObjectType, usize>,
}

pub struct Vault {
    root: PathBuf,
    config: VaultConfig,
}

impl Vault {
    fn config_path(root: &Path) -> PathBuf {
        root.join(".titanium").join("vault.toml")
    }

    /// Otwiera istniejący vault.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let cfg_path = Self::config_path(&root);
        if !cfg_path.is_file() {
            return Err(Error::NotAVault(root));
        }
        let config: VaultConfig = toml::from_str(&fs::read_to_string(cfg_path)?)?;
        Ok(Self { root, config })
    }

    /// Tworzy nowy, pusty vault.
    pub fn init(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let cfg_path = Self::config_path(&root);
        if cfg_path.exists() {
            return Err(Error::VaultExists(root));
        }
        fs::create_dir_all(root.join(".titanium"))?;
        fs::create_dir_all(root.join("projects"))?;
        fs::create_dir_all(root.join("inbox"))?;
        let config = VaultConfig {
            id: new_id(),
            schema: SCHEMA_VERSION,
            default_regions: default_regions(),
            currency: default_currency(),
            new_project_regions: default_new_project_regions(),
            hidden_modules: Vec::new(),
            region_categories: Vec::new(),
            task_statuses: Vec::new(),
            extra: toml::Table::new(),
        };
        write_atomic(&cfg_path, toml::to_string(&config)?.as_bytes())?;
        let agents = root.join("AGENTS.md");
        if !agents.exists() {
            write_atomic(&agents, AGENTS_MD.as_bytes())?;
        }
        Ok(Self { root, config })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> &VaultConfig {
        &self.config
    }

    /// Kolumny zadań w kolejności tablicy (wbudowane, jeśli vault nie ma własnych).
    pub fn task_statuses(&self) -> Vec<TaskStatus> {
        if self.config.task_statuses.is_empty() {
            default_task_statuses()
        } else {
            self.config.task_statuses.clone()
        }
    }

    /// Status nowego zadania: pierwsza kolumna.
    pub fn first_task_status(&self) -> String {
        self.task_statuses().first().map(|s| s.key.clone()).unwrap_or_else(|| "do-zrobienia".into())
    }

    /// Czy zadanie z tym statusem jest ukończone (status w kolumnie „ukończone”).
    pub fn is_done_status(&self, status: Option<&str>) -> bool {
        status.is_some_and(|s| self.task_statuses().iter().any(|c| c.done && c.key == s))
    }

    /// Wczytuje konfigurację ponownie z dysku (np. po zmianie na innym urządzeniu).
    pub fn reload_config(&mut self) -> Result<()> {
        let src = fs::read_to_string(Self::config_path(&self.root))?;
        self.config = toml::from_str(&src)?;
        Ok(())
    }

    /// Zapisuje konfigurację (atomowo) i podmienia ją w pamięci.
    pub(crate) fn save_config(&mut self, config: VaultConfig) -> Result<()> {
        let path = Self::config_path(&self.root);
        write_atomic(&path, toml::to_string(&config)?.as_bytes())?;
        self.config = config;
        Ok(())
    }

    /// Wczytuje wszystkie obiekty z `projects/`. Błędne pliki nie przerywają
    /// skanowania: trafiają do `errors`.
    pub fn scan(&self) -> Result<ScanReport> {
        let mut report = ScanReport::default();
        let projects_dir = self.root.join("projects");
        if !projects_dir.is_dir() {
            return Ok(report);
        }

        for entry in WalkDir::new(&projects_dir)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !is_hidden(e.file_name()))
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !entry.file_type().is_file() || path.extension().and_then(|e| e.to_str()) != Some("md")
            {
                continue;
            }
            let rel = path.strip_prefix(&self.root).unwrap_or(path).to_path_buf();
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            // Pliki .md w `documents/` i `files/` to zwykłe dokumenty, a nie obiekty.
            if file_region(&rel_str).is_some() {
                continue;
            }

            match fs::read_to_string(path)
                .map_err(Error::from)
                .and_then(|src| frontmatter::parse(&src))
            {
                Ok((meta, body)) => report.objects.push(Object { meta, body, path: rel }),
                Err(e) => report.errors.push(ScanError {
                    path: rel_str,
                    message: e.to_string(),
                }),
            }
        }
        Ok(report)
    }

    /// Podsumowanie vaulta dla UI: projekty, regiony, założenia, liczniki.
    pub fn summary(&self) -> Result<VaultSummary> {
        let report = self.scan()?;
        let mut projects: BTreeMap<String, ProjectAcc> = BTreeMap::new();

        for obj in &report.objects {
            let parts: Vec<String> = obj
                .path
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let p: Vec<&str> = parts.iter().map(String::as_str).collect();

            match p.as_slice() {
                ["projects", proj, "project.md"] => {
                    let acc = project_entry(&mut projects, proj);
                    acc.title = obj.meta.title.clone();
                    acc.icon = obj.meta.extra.get("icon").and_then(|v| v.as_str()).map(str::to_string);
                    acc.status = obj.meta.status.clone();
                    acc.archived = is_archived(obj);
                }
                ["projects", proj, "assumptions", _] => {
                    project_entry(&mut projects, proj)
                        .assumptions
                        .push(obj.to_ref());
                }
                ["projects", proj, "regions", reg, "region.md"] => {
                    let r = region_entry(project_entry(&mut projects, proj), reg);
                    r.title = obj.meta.title.clone();
                    r.archived = is_archived(obj);
                }
                ["projects", proj, "regions", reg, _folder, _file] => {
                    let r = region_entry(project_entry(&mut projects, proj), reg);
                    if obj.meta.object_type == ObjectType::Assumption {
                        r.assumptions.push(obj.to_ref());
                    } else {
                        *r.counts.entry(obj.meta.object_type).or_insert(0) += 1;
                    }
                }
                _ => {}
            }
        }

        let order = &self.config.default_regions;
        let projects = projects
            .into_iter()
            .map(|(slug, acc)| {
                let mut regions: Vec<RegionSummary> = acc.regions.into_values().collect();
                // Tablice i pliki z `documents/` nie są obiektami: liczymy je osobno.
                for r in &mut regions {
                    let n = self.count_canvases(&slug, &r.slug);
                    if n > 0 {
                        r.counts.insert(ObjectType::Canvas, n);
                    }
                    // Licznik opisów plików zastępujemy liczbą samych plików.
                    r.counts.remove(&ObjectType::File);
                    let n = self.count_files(&slug, &r.slug);
                    if n > 0 {
                        r.counts.insert(ObjectType::File, n);
                    }
                }
                regions.sort_by_key(|r| {
                    (
                        order.iter().position(|o| o == &r.slug).unwrap_or(usize::MAX),
                        r.slug.clone(),
                    )
                });
                ProjectSummary {
                    slug,
                    title: acc.title,
                    icon: acc.icon,
                    status: acc.status,
                    archived: acc.archived,
                    assumptions: acc.assumptions,
                    regions,
                }
            })
            .collect();

        Ok(VaultSummary {
            id: self.config.id.clone(),
            root: self.root.to_string_lossy().into_owned(),
            projects,
            errors: report.errors,
        })
    }
}

struct ProjectAcc {
    title: String,
    icon: Option<String>,
    status: Option<String>,
    archived: bool,
    assumptions: Vec<ObjectRef>,
    regions: BTreeMap<String, RegionSummary>,
}

fn project_entry<'a>(map: &'a mut BTreeMap<String, ProjectAcc>, slug: &str) -> &'a mut ProjectAcc {
    map.entry(slug.to_string()).or_insert_with(|| ProjectAcc {
        title: slug.to_string(),
        icon: None,
        status: None,
        archived: false,
        assumptions: Vec::new(),
        regions: BTreeMap::new(),
    })
}

fn region_entry<'a>(project: &'a mut ProjectAcc, slug: &str) -> &'a mut RegionSummary {
    project
        .regions
        .entry(slug.to_string())
        .or_insert_with(|| RegionSummary {
            slug: slug.to_string(),
            title: slug.to_string(),
            archived: false,
            assumptions: Vec::new(),
            counts: BTreeMap::new(),
        })
}

/// Pole `archived` ustawione (data albo `true`) = obiekt w archiwum.
pub(crate) fn is_archived(obj: &Object) -> bool {
    match obj.meta.extra.get("archived") {
        None | Some(serde_yaml::Value::Null) => false,
        Some(serde_yaml::Value::Bool(b)) => *b,
        Some(_) => true,
    }
}

fn is_hidden(name: &std::ffi::OsStr) -> bool {
    name.to_str().map(|s| s.starts_with('.')).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example_vault() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault")
    }

    #[test]
    fn init_creates_empty_vault_with_agents_md() {
        let dir = std::env::temp_dir().join(format!("tw-init-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let vault = Vault::init(&dir).unwrap();
        assert!(dir.join("AGENTS.md").is_file());
        assert!(vault.summary().unwrap().projects.is_empty());
        assert!(Vault::open(&dir).is_ok());
        assert!(Vault::init(&dir).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn opens_example_vault() {
        let vault = Vault::open(example_vault()).unwrap();
        assert_eq!(vault.config().schema, 1);
    }

    #[test]
    fn example_vault_has_no_errors() {
        let report = Vault::open(example_vault()).unwrap().scan().unwrap();
        assert!(report.errors.is_empty(), "błędy: {:?}", report.errors);
        assert!(!report.objects.is_empty());
    }

    #[test]
    fn summary_groups_by_project_and_region() {
        let summary = Vault::open(example_vault()).unwrap().summary().unwrap();
        let e36 = summary.projects.iter().find(|p| p.slug == "e36").unwrap();
        assert_eq!(e36.title, "BMW E36 328i Turbo");
        assert_eq!(e36.assumptions.len(), 2);

        // Kolejność regionów zgodna z vault.toml: silnik przed zawieszeniem.
        let slugs: Vec<&str> = e36.regions.iter().map(|r| r.slug.as_str()).collect();
        assert_eq!(slugs, ["silnik", "zawieszenie"]);

        let silnik = &e36.regions[0];
        assert_eq!(silnik.title, "Silnik");
        assert_eq!(silnik.assumptions.len(), 2);
        let kinds: Vec<_> = silnik.assumptions.iter().filter_map(|a| a.kind.as_deref()).collect();
        assert!(kinds.contains(&"decyzja") && kinds.contains(&"ograniczenie"), "{kinds:?}");
        assert_eq!(silnik.counts.get(&ObjectType::Task), Some(&3));
        assert_eq!(silnik.counts.get(&ObjectType::Region), None);

        // Serializacja do JSON (dla UI) działa.
        serde_json::to_string(&summary).unwrap();
    }

    #[test]
    fn init_creates_openable_vault() {
        let dir = std::env::temp_dir().join(format!("titanium-test-{}", new_id()));
        Vault::init(&dir).unwrap();
        assert!(matches!(Vault::init(&dir), Err(Error::VaultExists(_))));
        let vault = Vault::open(&dir).unwrap();
        assert_eq!(vault.config().default_regions.len(), DEFAULT_REGIONS.len());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_config_is_not_a_vault() {
        let dir = std::env::temp_dir();
        assert!(matches!(
            Vault::open(dir.join("na-pewno-nie-istnieje")),
            Err(Error::NotAVault(_))
        ));
    }
}
