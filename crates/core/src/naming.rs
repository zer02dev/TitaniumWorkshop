//! Nazwy plików obiektów: plik nazywa się tak jak obiekt, więc po zmianie
//! tytułu zmienia się też nazwa pliku i wszystkie linki do niego w projekcie.

use crate::error::{Error, Result};
use crate::files::file_region;
use crate::fsutil::{replace_if_unchanged, sync_parent};
use crate::model::{Object, ObjectType};
use crate::store::{slugify, unique_file_name, MAX_WRITE_ATTEMPTS};
use crate::vault::Vault;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// Obiekt, którego plik nazywa się inaczej niż wynika z tytułu.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Misnamed {
    pub title: String,
    pub path: String,
    /// Nowa nazwa pliku (z `.md`).
    pub name: String,
}

/// Zmieniony plik: ścieżka, poprzednia i nowa treść.
type Edit = (PathBuf, Vec<u8>, Vec<u8>);

impl Vault {
    /// Ścieżka obiektu o danym `id`. Plik mógł dostać nową nazwę po otwarciu
    /// edycji, a jego stara nazwa mogła przejść na zupełnie inny obiekt.
    pub fn locate(&self, rel: &str, id: Option<&str>) -> Result<String> {
        let Some(id) = id else { return Ok(rel.to_string()) };
        let at_path = self.read_object(rel);
        if at_path.as_ref().is_ok_and(|o| o.meta.id == id) {
            return Ok(rel.to_string());
        }
        let dir = rel.rsplit_once('/').map_or("", |(dir, _)| dir);
        let same: Vec<Object> = self.list_in(dir).into_iter().filter(|o| o.meta.id == id).collect();
        match (same.as_slice(), at_path) {
            ([only], _) => Ok(rel_path(only)),
            (_, Ok(_)) => Err(Error::Conflict("pod tą nazwą jest teraz inny obiekt".into())),
            // Brak pliku albo błąd w nim zgłosi dopiero właściwa operacja.
            (_, Err(_)) => Ok(rel.to_string()),
        }
    }

    /// Obiekty w całym vaulcie, których nazwa pliku nie pasuje do tytułu.
    pub fn misnamed(&self) -> Result<Vec<Misnamed>> {
        let mut objects = self.scan()?.objects;
        objects.sort_by(|a, b| a.path.cmp(&b.path));
        let mut names: HashMap<String, HashMap<String, usize>> = HashMap::new();
        let mut out = Vec::new();
        for obj in &objects {
            let path = rel_path(obj);
            let Some(project) = path.split('/').nth(1) else { continue };
            let taken = names.entry(project.to_string()).or_insert_with(|| self.project_names(project));
            if let Some(name) = self.new_name(obj, taken) {
                *taken.entry(stem(&name)).or_default() += 1;
                if let Some(n) = taken.get_mut(&obj.slug().to_lowercase()) {
                    *n -= 1;
                }
                out.push(Misnamed { title: obj.meta.title.clone(), path, name });
            }
        }
        Ok(out)
    }

    /// Poprawia nazwy podanych plików. Zwraca błędy (pusta lista = wszystko się udało).
    pub fn fix_names(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter_map(|path| {
                let result = self.read_object(path).and_then(|obj| self.rename_to_title(&obj));
                result.err().map(|e| format!("{path}: {e}"))
            })
            .collect()
    }

    /// Nadaje plikowi nazwę z tytułu i poprawia linki. Zwraca nową ścieżkę albo
    /// `None`, gdy nazwa jest już dobra. Po błędzie wszystko zostaje po staremu.
    pub(crate) fn rename_to_title(&self, obj: &Object) -> Result<Option<PathBuf>> {
        let old_rel = rel_path(obj);
        let project = old_rel.split('/').nth(1).unwrap_or_default();
        let names = self.project_names(project);
        let Some(name) = self.new_name(obj, &names) else { return Ok(None) };
        let old_slug = obj.slug().to_lowercase();
        if names.get(&old_slug).is_some_and(|n| *n > 1) {
            return Err(Error::InvalidInput("inny plik ma taką samą nazwę, więc nie wiadomo, na który wskazują linki".into()));
        }
        let new_rel = format!("{}/{name}", old_rel.rsplit_once('/').map_or("", |(dir, _)| dir));
        let link = Relink { old_slug, old_rel: old_rel.clone(), new_slug: stem(&name), new_rel: new_rel.clone() };

        let (old_full, new_full) = (self.resolve(&old_rel)?, self.resolve(&new_rel)?);
        // Najpierw odczyt wszystkiego: bez niego nie wiadomo, czy linki będą dobre.
        let mut edits = self.link_edits(project, &link)?;
        if new_full.exists() {
            return Err(Error::InvalidInput(format!("plik {new_rel} już istnieje")));
        }
        fs::rename(&old_full, &new_full)?;
        sync_parent(&new_full);

        let mut done: Vec<Edit> = Vec::new();
        for (path, old, new) in edits.iter_mut() {
            if *path == old_full {
                path.clone_from(&new_full);
            }
            match write_links(path, old, new, &link) {
                Ok(Some(edit)) => done.push(edit),
                Ok(None) => {}
                Err(e) => {
                    for (path, old, new) in done.iter().rev() {
                        let _ = replace_if_unchanged(path, new, old);
                    }
                    fs::rename(&new_full, &old_full)?;
                    return Err(e);
                }
            }
        }
        Ok(Some(PathBuf::from(new_rel)))
    }

    /// Nowa nazwa pliku (z `.md`) albo `None`, gdy obecna jest dobra.
    fn new_name(&self, obj: &Object, names: &HashMap<String, usize>) -> Option<String> {
        let rel = rel_path(obj);
        let (dir, _) = rel.rsplit_once('/')?;
        // Tylko zwykłe obiekty w swoich folderach. Opisy plików mają własne nazwy.
        let folder = match dir.split('/').collect::<Vec<_>>()[..] {
            ["projects", _, folder] | ["projects", _, "regions", _, folder] => folder,
            _ => return None,
        };
        let kind = obj.meta.object_type;
        if matches!(kind, ObjectType::File | ObjectType::Canvas) || kind.folder() != Some(folder) {
            return None;
        }
        let wanted = slugify(&name_source(obj));
        let current = obj.slug().to_lowercase();
        if current == wanted {
            return None;
        }
        // Numer zostaje, dopóki nazwę bez numeru ma inny plik.
        let numbered = current
            .strip_prefix(&wanted)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        let taken = names.iter().filter(|(_, n)| **n > 0).map(|(name, _)| name.clone()).collect();
        if numbered && names.get(&wanted).is_some_and(|n| *n > 0) {
            return None;
        }
        Some(unique_file_name(&self.root().join(dir), &wanted, &taken))
    }

    /// Nazwy plików Markdown w projekcie (bez `.md`, małymi literami) i ile ich jest.
    fn project_names(&self, project: &str) -> HashMap<String, usize> {
        let mut names = HashMap::new();
        for slug in self.markdown_names(project) {
            *names.entry(slug).or_default() += 1;
        }
        names
    }

    /// Notatki i tablice projektu, w których trzeba poprawić linki.
    fn link_edits(&self, project: &str, link: &Relink) -> Result<Vec<Edit>> {
        let dir = self.resolve(&format!("projects/{project}"))?;
        let mut edits = Vec::new();
        let walk = WalkDir::new(&dir).follow_links(false).into_iter().filter_entry(|e| {
            e.depth() == 0 || e.file_type().is_file() || !e.file_name().to_string_lossy().starts_with('.')
        });
        for entry in walk {
            let entry = entry.map_err(std::io::Error::from)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel = entry.path().strip_prefix(self.root()).unwrap_or(entry.path());
            // Dokumenty i załączniki to pliki użytkownika, a nie obiekty.
            if !entry.file_type().is_file() || file_region(&rel.to_string_lossy().replace('\\', "/")).is_some() {
                continue;
            }
            if name.starts_with('.') {
                if name.ends_with(".md.icloud") || name.ends_with(".canvas.icloud") {
                    return Err(Error::InvalidInput("nie wszystkie pliki są pobrane z iCloud".into()));
                }
                continue;
            }
            if !name.ends_with(".md") && !name.ends_with(".canvas") {
                continue;
            }
            let old = fs::read(entry.path())?;
            if let Some(new) = link.apply_to(entry.path(), &old) {
                edits.push((entry.into_path(), old, new));
            }
        }
        Ok(edits)
    }
}

/// Tekst, z którego powstaje nazwa pliku. Wpis dziennika zaczyna się od daty.
pub(crate) fn name_source(obj: &Object) -> String {
    let date = ["date", "created"]
        .iter()
        .filter_map(|key| obj.meta.extra.get(*key)?.as_str()?.get(..10))
        .find(|d| d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }));
    match (obj.meta.object_type, date) {
        (ObjectType::Log, Some(date)) if !obj.meta.title.starts_with(date) => format!("{date} {}", obj.meta.title),
        _ => obj.meta.title.clone(),
    }
}

fn rel_path(obj: &Object) -> String {
    obj.path.to_string_lossy().replace('\\', "/")
}

fn stem(name: &str) -> String {
    name.strip_suffix(".md").unwrap_or(name).to_lowercase()
}

/// Zapisuje poprawione linki. Gdy plik zmienił się w międzyczasie, poprawia
/// nową treść. Zwraca wykonaną zmianę albo `None`, gdy linków już nie ma.
fn write_links(path: &Path, old: &[u8], new: &[u8], link: &Relink) -> Result<Option<Edit>> {
    let (mut old, mut new) = (old.to_vec(), new.to_vec());
    for _ in 0..MAX_WRITE_ATTEMPTS {
        if replace_if_unchanged(path, &old, &new)? {
            return Ok(Some((path.to_path_buf(), old, new)));
        }
        old = fs::read(path)?;
        match link.apply_to(path, &old) {
            Some(text) => new = text,
            None => return Ok(None),
        }
    }
    Err(Error::Conflict("plik ciągle zmienia się w innym programie".into()))
}

/// Zamiana linków do pliku, który dostał nową nazwę.
struct Relink {
    old_slug: String,
    old_rel: String,
    new_slug: String,
    new_rel: String,
}

impl Relink {
    /// Nowa treść pliku albo `None`, gdy nie ma w nim takich linków.
    fn apply_to(&self, path: &Path, bytes: &[u8]) -> Option<Vec<u8>> {
        let text = std::str::from_utf8(bytes).ok()?;
        let mut new = self.links(text);
        // Karty tablicy wskazują pełną ścieżkę pliku.
        if path.extension().is_some_and(|e| e == "canvas") {
            for slash in ["/", "\\/"] {
                let quoted = |rel: &str| format!("\"{}\"", rel.replace('/', slash));
                new = new.replace(&quoted(&self.old_rel), &quoted(&self.new_rel));
            }
        }
        (new != text).then(|| new.into_bytes())
    }

    /// Zamienia cele linków `[[...]]`. Etykiety, kotwice i odstępy zostają.
    fn links(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find("[[") {
            let (before, after) = rest.split_at(start + 2);
            out.push_str(before);
            let Some(end) = after.find("]]") else {
                rest = after;
                break;
            };
            let inner = &after[..end];
            // W tabelach Markdown kreska jest zapisana jako `\|`.
            let target = inner.split(['|', '#']).next().unwrap_or_default().trim_end_matches('\\');
            let name = target.trim();
            match self.target(name).filter(|_| !inner.contains('\n')) {
                Some(new) => out.push_str(&inner.replacen(name, &new, 1)),
                None => out.push_str(inner),
            }
            out.push_str("]]");
            rest = &after[end + 2..];
        }
        out.push_str(rest);
        out
    }

    fn target(&self, name: &str) -> Option<String> {
        let (bare, ext) = match name.strip_suffix(".md") {
            Some(bare) => (bare, ".md"),
            None => (name, ""),
        };
        let bare = bare.to_lowercase();
        if bare == self.old_slug {
            Some(format!("{}{ext}", self.new_slug))
        } else if bare == self.old_rel.trim_end_matches(".md").to_lowercase() {
            Some(format!("{}{ext}", self.new_rel.trim_end_matches(".md")))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{new_id, ObjectBase, ObjectPatch};

    struct Temp(PathBuf, Vault);

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("titanium-naming-{}", new_id()));
            let vault = Vault::init(&dir).unwrap();
            Self(dir, vault)
        }

        fn add(&self, kind: ObjectType, title: &str, body: &str) -> Object {
            let new = ObjectPatch { title: Some(title.into()), body: Some(body.into()), ..Default::default() };
            self.1.create_with("e36", Some("silnik"), kind, None, new).unwrap()
        }

        fn title(&self, path: &str, title: &str) -> Object {
            self.1.update_object(path, ObjectPatch { title: Some(title.into()), ..Default::default() }).unwrap()
        }

        fn text(&self, obj: &Object) -> String {
            fs::read_to_string(self.0.join(&obj.path)).unwrap()
        }
    }

    const SILNIK: &str = "projects/e36/regions/silnik";

    #[test]
    fn file_and_links_follow_the_title() {
        let t = Temp::new();
        let task = t.add(ObjectType::Task, "Nowe zadanie", "\n");
        assert!(task.path.ends_with("nowe-zadanie.md"));
        let note = t.add(
            ObjectType::Note,
            "Uwagi",
            "\n[[nowe-zadanie]] [[ Nowe-Zadanie |Nowe zadanie]] [[nowe-zadanie#a]] | [[nowe-zadanie\\|x]] |\n\
             [[nowe-zadanie-2]] [[projects/e36/regions/silnik/tasks/nowe-zadanie.md]] nowe-zadanie\n",
        );
        let steps = serde_yaml::from_str("[{ title: A, task: '[[nowe-zadanie]]' }]").unwrap();
        let new = ObjectPatch { title: Some("Plan".into()), fields: [("steps".into(), steps)].into(), ..Default::default() };
        let plan = t.1.create_with("e36", Some("silnik"), ObjectType::Plan, None, new).unwrap();
        let board = format!("{{\"nodes\":[{{\"id\":\"a\",\"type\":\"file\",\"x\":0,\"y\":0,\"width\":100,\"height\":100,\"file\":\"{SILNIK}/tasks/nowe-zadanie.md\"}}],\"edges\":[]}}");
        let canvas = t.1.create_canvas_with("e36", "silnik", "Tablica", &board).unwrap();
        // Zwykły dokument należy do użytkownika i nie może się zmienić.
        let doc = t.0.join(SILNIK).join("documents/opis.md");
        fs::create_dir_all(doc.parent().unwrap()).unwrap();
        fs::write(&doc, "[[nowe-zadanie]]").unwrap();

        let task = t.title(&task.path.to_string_lossy(), "Montaż turbo");
        assert_eq!(rel_path(&task), format!("{SILNIK}/tasks/montaz-turbo.md"));
        assert!(!t.0.join(SILNIK).join("tasks/nowe-zadanie.md").exists());
        assert!(t.text(&note).contains(
            "[[montaz-turbo]] [[ montaz-turbo |Nowe zadanie]] [[montaz-turbo#a]] | [[montaz-turbo\\|x]] |\n\
             [[nowe-zadanie-2]] [[projects/e36/regions/silnik/tasks/montaz-turbo.md]] nowe-zadanie\n"
        ));
        assert!(t.text(&plan).contains("[[montaz-turbo]]"));
        assert!(t.1.read_canvas(&canvas.path).unwrap().contains("tasks/montaz-turbo.md"));
        assert_eq!(fs::read_to_string(&doc).unwrap(), "[[nowe-zadanie]]");
        assert!(t.1.misnamed().unwrap().is_empty());
    }

    #[test]
    fn late_save_never_reaches_another_object() {
        let t = Temp::new();
        let first = t.add(ObjectType::Task, "Nowe zadanie", "\n");
        let old = rel_path(&first);
        let first = t.title(&old, "Pierwsze");
        let second = t.add(ObjectType::Task, "Nowe zadanie", "\n");
        assert_eq!(rel_path(&second), old);

        // Zapis rozpoczęty przed zmianą nazwy zna tylko starą ścieżkę.
        let patch = |id: &str| ObjectPatch {
            body: Some("\nTreść\n".into()),
            base: Some(ObjectBase { id: Some(id.into()), body: Some("\n".into()), ..Default::default() }),
            ..Default::default()
        };
        let saved = t.1.update_object(&old, patch(&first.meta.id)).unwrap();
        assert_eq!(saved.path, first.path);
        assert_eq!(t.1.read_object(&old).unwrap().body.trim(), "");
        assert!(matches!(t.1.update_object(&old, patch("inny")), Err(Error::Conflict(_))));
        // To samo przy usuwaniu.
        assert!(t.1.locate(&old, Some("inny")).is_err());
        assert_eq!(t.1.locate(&old, Some(&first.meta.id)).unwrap(), rel_path(&first));
    }

    #[test]
    fn numbers_dates_and_special_files() {
        let t = Temp::new();
        let a = t.add(ObjectType::Note, "Uwagi", "\n");
        let b = t.add(ObjectType::Note, "Inne", "\n");
        let b = t.title(&rel_path(&b), "Uwagi");
        assert!(b.path.ends_with("uwagi-2.md"));
        // Bez zmiany tytułu nazwa się nie zmienia, a numer jest potrzebny.
        assert_eq!(t.title(&rel_path(&b), "Uwagi").path, b.path);
        assert!(t.1.misnamed().unwrap().is_empty());
        assert!(a.path.ends_with("uwagi.md"));

        let date = |d: &str| ObjectPatch { fields: [("date".to_string(), d.into())].into(), ..Default::default() };
        let new = ObjectPatch { title: Some("Praca".into()), ..date("2026-11-24") };
        let log = t.1.create_with("e36", Some("silnik"), ObjectType::Log, Some("2026-11-24 Praca"), new).unwrap();
        let log = t.title(&rel_path(&log), "Turbo");
        assert!(log.path.ends_with("2026-11-24-turbo.md"));
        let log = t.1.update_object(&rel_path(&log), date("2026-11-25")).unwrap();
        assert!(log.path.ends_with("2026-11-25-turbo.md"));
    }

    #[test]
    fn old_names_are_listed_and_fixed() {
        let t = Temp::new();
        let a = t.add(ObjectType::Part, "Turbo", "\n");
        let note = t.add(ObjectType::Note, "Uwagi", "\n[[nowa-czesc]]\n");
        let old = format!("{SILNIK}/parts/nowa-czesc.md");
        fs::rename(t.0.join(&a.path), t.0.join(&old)).unwrap();
        let found = t.1.misnamed().unwrap();
        assert_eq!(found, [Misnamed { title: "Turbo".into(), path: old.clone(), name: "turbo.md".into() }]);

        // Gdy nie da się sprawdzić wszystkich linków, nic się nie zmienia.
        let missing = t.0.join(SILNIK).join("notes/.inna.md.icloud");
        fs::write(&missing, "").unwrap();
        assert_eq!(t.1.fix_names(std::slice::from_ref(&old)).len(), 1);
        assert!(t.0.join(&old).exists() && t.text(&note).contains("[[nowa-czesc]]"));
        // Tytuł i tak się zapisuje.
        assert_eq!(rel_path(&t.title(&old, "Turbo GT")), old);

        fs::remove_file(&missing).unwrap();
        assert!(t.1.fix_names(&[old]).is_empty());
        assert!(t.text(&note).contains("[[turbo-gt]]"));
        assert!(t.1.misnamed().unwrap().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn failed_rename_is_undone() {
        use std::os::unix::fs::PermissionsExt;
        let t = Temp::new();
        let a = t.add(ObjectType::Part, "Turbo", "\n");
        let note = t.add(ObjectType::Note, "Uwagi", "\n[[nowa-czesc]]\n");
        let task = t.add(ObjectType::Task, "Montaż", "\n[[nowa-czesc]]\n");
        let old = format!("{SILNIK}/parts/nowa-czesc.md");
        fs::rename(t.0.join(&a.path), t.0.join(&old)).unwrap();
        // Do folderu zadań nie da się pisać.
        let tasks = t.0.join(SILNIK).join("tasks");
        fs::set_permissions(&tasks, fs::Permissions::from_mode(0o555)).unwrap();
        let errors = t.1.fix_names(std::slice::from_ref(&old));
        fs::set_permissions(&tasks, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(errors.len(), 1);
        assert!(t.0.join(&old).exists());
        assert!(t.text(&note).contains("[[nowa-czesc]]") && t.text(&task).contains("[[nowa-czesc]]"));
    }
}
