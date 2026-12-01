//! Moduł Pliki: zawartość folderu `regions/<region>/documents/`, razem
//! z podfolderami. Załączniki notatek, dziennika i tablic są osobno, w `files/`.
//!
//! Samych zdjęć i dokumentów nie zmieniamy. Tytuł, znaczniki i zakładki są
//! w osobnym obiekcie typu `file` (folder `file-notes/`), który wskazuje plik
//! w polu `file`. Obiekt powstaje dopiero, gdy jest co zapisać.

use crate::error::{Error, Result};
use crate::attachments::save_in;
use crate::fsutil::{replace_if_unchanged, write_atomic};
use crate::model::{new_id, Object, ObjectPatch, ObjectType};
use crate::store::{check_segment, MAX_WRITE_ATTEMPTS};
use crate::vault::Vault;
use serde::Serialize;
use serde_yaml::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

/// Pliki tekstowe, które można edytować w aplikacji.
pub const TEXT_EXTENSIONS: &[&str] = &["txt", "md", "csv", "log"];
/// Folder modułu i folder załączników w regionie.
const DOCUMENTS: &str = "documents";
pub(crate) const ATTACHMENTS: &str = "files";

const MAX_FOLDER_NAME: usize = 80;
const MAX_FOLDER_DEPTH: usize = 8;
const MAX_TEXT: usize = 2 * 1024 * 1024;

/// Pliki, które wolno otworzyć w domyślnym programie. Bez programów, skryptów,
/// stron HTML i dokumentów z makrami: pozostałe można tylko pokazać w folderze.
const OPENABLE: &[&str] = &[
    "pdf", "jpg", "jpeg", "png", "webp", "gif", "avif", "bmp", "tif", "tiff", "heic", "heif", "txt", "md", "csv",
    "log", "docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "pages", "numbers", "key",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileInfo {
    /// Nazwa pliku (z podfolderem, jeśli w nim leży).
    pub name: String,
    /// Ścieżka względem vaulta.
    pub path: String,
    pub size: u64,
    /// Data zmiany w milisekundach od 1970 r.
    pub modified: u64,
}

/// Pliki modułu i wszystkie jego foldery (także puste), np. `Faktury/2026`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileList {
    pub files: Vec<FileInfo>,
    pub folders: Vec<String>,
}

/// Plik z załączników, który mógł zostać dodany w module Pliki, zanim
/// moduł dostał własny folder.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OldFile {
    #[serde(flatten)]
    pub file: FileInfo,
    /// Używa go notatka, tablica itp.: zostanie skopiowany, a nie przeniesiony.
    pub used: bool,
}

/// Miejsce, w którym plik jest używany.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileUse {
    pub title: String,
    pub path: String,
}

impl Vault {
    pub fn list_files(&self, project: &str, region: &str) -> Result<FileList> {
        let (dir, full) = self.folder(project, region, "")?;
        let mut folders: Vec<String> = visible(&full)
            .filter(|e| e.depth() > 0 && e.file_type().is_dir())
            .filter_map(|e| Some(e.path().strip_prefix(&full).ok()?.to_str()?.replace('\\', "/")))
            .collect();
        folders.sort_by_key(|f| f.to_lowercase());
        Ok(FileList { files: list_dir(&dir, &full), folders })
    }

    /// Liczba plików w regionie (do liczników na panelach).
    pub(crate) fn count_files(&self, project: &str, region: &str) -> usize {
        self.folder(project, region, "").map_or(0, |(_, full)| visible_files(&full).count())
    }

    /// Ścieżka folderu modułu: względna i pełna. Folder nie musi istnieć,
    /// ale po drodze nie może być dowiązań ani ukrytych folderów.
    fn folder(&self, project: &str, region: &str, folder: &str) -> Result<(String, PathBuf)> {
        check_segment(project)?;
        check_segment(region)?;
        let mut rel = format!("projects/{project}/regions/{region}");
        let mut full = self.root().join(&rel);
        for part in std::iter::once(DOCUMENTS).chain(folder.split('/').filter(|_| !folder.is_empty())) {
            check_segment(part)?;
            rel = format!("{rel}/{part}");
            full.push(part);
            if fs::symlink_metadata(&full).is_ok_and(|m| !m.is_dir()) {
                return Err(Error::InvalidPath(rel));
            }
        }
        Ok((rel, full))
    }

    /// Istniejący folder inny niż główny.
    fn subfolder(&self, project: &str, region: &str, folder: &str) -> Result<(String, PathBuf)> {
        let (rel, full) = self.folder(project, region, folder)?;
        if folder.is_empty() || !full.is_dir() {
            return Err(Error::InvalidPath(rel));
        }
        Ok((rel, full))
    }

    /// Zapisuje nowy plik w folderze modułu (`""` = główny) i zwraca jego ścieżkę.
    pub fn save_file(&self, project: &str, region: &str, folder: &str, name: &str, bytes: &[u8]) -> Result<String> {
        let (rel, full) = self.folder(project, region, folder)?;
        Ok(format!("{rel}/{}", save_in(&full, name, bytes)?))
    }

    /// Tworzy folder w folderze `parent` i zwraca jego ścieżkę w module.
    pub fn create_folder(&self, project: &str, region: &str, parent: &str, name: &str) -> Result<String> {
        let name = folder_name(name)?;
        let (_, dir) = match parent {
            "" => self.folder(project, region, "")?,
            _ => self.subfolder(project, region, parent)?,
        };
        let path = if parent.is_empty() { name.clone() } else { format!("{parent}/{name}") };
        if path.split('/').count() > MAX_FOLDER_DEPTH {
            return Err(Error::InvalidInput(format!("foldery mogą mieć najwyżej {MAX_FOLDER_DEPTH} poziomów")));
        }
        fs::create_dir_all(&dir)?;
        check_free(&dir, &name, None)?;
        fs::create_dir(dir.join(&name))?;
        Ok(path)
    }

    /// Zmienia nazwę folderu i zwraca jego nową ścieżkę w module.
    pub fn rename_folder(&self, project: &str, region: &str, folder: &str, name: &str) -> Result<String> {
        let name = folder_name(name)?;
        let (rel, full) = self.subfolder(project, region, folder)?;
        let (parent, old) = folder.rsplit_once('/').unwrap_or(("", folder));
        let path = if parent.is_empty() { name.clone() } else { format!("{parent}/{name}") };
        if name == old {
            return Ok(path);
        }
        let (parent_rel, dir) = self.folder(project, region, parent)?;
        check_free(&dir, &name, Some(old))?;
        self.check_unused(&rel)?;
        self.relocate((project, region), (&rel, &full), &format!("{parent_rel}/{name}"))?;
        Ok(path)
    }

    /// Przenosi do kosza cały folder i opisy jego plików.
    pub fn delete_folder(&self, project: &str, region: &str, folder: &str) -> Result<()> {
        let (rel, full) = self.subfolder(project, region, folder)?;
        let notes = self.notes_under((project, region), &rel)?;
        self.move_to_trash(&full)?;
        for note in notes {
            self.delete_object(&note.path.to_string_lossy())?;
        }
        Ok(())
    }

    /// Przenosi plik do innego folderu modułu i zwraca jego nową ścieżkę.
    pub fn move_file(&self, rel: &str, folder: &str) -> Result<String> {
        let invalid = || Error::InvalidPath(rel.to_string());
        let (project, region, _) = file_region(rel).filter(|r| r.2 == DOCUMENTS).ok_or_else(invalid)?;
        let full = self.region_file(rel)?;
        let (dir_rel, dir) = match folder {
            "" => self.folder(project, region, "")?,
            _ => self.subfolder(project, region, folder)?,
        };
        let (from, name) = rel.rsplit_once('/').ok_or_else(invalid)?;
        if from == dir_rel {
            return Ok(rel.to_string());
        }
        self.check_unused(rel)?;
        let target = format!("{dir_rel}/{}", free_name(&dir, name));
        self.relocate((project, region), (rel, &full), &target)?;
        Ok(target)
    }

    /// Zmienia ścieżkę pliku albo folderu, a potem wskazania w opisach.
    /// Po błędzie wszystko wraca na miejsce.
    fn relocate(&self, place: (&str, &str), (rel, full): (&str, &Path), target: &str) -> Result<()> {
        let notes = self.notes_under(place, rel)?;
        let target_full = self.resolve(target)?;
        fs::rename(full, &target_full)?;
        if let Err(e) = self.repoint(&notes, rel, target) {
            fs::rename(&target_full, full)?;
            return Err(e);
        }
        Ok(())
    }

    /// Opisy zaczynają wskazywać nową ścieżkę. Po błędzie wracają do starej.
    fn repoint(&self, notes: &[Object], rel: &str, target: &str) -> Result<()> {
        let set = |note: &Object, path: String| {
            let patch = ObjectPatch { fields: [("file".to_string(), Value::String(path))].into(), ..Default::default() };
            self.update_object(&note.path.to_string_lossy(), patch)
        };
        for (i, note) in notes.iter().enumerate() {
            let old = described(note).unwrap_or_default();
            let rest = old.strip_prefix(rel).unwrap_or_default();
            if let Err(e) = set(note, format!("{target}{rest}")) {
                for done in &notes[..i] {
                    let _ = set(done, described(done).unwrap_or_default().to_string());
                }
                return Err(e);
            }
        }
        Ok(())
    }

    /// Linki zawierają ścieżkę, więc po przeniesieniu przestałyby działać.
    fn check_unused(&self, rel: &str) -> Result<()> {
        let uses = self.file_uses(rel)?;
        if uses.is_empty() {
            return Ok(());
        }
        let titles: Vec<&str> = uses.iter().take(5).map(|u| u.title.as_str()).collect();
        Err(Error::InvalidInput(format!("po tej zmianie przestałyby działać linki w: {}", titles.join(", "))))
    }

    /// Pliki z załączników, których nic nie używa albo które mają opis.
    pub fn old_files(&self, project: &str, region: &str) -> Result<Vec<OldFile>> {
        check_segment(project)?;
        check_segment(region)?;
        let dir = format!("projects/{project}/regions/{region}/{ATTACHMENTS}");
        let files = list_dir(&dir, &self.root().join(&dir));
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let notes = self.list_objects(project, region, ObjectType::File)?;
        let sources = self.sources();
        Ok(files
            .into_iter()
            .map(|file| OldFile { used: !self.uses_in(&sources, &file.path).is_empty(), file })
            .filter(|old| !old.used || notes.iter().any(|n| described(n) == Some(&old.file.path)))
            .collect())
    }

    /// Przenosi plik z załączników do modułu razem z opisem. Używany plik
    /// zostaje na miejscu, a do modułu trafia jego kopia.
    pub fn import_file(&self, rel: &str) -> Result<String> {
        let (project, region, _) = file_region(rel)
            .filter(|r| r.2 == ATTACHMENTS)
            .ok_or_else(|| Error::InvalidPath(rel.to_string()))?;
        let full = self.region_file(rel)?;
        let (dir_rel, dir) = self.folder(project, region, "")?;
        fs::create_dir_all(&dir)?;
        let name = free_name(&dir, rel.rsplit('/').next().unwrap_or(rel));
        let target = format!("{dir_rel}/{name}");
        if self.file_uses(rel)?.is_empty() {
            self.relocate((project, region), (rel, &full), &target)?;
        } else {
            let notes = self.notes_under((project, region), rel)?;
            let copy = dir.join(&name);
            write_atomic(&copy, &fs::read(&full)?)?;
            if let Err(e) = self.repoint(&notes, rel, &target) {
                self.move_to_trash(&copy)?;
                return Err(e);
            }
        }
        Ok(target)
    }

    /// Pełna ścieżka istniejącego pliku z `documents/` albo `files/`.
    /// Dowiązanie, które prowadzi poza ten folder, jest odrzucane.
    pub fn region_file(&self, rel: &str) -> Result<PathBuf> {
        let invalid = || Error::InvalidPath(rel.to_string());
        let (project, region, top) = file_region(rel).ok_or_else(invalid)?;
        let full = self.resolve(rel)?;
        let root = fs::canonicalize(self.root())?;
        let dir = root.join(format!("projects/{project}/regions/{region}/{top}"));
        let is_file = fs::symlink_metadata(&full).is_ok_and(|m| m.is_file());
        if !is_file || !fs::canonicalize(&full)?.starts_with(&dir) {
            return Err(invalid());
        }
        Ok(full)
    }

    /// Plik, który można bezpiecznie otworzyć w domyślnym programie.
    pub fn openable_file(&self, rel: &str) -> Result<PathBuf> {
        let full = self.region_file(rel)?;
        if !OPENABLE.contains(&extension(&full).as_str()) {
            return Err(Error::InvalidInput("tego typu pliku nie można otworzyć z aplikacji".into()));
        }
        Ok(full)
    }

    /// Zapisuje plik tekstowy. `base` to treść, od której zaczęto edycję: gdy
    /// w pliku jest już inna, zwraca [`Error::Conflict`] i niczego nie zmienia.
    pub fn write_text_file(&self, rel: &str, content: &str, base: &str) -> Result<()> {
        let full = self.region_file(rel)?;
        if !TEXT_EXTENSIONS.contains(&extension(&full).as_str()) {
            return Err(Error::InvalidInput("ten plik nie jest plikiem tekstowym".into()));
        }
        if content.len() > MAX_TEXT {
            return Err(Error::InvalidInput("tekst jest za długi (limit to 2 MB)".into()));
        }
        for _ in 0..MAX_WRITE_ATTEMPTS {
            let current = fs::read(&full)?;
            if current == content.as_bytes() {
                return Ok(());
            }
            if current != base.as_bytes() {
                return Err(Error::Conflict("plik zmieniono w innym miejscu".into()));
            }
            if replace_if_unchanged(&full, &current, content.as_bytes())? {
                return Ok(());
            }
        }
        Err(Error::Conflict("plik ciągle zmienia się w innym programie".into()))
    }

    /// Zwraca obiekt z opisem pliku. Jeśli go nie ma, tworzy pusty.
    pub fn ensure_file_note(&self, rel: &str) -> Result<Object> {
        let (project, region, _) = file_region(rel).ok_or_else(|| Error::InvalidPath(rel.to_string()))?;
        if let Some(note) = self.file_notes(rel)?.into_iter().next() {
            return Ok(note);
        }
        self.region_file(rel)?;
        let title = rel.rsplit('/').next().unwrap_or(rel);
        let stem = title.rsplit_once('.').map_or(title, |(stem, _)| stem);
        // Losowa końcówka: opisy tego samego pliku utworzone na dwóch
        // urządzeniach offline nie dostaną tej samej nazwy.
        let id = new_id();
        let name = format!("{stem} {}", &id[id.len() - 6..]);
        let fields = [("file".to_string(), Value::String(rel.to_string()))].into();
        let new = ObjectPatch { title: Some(title.to_string()), fields, ..Default::default() };
        self.create_with(project, Some(region), ObjectType::File, Some(&name), new)
    }

    /// Obiekty z opisem pliku. Zwykle jest najwyżej jeden, a po pracy
    /// offline na dwóch urządzeniach może być ich więcej.
    fn file_notes(&self, rel: &str) -> Result<Vec<Object>> {
        let (project, region, _) = file_region(rel).ok_or_else(|| Error::InvalidPath(rel.to_string()))?;
        let mut notes = self.list_objects(project, region, ObjectType::File)?;
        notes.retain(|n| described(n) == Some(rel));
        Ok(notes)
    }

    /// Opisy pliku `rel` albo wszystkich plików z folderu `rel`.
    fn notes_under(&self, (project, region): (&str, &str), rel: &str) -> Result<Vec<Object>> {
        let mut notes = self.list_objects(project, region, ObjectType::File)?;
        notes.retain(|n| described(n).is_some_and(|path| is_under(path, rel)));
        Ok(notes)
    }

    /// Obiekty i tablice (ze wszystkich projektów), które używają pliku
    /// albo czegoś z folderu. Szukamy w zwykłym tekście, więc znajdą się
    /// też pliki z błędami.
    pub fn file_uses(&self, rel: &str) -> Result<Vec<FileUse>> {
        file_region(rel).ok_or_else(|| Error::InvalidPath(rel.to_string()))?;
        Ok(self.uses_in(&self.sources(), rel))
    }

    /// Ścieżki i treści (małymi literami) wszystkich obiektów i tablic.
    fn sources(&self) -> Vec<(String, String)> {
        ["projects", "inbox"]
            .iter()
            .flat_map(|top| visible_files(&self.root().join(top)))
            .filter(|full| matches!(extension(full).as_str(), "md" | "canvas"))
            .filter_map(|full| {
                let rel = full.strip_prefix(self.root()).ok()?.to_str()?.replace('\\', "/");
                Some((rel, fs::read_to_string(&full).ok()?.to_lowercase()))
            })
            .collect()
    }

    fn uses_in(&self, sources: &[(String, String)], rel: &str) -> Vec<FileUse> {
        let is_dir = self.resolve(rel).is_ok_and(|p| p.is_dir());
        let path = rel.to_lowercase();
        let name = path.rsplit('/').next().unwrap_or(&path);
        let wanted = match is_dir {
            // Link do samego folderu może nie mieć ukośnika na końcu.
            true => vec![format!("{path}/"), format!("[[{path}]]"), format!("[[{path}|")],
            // Obsidian może skrócić link do samej nazwy pliku.
            false => vec![path.clone(), format!("[[{name}]]"), format!("[[{name}|")],
        };
        let mut out: Vec<FileUse> = sources
            .iter()
            .filter(|(used_in, text)| !is_under(used_in, rel) && wanted.iter().any(|w| text.contains(w)))
            .filter_map(|(used_in, _)| {
                let title = match self.read_object(used_in) {
                    Ok(o) if described(&o).is_some_and(|path| is_under(path, rel)) => return None,
                    Ok(o) => o.meta.title,
                    Err(_) => Path::new(used_in).file_stem()?.to_string_lossy().into_owned(),
                };
                Some(FileUse { title, path: used_in.clone() })
            })
            .collect();
        out.sort_by(|a, b| a.path.cmp(&b.path));
        out
    }

    /// Przenosi do kosza plik i jego opis. Gdy pliku już nie ma, sam opis.
    pub fn delete_file(&self, rel: &str) -> Result<()> {
        let notes = self.file_notes(rel)?;
        if notes.is_empty() || self.resolve(rel)?.exists() {
            self.move_to_trash(&self.region_file(rel)?)?;
        }
        for note in notes {
            self.delete_object(&note.path.to_string_lossy())?;
        }
        Ok(())
    }
}

/// Projekt, region i folder główny ze ścieżki
/// `projects/<p>/regions/<r>/<documents|files>/…`.
pub(crate) fn file_region(rel: &str) -> Option<(&str, &str, &str)> {
    let parts: Vec<&str> = rel.split('/').collect();
    match parts.as_slice() {
        ["projects", project, "regions", region, top @ (DOCUMENTS | ATTACHMENTS), rest @ ..]
            if !rest.is_empty() && parts.iter().all(|p| check_segment(p).is_ok()) =>
        {
            Some((project, region, *top))
        }
        _ => None,
    }
}

/// Ścieżka pliku, który opisuje ten obiekt.
fn described(note: &Object) -> Option<&str> {
    match note.meta.object_type {
        ObjectType::File => note.meta.extra.get("file").and_then(Value::as_str),
        _ => None,
    }
}

/// Czy `path` to `rel` albo coś w folderze `rel`.
fn is_under(path: &str, rel: &str) -> bool {
    path.strip_prefix(rel).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Nazwa folderu, która działa też w Windows, synchronizacji i linkach.
fn folder_name(name: &str) -> Result<String> {
    let name = name.trim();
    let bad = |c: char| c.is_control() || r#"/\:*?"<>|#^[]"#.contains(c);
    let stem = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|p| {
            let rest = stem.strip_prefix(p).unwrap_or_default();
            rest.chars().count() == 1 && rest.contains(['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'])
        });
    let problem = if name.is_empty() {
        "podaj nazwę folderu"
    } else if name.chars().count() > MAX_FOLDER_NAME {
        "nazwa folderu jest za długa"
    } else if name.contains(bad) {
        r#"nazwa folderu nie może zawierać znaków / \ : * ? " < > | # ^ [ ]"#
    } else if name.starts_with('.') || name.ends_with('.') {
        "nazwa folderu nie może zaczynać się ani kończyć kropką"
    } else if reserved {
        "ta nazwa jest zarezerwowana w Windows"
    } else {
        return Ok(name.to_string());
    };
    Err(Error::InvalidInput(problem.into()))
}

/// Na macOS i Windows `Faktury` i `faktury` to ten sam folder. `current` to
/// obecna nazwa folderu, żeby dało się zmienić samą wielkość liter.
fn check_free(dir: &Path, name: &str, current: Option<&str>) -> Result<()> {
    let wanted = name.to_lowercase();
    for entry in fs::read_dir(dir)? {
        let found = entry?.file_name().to_string_lossy().into_owned();
        if found.to_lowercase() == wanted && Some(found.as_str()) != current {
            return Err(Error::InvalidInput(format!("„{found}” już istnieje w tym miejscu")));
        }
    }
    Ok(())
}

/// Nazwa pliku, w razie potrzeby z numerem, żeby niczego nie nadpisać.
fn free_name(dir: &Path, name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    let mut n = 1;
    let mut out = name.to_string();
    while fs::symlink_metadata(dir.join(&out)).is_ok() {
        n += 1;
        out = format!("{stem}-{n}{ext}");
    }
    out
}

fn list_dir(dir: &str, full_dir: &Path) -> Vec<FileInfo> {
    let mut out: Vec<FileInfo> = visible_files(full_dir)
        .filter_map(|path| {
            let name = path.strip_prefix(full_dir).ok()?.to_str()?.replace('\\', "/");
            let meta = fs::metadata(&path).ok()?;
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            Some(FileInfo {
                path: format!("{dir}/{name}"),
                name,
                size: meta.len(),
                modified: modified.map_or(0, |d| d.as_millis() as u64),
            })
        })
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Pliki i foldery, bez ukrytych. Nie wchodzi w dowiązania.
fn visible(dir: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    // Sam folder `dir` też nie może być dowiązaniem.
    let real = fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir());
    real.then(|| WalkDir::new(dir).follow_links(false)).into_iter().flat_map(|walk| {
        walk.into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|e| e.ok())
    })
}

/// Zwykłe pliki z folderu i podfolderów.
fn visible_files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    visible(dir).filter(|e| e.file_type().is_file()).map(|e| e.into_path())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> (PathBuf, Vault) {
        let dir = std::env::temp_dir().join(format!("titanium-files-{}", new_id()));
        let vault = Vault::init(&dir).unwrap();
        (dir, vault)
    }

    #[test]
    fn lists_only_visible_files_and_counts_them() {
        let (dir, vault) = vault();
        assert!(vault.list_files("e36", "silnik").unwrap().files.is_empty());
        vault.save_file("e36", "silnik", "", "Instrukcja.PDF", b"pdf").unwrap();
        let files = dir.join("projects/e36/regions/silnik/documents");
        fs::write(files.join(".DS_Store"), "x").unwrap();
        fs::create_dir(files.join("faktury")).unwrap();
        // Plik .md bez pól to zwykły dokument, a nie obiekt z błędem.
        fs::write(files.join("faktury/opis.md"), "Tekst").unwrap();

        let list = vault.list_files("e36", "silnik").unwrap();
        assert_eq!(list.folders, ["faktury"]);
        let list = list.files;
        let names: Vec<&str> = list.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["faktury/opis.md", "instrukcja.pdf"]);
        assert_eq!(list[1].size, 3);
        assert!(list[1].modified > 0);

        vault.create_object("e36", "silnik", ObjectType::Note, "Olej", None).unwrap();
        let summary = vault.summary().unwrap();
        assert!(summary.errors.is_empty(), "{:?}", summary.errors);
        assert_eq!(summary.projects[0].regions[0].counts[&ObjectType::File], 2);
        assert!(vault.list_files("..", "silnik").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_paths_outside_files() {
        let (dir, vault) = vault();
        let note = vault.create_object("e36", "silnik", ObjectType::Note, "Olej", None).unwrap();
        let exe = vault.save_file("e36", "silnik", "", "start.command", b"x").unwrap();
        let pdf = vault.save_file("e36", "silnik", "", "a.pdf", b"x").unwrap();
        assert!(vault.openable_file(&pdf).is_ok());
        assert!(vault.region_file(&exe).is_ok());
        assert!(vault.openable_file(&exe).is_err());
        for bad in [
            &*note.path.to_string_lossy(),
            "projects/e36/regions/silnik/documents",
            "projects/e36/regions/silnik/documents/../notes/olej.md",
            "projects/e36/regions/silnik/documents/.ukryty.pdf",
            "/etc/hosts",
        ] {
            assert!(vault.region_file(bad).is_err(), "{bad}");
            assert!(vault.delete_file(bad).is_err(), "{bad}");
            assert!(vault.ensure_file_note(bad).is_err(), "{bad}");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_symlinks() {
        use std::os::unix::fs::symlink;
        let (dir, vault) = vault();
        vault.save_file("e36", "silnik", "", "a.pdf", b"x").unwrap();
        let outside = std::env::temp_dir().join(format!("titanium-out-{}", new_id()));
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("tajne.txt"), "x").unwrap();
        let region = dir.join("projects/e36/regions");
        symlink(outside.join("tajne.txt"), region.join("silnik/documents/link.txt")).unwrap();
        symlink(&outside, region.join("silnik/documents/folder")).unwrap();
        fs::create_dir(region.join("hamulce")).unwrap();
        symlink(&outside, region.join("hamulce/documents")).unwrap();

        assert_eq!(vault.list_files("e36", "silnik").unwrap().files.len(), 1);
        assert!(vault.list_files("e36", "hamulce").is_err());
        for rel in ["silnik/documents/link.txt", "silnik/documents/folder/tajne.txt", "hamulce/documents/tajne.txt"] {
            let rel = format!("projects/e36/regions/{rel}");
            assert!(vault.region_file(&rel).is_err(), "{rel}");
            assert!(vault.write_text_file(&rel, "y", "x").is_err(), "{rel}");
            assert!(vault.delete_file(&rel).is_err(), "{rel}");
        }
        assert_eq!(fs::read_to_string(outside.join("tajne.txt")).unwrap(), "x");
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }

    #[test]
    fn text_is_saved_exactly_and_conflicts_are_detected() {
        let (dir, vault) = vault();
        let start = "\u{feff}jeden\r\ndwa";
        let rel = vault.save_file("e36", "silnik", "", "a.txt", start.as_bytes()).unwrap();
        let next = "\u{feff}jeden\r\ntrzy";
        vault.write_text_file(&rel, next, start).unwrap();
        assert_eq!(vault.read_attachment(&rel).unwrap(), next.as_bytes());

        let err = vault.write_text_file(&rel, "inne", start).unwrap_err();
        assert!(matches!(err, Error::Conflict(_)));
        assert_eq!(vault.read_attachment(&rel).unwrap(), next.as_bytes());
        // Ponowienie zapisu, który już się udał, nie jest konfliktem.
        vault.write_text_file(&rel, next, start).unwrap();

        let pdf = vault.save_file("e36", "silnik", "", "a.pdf", b"x").unwrap();
        assert!(vault.write_text_file(&pdf, "y", "x").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn note_is_created_once_and_trashed_with_the_file() {
        let (dir, vault) = vault();
        let rel = vault.save_file("e36", "silnik", "", "Turbo.jpg", b"jpg").unwrap();
        let other = vault.save_file("e36", "silnik", "", "Turbo.jpg", b"jpg").unwrap();
        let note = vault.ensure_file_note(&rel).unwrap();
        assert_eq!(vault.ensure_file_note(&rel).unwrap().meta.id, note.meta.id);
        assert_ne!(vault.ensure_file_note(&other).unwrap().meta.id, note.meta.id);
        assert_eq!(note.meta.title, "turbo.jpg");
        assert!(note.path.to_string_lossy().contains("/file-notes/turbo-"));

        // Opis pliku nie jest "użyciem", a link w notatce i karta na tablicy już tak.
        assert!(vault.file_uses(&rel).unwrap().is_empty());
        let user = vault.create_object("e36", "hamulce", ObjectType::Note, "Montaż", None).unwrap();
        let patch = ObjectPatch { body: Some(format!("![[{rel}]]\n")), ..Default::default() };
        vault.update_object(&user.path.to_string_lossy(), patch).unwrap();
        let board = format!(r#"{{"nodes":[{{"id":"a","type":"file","file":"{rel}"}}],"edges":[]}}"#);
        vault.create_canvas_with("e36", "silnik", "Plan", &board).unwrap();
        let titles: Vec<String> = vault.file_uses(&rel).unwrap().into_iter().map(|u| u.title).collect();
        assert_eq!(titles, ["Montaż", "Plan"]);
        assert!(vault.file_uses(&other).unwrap().is_empty());

        vault.delete_file(&rel).unwrap();
        assert!(!dir.join(&rel).exists());
        assert!(!dir.join(&note.path).exists());
        assert!(dir.join(&other).exists());
        assert_eq!(vault.trash_info().unwrap().items, 2);

        // Plik zniknął poza aplikacją: można usunąć sam opis.
        fs::remove_file(dir.join(&other)).unwrap();
        vault.delete_file(&other).unwrap();
        assert!(vault.list_objects("e36", "silnik", ObjectType::File).unwrap().is_empty());
        assert!(vault.delete_file(&other).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Dodaje notatkę z osadzonym plikiem.
    fn embed(vault: &Vault, rel: &str) {
        let body = Some(format!("![[{rel}]]\n"));
        let patch = ObjectPatch { title: Some("Montaż".into()), body, ..Default::default() };
        vault.create_with("e36", Some("silnik"), ObjectType::Note, None, patch).unwrap();
    }

    fn note_file(vault: &Vault, note: &Object) -> String {
        let note = vault.read_object(&note.path.to_string_lossy()).unwrap();
        described(&note).unwrap().to_string()
    }

    #[test]
    fn attachments_stay_out_and_old_files_can_be_imported() {
        let (dir, vault) = vault();
        let photo = vault.save_attachment("e36", "silnik", "z notatki.jpg", b"foto").unwrap();
        let marked = vault.save_attachment("e36", "silnik", "opisane.jpg", b"foto-2").unwrap();
        let manual = vault.save_attachment("e36", "silnik", "Instrukcja.pdf", b"pdf").unwrap();
        embed(&vault, &photo);
        embed(&vault, &marked);
        let marked_note = vault.ensure_file_note(&marked).unwrap();
        let manual_note = vault.ensure_file_note(&manual).unwrap();

        assert!(vault.list_files("e36", "silnik").unwrap().files.is_empty());
        assert!(!vault.summary().unwrap().projects[0].regions[0].counts.contains_key(&ObjectType::File));
        // Zdjęcie z notatki, którego nikt nie opisał, nie jest do przeniesienia.
        let old = vault.old_files("e36", "silnik").unwrap();
        let found: Vec<(&str, bool)> = old.iter().map(|o| (o.file.name.as_str(), o.used)).collect();
        assert_eq!(found, [("instrukcja.pdf", false), ("opisane.jpg", true)]);

        vault.save_file("e36", "silnik", "", "instrukcja.pdf", b"inny").unwrap();
        let moved = vault.import_file(&manual).unwrap();
        let copied = vault.import_file(&marked).unwrap();
        assert!(moved.ends_with("/documents/instrukcja-2.pdf") && !dir.join(&manual).exists());
        assert_eq!(vault.read_attachment(&moved).unwrap(), b"pdf");
        // Link w notatce nadal działa, a znaczniki należą już do kopii.
        assert_eq!(vault.read_attachment(&marked).unwrap(), b"foto-2");
        assert_eq!(vault.read_attachment(&copied).unwrap(), b"foto-2");
        assert_eq!(note_file(&vault, &manual_note), moved);
        assert_eq!(note_file(&vault, &marked_note), copied);
        assert!(vault.old_files("e36", "silnik").unwrap().is_empty());
        assert!(vault.import_file(&moved).is_err());
        assert!(vault.move_file(&photo, "").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folders_keep_descriptions_and_never_overwrite() {
        let (dir, vault) = vault();
        assert_eq!(vault.create_folder("e36", "silnik", "", " Faktury ").unwrap(), "Faktury");
        assert_eq!(vault.create_folder("e36", "silnik", "Faktury", "2026").unwrap(), "Faktury/2026");
        for bad in ["faktury", "", "..", ".ukryty", "a/b", "a:b", "kropka.", "con", "LPT1.x", "a[b"] {
            assert!(vault.create_folder("e36", "silnik", "", bad).is_err(), "{bad}");
        }
        for bad in ["..", "../..", "brak", ".ukryty", "/", "Faktury/"] {
            assert!(vault.create_folder("e36", "silnik", bad, "x").is_err(), "{bad}");
            assert!(vault.delete_folder("e36", "silnik", bad).is_err(), "{bad}");
        }
        assert!(vault.delete_folder("e36", "silnik", "").is_err());

        let rel = vault.save_file("e36", "silnik", "", "a.jpg", b"1").unwrap();
        let other = vault.save_file("e36", "silnik", "Faktury/2026", "a.jpg", b"2").unwrap();
        let note = vault.ensure_file_note(&rel).unwrap();
        assert!(vault.move_file(&rel, "brak").is_err());
        let moved = vault.move_file(&rel, "Faktury/2026").unwrap();
        assert!(moved.ends_with("/documents/Faktury/2026/a-2.jpg"));
        assert_eq!(vault.read_attachment(&other).unwrap(), b"2");
        assert_eq!(note_file(&vault, &note), moved);
        assert_eq!(vault.move_file(&moved, "Faktury/2026").unwrap(), moved);

        // Zmiana samej wielkości liter też działa.
        assert_eq!(vault.rename_folder("e36", "silnik", "Faktury", "FAKTURY").unwrap(), "FAKTURY");
        vault.create_folder("e36", "silnik", "", "Inne").unwrap();
        assert!(vault.rename_folder("e36", "silnik", "FAKTURY", "inne").is_err());
        assert_eq!(vault.rename_folder("e36", "silnik", "FAKTURY", "Koszty").unwrap(), "Koszty");
        let moved = moved.replace("Faktury", "Koszty");
        assert_eq!(note_file(&vault, &note), moved);
        assert_eq!(vault.read_attachment(&moved).unwrap(), b"1");

        // Przeniesienie zepsułoby link, więc nic się nie zmienia.
        embed(&vault, &moved);
        assert!(vault.move_file(&moved, "").is_err());
        assert!(vault.rename_folder("e36", "silnik", "Koszty", "Nowe").is_err());
        assert_eq!(vault.rename_folder("e36", "silnik", "Inne", "Koszty 2").unwrap(), "Koszty 2");
        assert!(dir.join(&moved).exists());
        let folder = "projects/e36/regions/silnik/documents/Koszty";
        assert_eq!(vault.file_uses(folder).unwrap().len(), 1);
        // Link do samego folderu też blokuje zmianę nazwy, także bez ukośnika.
        for (name, end) in [("A", "/|A"), ("B", ""), ("C", "|C")] {
            vault.create_folder("e36", "silnik", "", name).unwrap();
            let link = format!("projects/e36/regions/silnik/documents/{name}{end}");
            embed(&vault, &link);
            assert!(vault.rename_folder("e36", "silnik", name, "Nowe").is_err(), "{link}");
            vault.delete_folder("e36", "silnik", name).unwrap();
        }

        vault.delete_folder("e36", "silnik", "Koszty").unwrap();
        let list = vault.list_files("e36", "silnik").unwrap();
        assert!(list.files.is_empty());
        assert_eq!(list.folders, ["Koszty 2"]);
        assert!(!dir.join(&note.path).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn folders_do_not_follow_symlinks() {
        let (dir, vault) = vault();
        let outside = std::env::temp_dir().join(format!("titanium-out-{}", new_id()));
        fs::create_dir_all(outside.join("w")).unwrap();
        let rel = vault.save_file("e36", "silnik", "", "a.txt", b"1").unwrap();
        std::os::unix::fs::symlink(&outside, dir.join("projects/e36/regions/silnik/documents/link")).unwrap();
        for folder in ["link", "link/w"] {
            assert!(vault.save_file("e36", "silnik", folder, "x.txt", b"x").is_err());
            assert!(vault.create_folder("e36", "silnik", folder, "x").is_err());
            assert!(vault.rename_folder("e36", "silnik", folder, "x").is_err());
            assert!(vault.delete_folder("e36", "silnik", folder).is_err());
            assert!(vault.move_file(&rel, folder).is_err());
        }
        assert!(vault.list_files("e36", "silnik").unwrap().folders.is_empty());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
        fs::remove_dir_all(&outside).unwrap();
    }
}
