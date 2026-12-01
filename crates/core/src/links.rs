//! Linki między obiektami: `[[cel]]` albo `[[cel|Etykieta]]`, jak w Obsidianie.
//! Cel to nazwa pliku bez `.md` (slug).

use crate::error::Result;
use crate::files::file_region;
use crate::model::{Object, ObjectRef};
use crate::vault::Vault;
use serde_yaml::Value;
use walkdir::WalkDir;

/// Wszystkie cele linków w tekście (bez etykiet i kotwic `#`), małymi literami.
pub fn extract_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("[[") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("]]") else { break };
        let inner = &after[..end];
        if !inner.contains('\n') {
            let target = inner
                .split('|')
                .next()
                .unwrap_or("")
                .split('#')
                .next()
                .unwrap_or("")
                .trim();
            if !target.is_empty() {
                out.push(target.to_lowercase());
            }
        }
        rest = &after[end + 2..];
    }
    out
}

/// Linki z treści i z pól frontmattera (np. `parts: ["[[turbo]]"]`).
pub fn object_links(obj: &Object) -> Vec<String> {
    let mut links = extract_links(&obj.body);
    for value in obj.meta.extra.values() {
        collect_from_value(value, &mut links);
    }
    links
}

fn collect_from_value(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::String(s) => out.extend(extract_links(s)),
        Value::Sequence(items) => items.iter().for_each(|v| collect_from_value(v, out)),
        Value::Mapping(map) => map.values().for_each(|v| collect_from_value(v, out)),
        _ => {}
    }
}

impl Vault {
    /// Wszystkie obiekty projektu (projekt, założenia, regiony i ich zawartość).
    /// Pliki z błędami są pomijane.
    pub fn project_objects(&self, project: &str) -> Result<Vec<Object>> {
        let rel_root = format!("projects/{project}");
        let dir = self.resolve(&rel_root)?;
        if !dir.is_dir() {
            return Ok(Vec::new());
        }
        let mut objects = Vec::new();
        for entry in WalkDir::new(&dir)
            .into_iter()
            .filter_entry(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|e| e.ok())
        {
            let path = entry.path();
            if !entry.file_type().is_file() || path.extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            let Ok(rel) = path.strip_prefix(self.root()) else { continue };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if file_region(&rel).is_some() {
                continue;
            }
            if let Ok(obj) = self.read_object(&rel) {
                objects.push(obj);
            }
        }
        objects.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(objects)
    }

    /// Obiekty projektu, które linkują do `slug` ("wspomniane w").
    pub fn backlinks(&self, project: &str, slug: &str) -> Result<Vec<ObjectRef>> {
        let target = slug.to_lowercase();
        Ok(self
            .project_objects(project)?
            .iter()
            .filter(|o| o.slug().to_lowercase() != target)
            .filter(|o| object_links(o).iter().any(|l| *l == target))
            .map(|o| o.to_ref())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn extracts_targets_labels_and_anchors() {
        let text = "Patrz [[Montaz-Turbo]], [[olej|Olej silnikowy]] i [[notatka#sekcja]].\n[[niezamkniety\n]] [[]]";
        assert_eq!(extract_links(text), ["montaz-turbo", "olej", "notatka"]);
        assert!(extract_links("bez linków").is_empty());
    }

    #[test]
    fn backlinks_in_example_vault() {
        let vault = Vault::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault")).unwrap();

        // Zadanie "montaz-turbo" ma w polu `parts` link do turbo.
        let refs = vault.backlinks("e36", "turbo-gt2860").unwrap();
        assert!(refs.iter().any(|r| r.slug == "montaz-turbo"), "{refs:?}");
        assert_eq!(refs[0].region.as_deref(), Some("silnik"));

        assert!(vault.backlinks("e36", "nie-istnieje").unwrap().is_empty());

        // Linki zagnieżdżone w polach planu (steps: [{ task: "[[...]]" }]).
        let refs = vault.backlinks("e36", "montaz-turbo").unwrap();
        assert!(refs.iter().any(|r| r.slug == "turbo-vs-kompresor"), "{refs:?}");

        let all = vault.project_objects("e36").unwrap();
        assert!(all.iter().any(|o| o.slug() == "project"));
        assert!(vault.project_objects("..").is_err());
    }
}
