//! Tworzenie, odczyt, edycja i usuwanie obiektów w vaulcie.
//!
//! Zapis jest atomowy (plik tymczasowy + rename), żeby iCloud czy edytor
//! nigdy nie zobaczyły połowy pliku. Usunięte obiekty trafiają do
//! `.titanium/trash/`, a nie znikają bezpowrotnie.

use crate::error::{Error, Result};
use crate::frontmatter;
use crate::model::{new_id, Meta, Object, ObjectPatch, ObjectType};
use crate::vault::Vault;
use serde_yaml::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Pola zarządzane przez typowane pola `Meta`; nie wolno ich ustawiać przez `fields`.
const RESERVED_FIELDS: &[&str] = &["id", "type", "title", "status", "project", "region", "regions"];

impl Vault {
    /// Zamienia ścieżkę względną z UI na bezpieczną ścieżkę wewnątrz vaulta.
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let rel_path = Path::new(rel);
        let ok = !rel.is_empty()
            && rel_path
                .components()
                .all(|c| matches!(c, Component::Normal(_)));
        if !ok {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        Ok(self.root().join(rel_path))
    }

    pub fn read_object(&self, rel: &str) -> Result<Object> {
        let full = self.resolve(rel)?;
        let (meta, body) = frontmatter::parse(&fs::read_to_string(&full)?)?;
        Ok(Object {
            meta,
            body,
            path: PathBuf::from(rel),
        })
    }

    /// Obiekty danego typu w regionie, posortowane po ścieżce.
    /// Pliki z błędami są pomijane (widać je w podsumowaniu vaulta).
    pub fn list_objects(
        &self,
        project: &str,
        region: &str,
        object_type: ObjectType,
    ) -> Result<Vec<Object>> {
        let dir = self.type_dir(project, Some(region), object_type)?;
        Ok(self.list_in(&dir))
    }

    /// Obiekty danego typu na poziomie całego projektu (np. `projects/e36/assumptions/`).
    pub fn list_project_objects(&self, project: &str, object_type: ObjectType) -> Result<Vec<Object>> {
        let dir = self.type_dir(project, None, object_type)?;
        Ok(self.list_in(&dir))
    }

    fn list_in(&self, dir: &str) -> Vec<Object> {
        let Ok(entries) = fs::read_dir(self.root().join(dir)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n.ends_with(".md") && !n.starts_with('.'))
            .collect();
        names.sort();
        names
            .iter()
            .filter_map(|n| self.read_object(&format!("{dir}/{n}")).ok())
            .collect()
    }

    /// Tworzy nowy obiekt w regionie i zapisuje go na dysk.
    pub fn create_object(
        &self,
        project: &str,
        region: &str,
        object_type: ObjectType,
        title: &str,
        status: Option<String>,
    ) -> Result<Object> {
        self.create_in(project, Some(region), object_type, title, status)
    }

    /// Tworzy obiekt na poziomie całego projektu (np. założenie projektu).
    pub fn create_project_object(
        &self,
        project: &str,
        object_type: ObjectType,
        title: &str,
        status: Option<String>,
    ) -> Result<Object> {
        self.create_in(project, None, object_type, title, status)
    }

    fn create_in(
        &self,
        project: &str,
        region: Option<&str>,
        object_type: ObjectType,
        title: &str,
        status: Option<String>,
    ) -> Result<Object> {
        let dir = self.type_dir(project, region, object_type)?;
        let full_dir = self.root().join(&dir);
        fs::create_dir_all(&full_dir)?;

        let title = match title.trim() {
            "" => "Bez tytułu".to_string(),
            t => t.to_string(),
        };
        // Nazwa unikalna w całym projekcie: linki [[slug]] muszą być jednoznaczne.
        let taken = self.project_slugs(project);
        let file_name = unique_file_name(&full_dir, &slugify(&title), &taken);
        let now = now_rfc3339();

        let mut extra = BTreeMap::new();
        extra.insert("created".to_string(), Value::String(now.clone()));
        extra.insert("updated".to_string(), Value::String(now));

        let obj = Object {
            meta: Meta {
                id: new_id(),
                object_type,
                title,
                status: status.filter(|s| !s.is_empty()),
                project: Some(project.to_string()),
                region: region.map(str::to_string),
                regions: Vec::new(),
                extra,
            },
            body: "\n".to_string(),
            path: PathBuf::from(format!("{dir}/{file_name}")),
        };
        self.write_object(&obj)?;
        Ok(obj)
    }

    /// Nakłada zmiany na obiekt i zapisuje go. Nieznane pola zostają.
    pub fn update_object(&self, rel: &str, patch: ObjectPatch) -> Result<Object> {
        let mut obj = self.read_object(rel)?;

        if let Some(title) = patch.title {
            let title = title.trim();
            if title.is_empty() {
                return Err(Error::InvalidInput("tytuł nie może być pusty".into()));
            }
            obj.meta.title = title.to_string();
        }
        if let Some(status) = patch.status {
            obj.meta.status = Some(status).filter(|s| !s.is_empty());
        }
        if let Some(body) = patch.body {
            obj.body = body;
        }
        for (key, value) in patch.fields {
            if RESERVED_FIELDS.contains(&key.as_str()) {
                return Err(Error::InvalidInput(format!("pole `{key}` ustawia się osobno")));
            }
            if value.is_null() {
                obj.meta.extra.remove(&key);
            } else {
                obj.meta.extra.insert(key, value);
            }
        }
        obj.meta
            .extra
            .insert("updated".to_string(), Value::String(now_rfc3339()));

        self.write_object(&obj)?;
        Ok(obj)
    }

    /// Przenosi obiekt do `.titanium/trash/`.
    pub fn delete_object(&self, rel: &str) -> Result<()> {
        let full = self.resolve(rel)?;
        if !full.is_file() {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        let trash = self.root().join(".titanium").join("trash");
        fs::create_dir_all(&trash)?;
        let stamp = time::OffsetDateTime::now_utc().unix_timestamp();
        let name = full
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        fs::rename(&full, trash.join(format!("{stamp}-{name}")))?;
        Ok(())
    }

    /// Nazwy (bez .md, małymi literami) wszystkich plików Markdown w projekcie.
    fn project_slugs(&self, project: &str) -> HashSet<String> {
        let dir = self.root().join("projects").join(project);
        walkdir::WalkDir::new(dir)
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".md").map(str::to_lowercase)
            })
            .collect()
    }

    pub(crate) fn write_object(&self, obj: &Object) -> Result<()> {
        let full = self.resolve(&obj.path.to_string_lossy())?;
        write_atomic(&full, &frontmatter::render(&obj.meta, &obj.body)?)
    }

    /// Folder obiektów danego typu w regionie (ścieżka względna).
    /// Folder obiektów danego typu: w regionie albo (gdy `region` = None) w projekcie.
    fn type_dir(&self, project: &str, region: Option<&str>, object_type: ObjectType) -> Result<String> {
        check_segment(project)?;
        let folder = object_type.folder().ok_or_else(|| {
            Error::InvalidInput(format!("typ {object_type:?} nie ma własnego folderu"))
        })?;
        match region {
            Some(region) => {
                check_segment(region)?;
                Ok(format!("projects/{project}/regions/{region}/{folder}"))
            }
            None => Ok(format!("projects/{project}/{folder}")),
        }
    }
}

pub(crate) fn check_segment(s: &str) -> Result<()> {
    let ok = !s.is_empty()
        && !s.starts_with('.')
        && !s.contains(['/', '\\'])
        && s != "..";
    if ok {
        Ok(())
    } else {
        Err(Error::InvalidPath(s.to_string()))
    }
}

fn write_atomic(path: &Path, content: &str) -> Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    fs::write(&tmp, content)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

fn unique_file_name(dir: &Path, slug: &str, taken: &HashSet<String>) -> String {
    let mut n = 1;
    loop {
        let stem = if n == 1 { slug.to_string() } else { format!("{slug}-{n}") };
        let name = format!("{stem}.md");
        if !taken.contains(&stem) && !dir.join(&name).exists() {
            return name;
        }
        n += 1;
    }
}

/// Czytelna nazwa pliku z tytułu: "Montaż turbo" → "montaz-turbo".
pub fn slugify(title: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in title.chars().flat_map(char::to_lowercase) {
        let mapped = match ch {
            'ą' | 'ä' | 'á' | 'à' => 'a',
            'ć' | 'č' => 'c',
            'ę' | 'é' | 'è' | 'ě' => 'e',
            'í' => 'i',
            'ł' => 'l',
            'ń' | 'ň' => 'n',
            'ó' | 'ö' | 'ô' => 'o',
            'ř' => 'r',
            'ś' | 'š' | 'ß' => 's',
            'ú' | 'ü' | 'ů' => 'u',
            'ý' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            c => c,
        };
        if mapped.is_ascii_alphanumeric() {
            out.push(mapped);
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    if out.len() > 60 {
        out.truncate(60);
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "bez-tytulu".to_string()
    } else {
        out
    }
}

pub(crate) fn now_rfc3339() -> String {
    let now = time::OffsetDateTime::now_utc();
    let now = now.replace_nanosecond(0).unwrap_or(now);
    now.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempVault {
        vault: Vault,
        dir: PathBuf,
    }

    impl Drop for TempVault {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn temp_vault() -> TempVault {
        let dir = std::env::temp_dir().join(format!("titanium-store-{}", new_id()));
        TempVault {
            vault: Vault::init(&dir).unwrap(),
            dir,
        }
    }

    #[test]
    fn slugify_handles_polish_and_symbols() {
        assert_eq!(slugify("Montaż turbo"), "montaz-turbo");
        assert_eq!(slugify("  Wymiana łożysk (przód)! "), "wymiana-lozysk-przod");
        assert_eq!(slugify("Kühler / Öl"), "kuhler-ol");
        assert_eq!(slugify("!!!"), "bez-tytulu");
        assert!(slugify(&"a".repeat(100)).len() <= 60);
    }

    #[test]
    fn create_list_update_delete() {
        let t = temp_vault();
        let v = &t.vault;

        let a = v
            .create_object("e36", "silnik", ObjectType::Task, "Montaż turbo", Some("do-zrobienia".into()))
            .unwrap();
        let b = v
            .create_object("e36", "silnik", ObjectType::Task, "Montaż turbo", None)
            .unwrap();
        assert_eq!(a.path, PathBuf::from("projects/e36/regions/silnik/tasks/montaz-turbo.md"));
        assert_eq!(b.path, PathBuf::from("projects/e36/regions/silnik/tasks/montaz-turbo-2.md"));
        assert_ne!(a.meta.id, b.meta.id);

        let list = v.list_objects("e36", "silnik", ObjectType::Task).unwrap();
        assert_eq!(list.len(), 2);

        // Ten sam tytuł w innym module / regionie dostaje inną nazwę pliku.
        let note = v
            .create_object("e36", "zawieszenie", ObjectType::Note, "Montaż turbo", None)
            .unwrap();
        assert_eq!(note.slug(), "montaz-turbo-3");

        let mut fields = BTreeMap::new();
        fields.insert("due".to_string(), Value::String("2026-12-15".into()));
        let rel = a.path.to_string_lossy().into_owned();
        let updated = v
            .update_object(
                &rel,
                ObjectPatch {
                    status: Some("w-trakcie".into()),
                    body: Some("\n- [ ] Zamontować\n".into()),
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.meta.id, a.meta.id);
        assert_eq!(updated.meta.status.as_deref(), Some("w-trakcie"));
        assert!(updated.meta.extra.contains_key("due"));
        assert!(updated.meta.extra.contains_key("created"));

        // Odczyt z dysku daje to samo.
        assert_eq!(v.read_object(&rel).unwrap(), updated);

        // null usuwa pole, pusty status czyści status.
        let mut fields = BTreeMap::new();
        fields.insert("due".to_string(), Value::Null);
        let cleared = v
            .update_object(
                &rel,
                ObjectPatch {
                    status: Some(String::new()),
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(!cleared.meta.extra.contains_key("due"));
        assert_eq!(cleared.meta.status, None);

        v.delete_object(&rel).unwrap();
        assert_eq!(v.list_objects("e36", "silnik", ObjectType::Task).unwrap().len(), 1);
        assert_eq!(fs::read_dir(t.dir.join(".titanium/trash")).unwrap().count(), 1);
    }

    #[test]
    fn reserved_fields_and_empty_title_are_rejected() {
        let t = temp_vault();
        let obj = t
            .vault
            .create_object("e36", "silnik", ObjectType::Task, "X", None)
            .unwrap();
        let rel = obj.path.to_string_lossy().into_owned();

        let mut fields = BTreeMap::new();
        fields.insert("id".to_string(), Value::String("hack".into()));
        let r = t.vault.update_object(&rel, ObjectPatch { fields, ..Default::default() });
        assert!(matches!(r, Err(Error::InvalidInput(_))));

        let r = t.vault.update_object(
            &rel,
            ObjectPatch {
                title: Some("  ".into()),
                ..Default::default()
            },
        );
        assert!(matches!(r, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn paths_outside_vault_are_rejected() {
        let t = temp_vault();
        for bad in ["../x.md", "/etc/passwd", "", "projects/../../x.md"] {
            assert!(matches!(t.vault.resolve(bad), Err(Error::InvalidPath(_))), "{bad}");
        }
        assert!(t
            .vault
            .create_object("..", "silnik", ObjectType::Task, "X", None)
            .is_err());
        assert!(t
            .vault
            .create_object("e36", "silnik", ObjectType::Project, "X", None)
            .is_err());
    }

    #[test]
    fn project_level_objects() {
        let t = temp_vault();
        let a = t
            .vault
            .create_project_object("e36", ObjectType::Assumption, "Budżet 40 000 zł", Some("aktywne".into()))
            .unwrap();
        assert_eq!(a.path, PathBuf::from("projects/e36/assumptions/budzet-40-000-zl.md"));
        assert_eq!(a.meta.region, None);
        let list = t.vault.list_project_objects("e36", ObjectType::Assumption).unwrap();
        assert_eq!(list.len(), 1);
        assert!(t.vault.list_project_objects("..", ObjectType::Assumption).is_err());
    }

    #[test]
    fn missing_region_folder_gives_empty_list() {
        let t = temp_vault();
        assert!(t
            .vault
            .list_objects("e36", "silnik", ObjectType::Task)
            .unwrap()
            .is_empty());
    }
}
