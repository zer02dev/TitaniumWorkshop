//! Tablice (canvas) w otwartym formacie JSON Canvas (jsoncanvas.org),
//! tym samym, którego używa Obsidian: `regions/<r>/canvases/<Nazwa>.canvas`.
//!
//! Nazwa pliku jest tytułem (jak w Obsidianie), więc zostawiamy w niej
//! polskie litery i spacje; usuwamy tylko znaki niedozwolone w nazwach plików.
//! Zawartość zapisujemy taką, jaką przysłało UI (po sprawdzeniu, że to
//! poprawny JSON Canvas), więc pola, których apka nie zna, zostają.

use crate::error::{Error, Result};
use crate::fsutil::{replace_if_unchanged, write_atomic};
use crate::store::{check_segment, MAX_WRITE_ATTEMPTS};
use crate::vault::Vault;
use serde::Serialize;
use serde_json::Value;
use std::fs;
use std::path::Path;

const EXT: &str = "canvas";
const EMPTY: &str = "{\n\t\"nodes\": [],\n\t\"edges\": []\n}\n";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CanvasInfo {
    /// Tytuł = nazwa pliku bez rozszerzenia.
    pub title: String,
    /// Ścieżka względem vaulta.
    pub path: String,
    /// Liczba elementów na tablicy.
    pub nodes: usize,
}

impl Vault {
    pub fn list_canvases(&self, project: &str, region: &str) -> Result<Vec<CanvasInfo>> {
        let dir = canvas_dir(project, region)?;
        let Ok(entries) = fs::read_dir(self.root().join(&dir)) else {
            return Ok(Vec::new());
        };
        let mut out: Vec<CanvasInfo> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(&format!(".{EXT}")) && !n.starts_with('.'))
            .filter_map(|n| self.canvas_info(&format!("{dir}/{n}")).ok())
            .collect();
        out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
        Ok(out)
    }

    pub fn create_canvas(&self, project: &str, region: &str, title: &str) -> Result<CanvasInfo> {
        self.create_canvas_with(project, region, title, EMPTY)
    }

    /// Tworzy tablicę od razu z zawartością, jednym zapisem.
    pub fn create_canvas_with(&self, project: &str, region: &str, title: &str, content: &str) -> Result<CanvasInfo> {
        validate(content)?;
        let dir = canvas_dir(project, region)?;
        let full_dir = self.root().join(&dir);
        fs::create_dir_all(&full_dir)?;
        let name = unique_name(&full_dir, &clean_name(title)?);
        let rel = format!("{dir}/{name}.{EXT}");
        write_atomic(&self.root().join(&rel), content.as_bytes())?;
        self.canvas_info(&rel)
    }

    pub fn read_canvas(&self, rel: &str) -> Result<String> {
        let full = self.canvas_path(rel)?;
        Ok(fs::read_to_string(full)?)
    }

    /// Zapisuje zawartość tablicy, jeśli to poprawny JSON Canvas.
    /// `base` to treść, od której zaczęto edycję: gdy w pliku jest już inna,
    /// zwraca [`Error::Conflict`] i niczego nie zmienia.
    pub fn write_canvas(&self, rel: &str, content: &str, base: Option<&str>) -> Result<()> {
        let full = self.canvas_path(rel)?;
        validate(content)?;
        let text = if content.ends_with('\n') { content.to_string() } else { format!("{content}\n") };
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let current = fs::read(&full)?;
            if let Some(base) = base {
                if !same_canvas(&current, base) && !same_canvas(&current, content) {
                    return Err(Error::Conflict("tablicę zmieniono w innym miejscu".into()));
                }
            }
            if replace_if_unchanged(&full, &current, text.as_bytes())? {
                return Ok(());
            }
        }
        Err(Error::Conflict("plik ciągle zmienia się w innym programie".into()))
    }

    /// Zmiana nazwy (= tytułu) tablicy. Zwraca nowe informacje o pliku.
    pub fn rename_canvas(&self, rel: &str, title: &str) -> Result<CanvasInfo> {
        let full = self.canvas_path(rel)?;
        let dir_rel = Path::new(rel)
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let wanted = clean_name(title)?;
        let current = full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if wanted == current {
            return self.canvas_info(rel);
        }
        let name = unique_name(&self.root().join(&dir_rel), &wanted);
        let new_rel = format!("{dir_rel}/{name}.{EXT}");
        fs::rename(&full, self.root().join(&new_rel))?;
        self.canvas_info(&new_rel)
    }

    /// Przenosi tablicę do `.titanium/trash/`.
    pub fn delete_canvas(&self, rel: &str) -> Result<()> {
        let full = self.canvas_path(rel)?;
        self.move_to_trash(&full)
    }

    /// Liczba tablic w regionie (do liczników na panelach).
    pub(crate) fn count_canvases(&self, project: &str, region: &str) -> usize {
        self.list_canvases(project, region).map(|v| v.len()).unwrap_or(0)
    }

    fn canvas_info(&self, rel: &str) -> Result<CanvasInfo> {
        let full = self.canvas_path(rel)?;
        let nodes = fs::read_to_string(&full)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v.get("nodes").and_then(|n| n.as_array()).map(|a| a.len()))
            .unwrap_or(0);
        Ok(CanvasInfo {
            title: full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            path: rel.replace('\\', "/"),
            nodes,
        })
    }

    /// Ścieżka do istniejącego pliku `.canvas` wewnątrz vaulta.
    fn canvas_path(&self, rel: &str) -> Result<std::path::PathBuf> {
        let full = self.resolve(rel)?;
        if full.extension().and_then(|e| e.to_str()) != Some(EXT) || !full.is_file() {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        Ok(full)
    }
}

fn canvas_dir(project: &str, region: &str) -> Result<String> {
    check_segment(project)?;
    check_segment(region)?;
    Ok(format!("projects/{project}/regions/{region}/canvases"))
}

/// Nazwa pliku z tytułu: bez znaków niedozwolonych w nazwach plików.
fn clean_name(title: &str) -> Result<String> {
    let cleaned: String = title
        .chars()
        .map(|c| if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '#' | '^' | '[' | ']') || c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let cleaned = cleaned.trim_start_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return Err(Error::InvalidInput("nazwa tablicy nie może być pusta".into()));
    }
    Ok(cleaned.chars().take(80).collect())
}

fn unique_name(dir: &Path, base: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 { base.to_string() } else { format!("{base} {n}") };
        if !dir.join(format!("{name}.{EXT}")).exists() {
            return name;
        }
        n += 1;
    }
}

/// Minimalna kontrola formatu: obiekt JSON, `nodes` i `edges` (jeśli są) to tablice,
/// a każdy element ma `id` i (dla węzłów) `type`.
fn validate(content: &str) -> Result<()> {
    let v: Value = serde_json::from_str(content)
        .map_err(|e| Error::InvalidInput(format!("niepoprawny JSON tablicy: {e}")))?;
    let obj = v
        .as_object()
        .ok_or_else(|| Error::InvalidInput("tablica musi być obiektem JSON".into()))?;
    for key in ["nodes", "edges"] {
        if let Some(list) = obj.get(key) {
            let arr = list
                .as_array()
                .ok_or_else(|| Error::InvalidInput(format!("pole `{key}` musi być listą")))?;
            for item in arr {
                if item.get("id").and_then(|i| i.as_str()).is_none() {
                    return Err(Error::InvalidInput(format!("element w `{key}` nie ma `id`")));
                }
                if key == "nodes" && item.get("type").and_then(|t| t.as_str()).is_none() {
                    return Err(Error::InvalidInput("węzeł tablicy nie ma `type`".into()));
                }
            }
        }
    }
    Ok(())
}

/// Ta sama tablica: identyczny tekst albo ten sam JSON w innym formatowaniu.
fn same_canvas(current: &[u8], other: &str) -> bool {
    if current.trim_ascii() == other.as_bytes().trim_ascii() {
        return true;
    }
    match (serde_json::from_slice::<Value>(current), serde_json::from_str::<Value>(other)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::new_id;

    #[test]
    fn clean_names_keep_polish_letters() {
        assert_eq!(clean_name("  Schemat elektryki: wiązka/ECU ").unwrap(), "Schemat elektryki wiązka ECU");
        assert!(clean_name(" .. / ").is_err());
    }

    #[test]
    fn canvas_lifecycle() {
        let dir = std::env::temp_dir().join(format!("titanium-canvas-{}", new_id()));
        let v = Vault::init(&dir).unwrap();

        let a = v.create_canvas("e36", "silnik", "Moodboard").unwrap();
        let b = v.create_canvas("e36", "silnik", "Moodboard").unwrap();
        assert_eq!(a.path, "projects/e36/regions/silnik/canvases/Moodboard.canvas");
        assert_eq!(b.title, "Moodboard 2");
        assert_eq!(v.list_canvases("e36", "silnik").unwrap().len(), 2);

        let doc = r#"{"nodes":[{"id":"n1","type":"text","text":"Turbo","x":0,"y":0,"width":200,"height":80,"custom":1}],"edges":[]}"#;
        v.write_canvas(&a.path, doc, None).unwrap();
        assert!(v.read_canvas(&a.path).unwrap().contains("\"custom\":1"));
        assert_eq!(v.list_canvases("e36", "silnik").unwrap()[0].nodes, 1);

        // Zły JSON i węzły bez id/type są odrzucane, plik zostaje nietknięty.
        assert!(v.write_canvas(&a.path, "{nie json", None).is_err());
        assert!(v.write_canvas(&a.path, r#"{"nodes":[{"type":"text"}]}"#, None).is_err());
        assert!(v.write_canvas(&a.path, r#"{"nodes":[{"id":"x"}]}"#, None).is_err());
        assert!(v.read_canvas(&a.path).unwrap().contains("Turbo"));

        // Nieaktualny punkt wyjścia nie nadpisuje pliku.
        let mine = r#"{"nodes":[],"edges":[]}"#;
        assert!(matches!(v.write_canvas(&a.path, mine, Some(EMPTY)), Err(Error::Conflict(_))));
        assert!(v.read_canvas(&a.path).unwrap().contains("Turbo"));
        // Inne formatowanie tego samego JSON-a to nie konflikt.
        let pretty = serde_json::to_string_pretty(&serde_json::from_str::<Value>(doc).unwrap()).unwrap();
        v.write_canvas(&a.path, doc, Some(&pretty)).unwrap();

        // Tylko pliki .canvas wewnątrz vaulta.
        assert!(v.read_canvas("../x.canvas").is_err());
        assert!(v.write_canvas("projects/e36/project.md", "{}", None).is_err());

        let renamed = v.rename_canvas(&a.path, "Plan doładowania").unwrap();
        assert_eq!(renamed.title, "Plan doładowania");
        assert!(v.read_canvas(&renamed.path).unwrap().contains("Turbo"));

        v.delete_canvas(&renamed.path).unwrap();
        assert_eq!(v.list_canvases("e36", "silnik").unwrap().len(), 1);
        fs::remove_dir_all(dir).unwrap();
    }
}
