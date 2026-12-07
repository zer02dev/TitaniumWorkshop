use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Typ obiektu, zapisywany w polu `type` frontmattera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObjectType {
    Project,
    Region,
    Assumption,
    Plan,
    Task,
    Note,
    Part,
    Spec,
    Log,
    Expense,
    Contact,
    /// Miejsce w magazynie (regał, półka, pudło) z kodem pisanym na pudełku.
    Storage,
    /// Tablica JSON Canvas (`.canvas`, format Obsidiana), nie plik Markdown.
    Canvas,
    /// Opis pliku z modułu Pliki: tytuł, znaczniki i zakładki.
    File,
}

impl ObjectType {
    /// Nazwa podfolderu, w którym trzymamy obiekty tego typu.
    /// Projekt i region to pliki `project.md` / `region.md`, nie mają folderu.
    pub fn folder(self) -> Option<&'static str> {
        use ObjectType::*;
        match self {
            Project | Region => None,
            Assumption => Some("assumptions"),
            Plan => Some("plans"),
            Task => Some("tasks"),
            Note => Some("notes"),
            Part => Some("parts"),
            Spec => Some("specs"),
            Log => Some("log"),
            Expense => Some("expenses"),
            Contact => Some("contacts"),
            Storage => Some("storage"),
            Canvas => Some("canvases"),
            File => Some("file-notes"),
        }
    }
}

/// Frontmatter obiektu.
///
/// Znane pola są typowane; wszystkie pozostałe trafiają do `extra`
/// i są zachowywane przy zapisie (nie kasujemy tego, co dopisał
/// człowiek albo AI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    #[serde(rename = "type")]
    pub object_type: ObjectType,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// Dodatkowe regiony (region główny wynika z folderu / pola `region`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub regions: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_yaml::Value>,
}

/// Obiekt wczytany z pliku.
#[derive(Debug, Clone, PartialEq)]
pub struct Object {
    pub meta: Meta,
    /// Treść Markdown pod frontmatterem.
    pub body: String,
    /// Ścieżka względna wobec katalogu głównego vaulta.
    pub path: PathBuf,
}

/// Lekka referencja do obiektu, wysyłana do UI.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ObjectRef {
    pub id: String,
    pub object_type: ObjectType,
    pub title: String,
    pub status: Option<String>,
    /// Podtyp z pola `kind` (np. rodzaj założenia: cel, decyzja…).
    pub kind: Option<String>,
    /// Region wynikający z położenia pliku (None dla rzeczy projektu).
    pub region: Option<String>,
    /// Nazwa pliku bez `.md`: to na nią wskazują linki `[[...]]`.
    pub slug: String,
    pub path: String,
}

/// Pełny obiekt wysyłany do UI (pola + treść).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ObjectData {
    pub id: String,
    pub object_type: ObjectType,
    pub title: String,
    pub status: Option<String>,
    pub project: Option<String>,
    pub region: Option<String>,
    pub slug: String,
    pub path: String,
    /// Pozostałe pola frontmattera (np. `due`, `kind`, `price`).
    pub fields: BTreeMap<String, serde_yaml::Value>,
    pub body: String,
}

/// Zmiany w obiekcie. Brak pola = bez zmian.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ObjectPatch {
    #[serde(default)]
    pub title: Option<String>,
    /// Pusty tekst usuwa status.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    /// Dodatkowe pola do ustawienia; `null` usuwa pole.
    #[serde(default)]
    pub fields: BTreeMap<String, serde_yaml::Value>,
    /// Wartości, od których zaczęto edycję. Gdy na dysku jest już coś innego,
    /// zapis kończy się konfliktem. Brak = zapis bez sprawdzania.
    #[serde(default)]
    pub base: Option<ObjectBase>,
}

/// Punkt wyjścia edycji. Sprawdzamy tylko wartości, które zmienia `ObjectPatch`,
/// więc zmiana statusu nie koliduje z treścią zmienioną w innym programie.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ObjectBase {
    /// Edytowany obiekt. Pod tą samą ścieżką może już być inny.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    /// Pusty tekst = brak statusu.
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub body: Option<String>,
    /// `null` = pola nie było.
    #[serde(default)]
    pub fields: BTreeMap<String, serde_yaml::Value>,
}

impl Object {
    /// Nazwa pliku bez rozszerzenia.
    pub fn slug(&self) -> String {
        self.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Region z położenia pliku: `projects/<p>/regions/<region>/...`.
    pub fn region_from_path(&self) -> Option<String> {
        let parts: Vec<String> = self
            .path
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        match parts.as_slice() {
            [first, _, third, region, ..] if first == "projects" && third == "regions" => {
                Some(region.clone())
            }
            _ => None,
        }
    }

    pub fn to_data(&self) -> ObjectData {
        ObjectData {
            id: self.meta.id.clone(),
            object_type: self.meta.object_type,
            title: self.meta.title.clone(),
            status: self.meta.status.clone(),
            project: self.meta.project.clone(),
            region: self.meta.region.clone(),
            slug: self.slug(),
            path: self.path.to_string_lossy().replace('\\', "/"),
            fields: self.meta.extra.clone(),
            body: self.body.clone(),
        }
    }

    pub fn to_ref(&self) -> ObjectRef {
        ObjectRef {
            id: self.meta.id.clone(),
            object_type: self.meta.object_type,
            title: self.meta.title.clone(),
            status: self.meta.status.clone(),
            kind: self
                .meta
                .extra
                .get("kind")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            region: self.region_from_path(),
            slug: self.slug(),
            path: self.path.to_string_lossy().replace('\\', "/"),
        }
    }
}

/// Nowy, stały identyfikator obiektu (ULID).
pub fn new_id() -> String {
    ulid::Ulid::new().to_string()
}
