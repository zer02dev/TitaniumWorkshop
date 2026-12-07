//! Tworzenie, odczyt, edycja i usuwanie obiektów w vaulcie.
//!
//! Zapis jest atomowy i trwały (zob. `fsutil`), a zmiany sprawdzają, czy plik
//! nie zmienił się w międzyczasie. Usunięte obiekty trafiają do
//! `.titanium/trash/`, a nie znikają bezpowrotnie.

use crate::error::{Error, Result};
use crate::frontmatter;
use crate::fsutil::{self, replace_if_unchanged, write_atomic};
use crate::naming::name_source;
use crate::model::{new_id, Meta, Object, ObjectPatch, ObjectType};
use crate::vault::Vault;
use serde_yaml::Value;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Pola zarządzane przez typowane pola `Meta`; nie wolno ich ustawiać przez `fields`.
const RESERVED_FIELDS: &[&str] = &["id", "type", "title", "status", "project", "region", "regions"];

/// Ile razy ponawiamy zapis, gdy plik zmienia się w trakcie.
pub(crate) const MAX_WRITE_ATTEMPTS: usize = 5;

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

    pub(crate) fn list_in(&self, dir: &str) -> Vec<Object> {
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
        self.create_with(project, Some(region), object_type, None, ObjectPatch { title: Some(title.into()), status, ..Default::default() })
    }

    /// Tworzy obiekt na poziomie całego projektu (np. założenie projektu).
    pub fn create_project_object(
        &self,
        project: &str,
        object_type: ObjectType,
        title: &str,
        status: Option<String>,
    ) -> Result<Object> {
        self.create_with(project, None, object_type, None, ObjectPatch { title: Some(title.into()), status, ..Default::default() })
    }

    /// Tworzy od razu cały obiekt jednym zapisem, więc nigdy nie zostaje
    /// plik bez treści lub pól. Bez `region` obiekt należy do projektu.
    /// `name` to tekst, z którego powstaje nazwa pliku (domyślnie tytuł).
    pub fn create_with(
        &self,
        project: &str,
        region: Option<&str>,
        object_type: ObjectType,
        name: Option<&str>,
        mut new: ObjectPatch,
    ) -> Result<Object> {
        check_fields(&new)?;
        if object_type == ObjectType::Storage {
            // Miejsce zawsze ma kod: bez podanego dostaje wolny, losowy.
            if new.fields.get("code").is_none_or(Value::is_null) {
                new.fields.insert("code".into(), Value::String(self.suggest_code()?));
            }
            self.check_storage_code(&mut new, None)?;
        }
        let dir = self.type_dir(project, region, object_type)?;
        let full_dir = self.root().join(&dir);
        fs::create_dir_all(&full_dir)?;

        let title = match new.title.as_deref().unwrap_or_default().trim() {
            "" => "Bez tytułu".to_string(),
            t => t.to_string(),
        };
        // Nazwa unikalna w całym projekcie: linki [[slug]] muszą być jednoznaczne.
        let taken = self.project_slugs(project);
        let file_name = unique_file_name(&full_dir, &slugify(name.unwrap_or(&title)), &taken);
        let now = now_rfc3339();

        let mut extra: BTreeMap<_, _> = new.fields.into_iter().filter(|(_, v)| !v.is_null()).collect();
        extra.insert("created".to_string(), Value::String(now.clone()));
        extra.insert("updated".to_string(), Value::String(now));

        let obj = Object {
            meta: Meta {
                id: new_id(),
                object_type,
                title,
                status: new.status.filter(|s| !s.is_empty()),
                project: Some(project.to_string()),
                region: region.map(str::to_string),
                regions: Vec::new(),
                extra,
            },
            body: new.body.unwrap_or_else(|| "\n".to_string()),
            path: PathBuf::from(format!("{dir}/{file_name}")),
        };
        self.write_object(&obj)?;
        Ok(obj)
    }

    /// Nakłada zmiany na obiekt i zapisuje go. Nieznane pola zostają.
    /// Nowy tytuł zmienia też nazwę pliku, więc wynik może mieć inną ścieżkę.
    /// Gdy `patch.base` nie zgadza się z plikiem, zwraca [`Error::Conflict`]
    /// i niczego nie zmienia.
    pub fn update_object(&self, rel: &str, mut patch: ObjectPatch) -> Result<Object> {
        if patch.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Err(Error::InvalidInput("tytuł nie może być pusty".into()));
        }
        check_fields(&patch)?;
        let rel = self.locate(rel, patch.base.as_ref().and_then(|b| b.id.as_deref()))?;
        if patch.fields.get("code").is_some_and(|v| !v.is_null()) {
            let current = self.read_object(&rel)?;
            if current.meta.object_type == ObjectType::Storage {
                self.check_storage_code(&mut patch, Some(&current.meta.id))?;
            }
        }
        let old_name = RefCell::new(String::new());
        let mut saved = self.modify_object(&rel, |obj| {
            check_base(obj, &patch)?;
            old_name.replace(name_source(obj));
            if let Some(title) = &patch.title {
                obj.meta.title = title.trim().to_string();
            }
            if let Some(status) = &patch.status {
                obj.meta.status = Some(status.clone()).filter(|s| !s.is_empty());
            }
            if let Some(body) = &patch.body {
                obj.body = body.clone();
            }
            for (key, value) in &patch.fields {
                if value.is_null() {
                    obj.meta.extra.remove(key);
                } else {
                    obj.meta.extra.insert(key.clone(), value.clone());
                }
            }
            Ok(())
        })?;
        if name_source(&saved) != old_name.into_inner() {
            // Zmiana jest już zapisana. Gdy nie da się zmienić nazwy pliku, zostaje
            // stara i można ją poprawić później (zob. `misnamed`).
            if let Ok(Some(path)) = self.rename_to_title(&saved) {
                saved.path = path;
            }
        }
        Ok(saved)
    }

    /// Kod miejsca w magazynie: poprawny i wolny w całym vaulcie. Zapisujemy
    /// go w postaci znormalizowanej (wielkie litery, bez myślników).
    fn check_storage_code(&self, patch: &mut ObjectPatch, except_id: Option<&str>) -> Result<()> {
        let Some(value) = patch.fields.get("code").filter(|v| !v.is_null()) else {
            return Ok(());
        };
        let raw = match value {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            _ => return Err(Error::InvalidInput("kod musi być tekstem".into())),
        };
        let code = self.check_free_code(&raw, except_id)?;
        patch.fields.insert("code".into(), Value::String(code));
        Ok(())
    }

    /// Wczytuje obiekt, zmienia go i zapisuje z nowym `updated`. Jeśli plik
    /// zmieni się w trakcie, powtarza całość na nowej treści, żeby jej nie zgubić.
    pub(crate) fn modify_object(&self, rel: &str, change: impl Fn(&mut Object) -> Result<()>) -> Result<Object> {
        let full = self.resolve(rel)?;
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let src = fs::read_to_string(&full)?;
            let (meta, body) = frontmatter::parse(&src)?;
            let mut obj = Object { meta, body, path: PathBuf::from(rel) };
            change(&mut obj)?;
            obj.meta
                .extra
                .insert("updated".to_string(), Value::String(now_rfc3339()));
            let text = frontmatter::render(&obj.meta, &obj.body)?;
            if replace_if_unchanged(&full, src.as_bytes(), text.as_bytes())? {
                return Ok(obj);
            }
        }
        Err(Error::Conflict("plik ciągle zmienia się w innym programie".into()))
    }

    /// Przenosi obiekt do `.titanium/trash/`.
    pub fn delete_object(&self, rel: &str) -> Result<()> {
        let full = self.resolve(rel)?;
        if !full.is_file() {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        self.move_to_trash(&full)
    }

    /// Przenosi plik lub folder do kosza. ULID na początku nazwy sprawia, że
    /// elementy o tej samej nazwie nigdy się nie nadpiszą.
    pub(crate) fn move_to_trash(&self, full: &Path) -> Result<()> {
        Ok(fsutil::move_to_trash(&self.trash_dir(), full)?)
    }

    /// Nazwy (bez .md, małymi literami) wszystkich plików Markdown w projekcie.
    fn project_slugs(&self, project: &str) -> HashSet<String> {
        self.markdown_names(project).into_iter().collect()
    }

    /// Jak `project_slugs`, ale nazwa powtarza się tyle razy, ile jest plików.
    pub(crate) fn markdown_names(&self, project: &str) -> Vec<String> {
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
        let text = frontmatter::render(&obj.meta, &obj.body)?;
        Ok(write_atomic(&full, text.as_bytes())?)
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

fn check_fields(patch: &ObjectPatch) -> Result<()> {
    match patch.fields.keys().find(|k| RESERVED_FIELDS.contains(&k.as_str())) {
        Some(key) => Err(Error::InvalidInput(format!("pole `{key}` ustawia się osobno"))),
        None => Ok(()),
    }
}

/// Sprawdza, czy zmieniane wartości są na dysku takie jak na początku edycji.
/// Jeśli na dysku jest już wartość docelowa, konfliktu nie ma.
fn check_base(obj: &Object, patch: &ObjectPatch) -> Result<()> {
    let Some(base) = &patch.base else {
        return Ok(());
    };
    if base.id.as_ref().is_some_and(|id| *id != obj.meta.id) {
        return Err(Error::Conflict("pod tą nazwą jest teraz inny obiekt".into()));
    }
    let conflict = |what: &str| Err(Error::Conflict(format!("{what} zmieniono w innym miejscu")));

    if let (Some(new), Some(old)) = (&patch.title, &base.title) {
        let now = obj.meta.title.trim();
        if now != old.trim() && now != new.trim() {
            return conflict("tytuł");
        }
    }
    if let (Some(new), Some(old)) = (&patch.status, &base.status) {
        let now = obj.meta.status.as_deref().unwrap_or("");
        if now != old && now != new {
            return conflict("status");
        }
    }
    if let (Some(new), Some(old)) = (&patch.body, &base.body) {
        if !same_text(&obj.body, old) && !same_text(&obj.body, new) {
            return conflict("treść");
        }
    }
    for (key, new) in &patch.fields {
        if let Some(old) = base.fields.get(key) {
            let now = obj.meta.extra.get(key).unwrap_or(&Value::Null);
            if !same_value(now, old) && !same_value(now, new) {
                return conflict(&format!("pole `{key}`"));
            }
        }
    }
    Ok(())
}

/// Ta sama treść, pomijając końce linii i puste miejsce na początku i końcu.
fn same_text(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.replace("\r\n", "\n").trim().to_string();
    norm(a) == norm(b)
}

/// Ta sama wartość po przejściu przez JSON (UI nie odróżnia np. 5 od 5.0).
fn same_value(a: &Value, b: &Value) -> bool {
    match (serde_json::to_value(a), serde_json::to_value(b)) {
        (Ok(a), Ok(b)) => same_json(&a, &b),
        _ => a == b,
    }
}

fn same_json(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    match (a, b) {
        (J::Number(x), J::Number(y)) => x == y || x.as_f64() == y.as_f64(),
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_json(x, y)),
        (J::Object(x), J::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same_json(v, w)))
        }
        _ => a == b,
    }
}

pub(crate) fn unique_file_name(dir: &Path, slug: &str, taken: &HashSet<String>) -> String {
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
    use crate::model::ObjectBase;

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

    fn body_patch(body: &str, base: &str) -> ObjectPatch {
        ObjectPatch {
            body: Some(body.into()),
            base: Some(ObjectBase { body: Some(base.into()), ..Default::default() }),
            ..Default::default()
        }
    }

    #[test]
    fn stale_body_is_a_conflict_and_keeps_the_file() {
        let t = temp_vault();
        let v = &t.vault;
        let obj = v.create_object("e36", "silnik", ObjectType::Note, "Notatka", None).unwrap();
        let rel = obj.path.to_string_lossy().into_owned();
        v.update_object(&rel, body_patch("\nA\n", &obj.body)).unwrap();

        // Ktoś inny (Obsidian, AI, synchronizacja) zmienia treść.
        v.update_object(&rel, ObjectPatch { body: Some("\nZ zewnątrz\n".into()), ..Default::default() })
            .unwrap();
        let before = fs::read(t.dir.join(&rel)).unwrap();
        let r = v.update_object(&rel, body_patch("\nMoje\n", "\nA\n"));
        assert!(matches!(&r, Err(Error::Conflict(_))), "{r:?}");
        assert!(r.unwrap_err().to_string().starts_with("konflikt zapisu"));
        assert_eq!(fs::read(t.dir.join(&rel)).unwrap(), before);

        // Różnice w końcach linii i pustych liniach na brzegach to nie konflikt.
        v.update_object(&rel, body_patch("\nMoje\n", "Z zewnątrz\r\n")).unwrap();
        // Ponowienie zapisu, który już się udał, też nie.
        v.update_object(&rel, body_patch("\nMoje\n", "A")).unwrap();
    }

    #[test]
    fn independent_changes_do_not_conflict() {
        let t = temp_vault();
        let v = &t.vault;
        let obj = v
            .create_object("e36", "silnik", ObjectType::Task, "Zadanie", Some("w-trakcie".into()))
            .unwrap();
        let rel = obj.path.to_string_lossy().into_owned();
        v.update_object(&rel, ObjectPatch { body: Some("\nNowa treść\n".into()), ..Default::default() })
            .unwrap();

        let status = |new: &str, old: &str| ObjectPatch {
            status: Some(new.into()),
            base: Some(ObjectBase { status: Some(old.into()), ..Default::default() }),
            ..Default::default()
        };
        let saved = v.update_object(&rel, status("gotowe", "w-trakcie")).unwrap();
        assert_eq!(saved.body.trim(), "Nowa treść");
        assert!(matches!(v.update_object(&rel, status("", "w-trakcie")), Err(Error::Conflict(_))));

        let title = ObjectPatch {
            title: Some("Moje".into()),
            base: Some(ObjectBase { title: Some("Inny".into()), ..Default::default() }),
            ..Default::default()
        };
        assert!(matches!(v.update_object(&rel, title), Err(Error::Conflict(_))));
    }

    #[test]
    fn field_bases_compare_like_json() {
        let t = temp_vault();
        let v = &t.vault;
        let obj = v.create_object("e36", "silnik", ObjectType::Part, "Turbo", None).unwrap();
        let rel = obj.path.to_string_lossy().into_owned();
        let patch = |new: &str, old: &str| {
            let one = |v: &str| BTreeMap::from([("price".to_string(), serde_yaml::from_str::<Value>(v).unwrap())]);
            ObjectPatch {
                fields: one(new),
                base: Some(ObjectBase { fields: one(old), ..Default::default() }),
                ..Default::default()
            }
        };
        // null w bazie = pola nie było.
        v.update_object(&rel, patch("5.0", "null")).unwrap();
        assert!(matches!(v.update_object(&rel, patch("7", "null")), Err(Error::Conflict(_))));
        v.update_object(&rel, patch("[{a: 1.0, b: x}]", "5")).unwrap();
        v.update_object(&rel, patch("null", "[{b: x, a: 1}]")).unwrap();
        // Pole skasowane w innym miejscu: to też zmiana.
        assert!(matches!(v.update_object(&rel, patch("8", "5")), Err(Error::Conflict(_))));
    }

    #[test]
    fn change_during_save_is_not_lost() {
        let t = temp_vault();
        let v = &t.vault;
        let obj = v.create_object("e36", "silnik", ObjectType::Note, "N", None).unwrap();
        let rel = obj.path.to_string_lossy().into_owned();
        let full = t.dir.join(&rel);
        let raced = std::cell::Cell::new(false);
        // Po odczycie, a przed podmianą, inny program dopisuje treść.
        let saved = v
            .modify_object(&rel, |o| {
                if !raced.replace(true) {
                    let src = fs::read_to_string(&full).unwrap();
                    fs::write(&full, src + "dopisane").unwrap();
                }
                o.meta.title = "Nowy".into();
                Ok(())
            })
            .unwrap();
        assert_eq!(saved.meta.title, "Nowy");
        assert!(fs::read_to_string(&full).unwrap().contains("dopisane"));
    }

    #[test]
    fn trash_keeps_files_with_the_same_name() {
        let t = temp_vault();
        for region in ["silnik", "hamulce", "wnetrze"] {
            let dir = t.dir.join("projects/e36/regions").join(region);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("region.md"), region).unwrap();
            t.vault.delete_object(&format!("projects/e36/regions/{region}/region.md")).unwrap();
        }
        assert_eq!(fs::read_dir(t.vault.trash_dir()).unwrap().count(), 3);

        assert_eq!(fsutil::name_tail("krótka.md", 200), "krótka.md");
        let long = "ż".repeat(120) + ".md";
        let tail = fsutil::name_tail(&long, 200);
        assert!(tail.len() <= 200 && tail.ends_with(".md"));
    }
}
