//! Załączniki (zdjęcia, PDF-y): zwykłe pliki w `regions/<region>/files/`.
//! Moduł Pliki ma własny folder `documents/` (zob. [`crate::files`]).
//!
//! W treści obiektów są osadzane składnią Obsidiana ze ścieżką względem
//! vaulta, np. `![[projects/e36/regions/silnik/files/montaz-turbo.jpg]]`.

use crate::error::{Error, Result};
use crate::files::{file_region, ATTACHMENTS};
use crate::fsutil::write_atomic;
use crate::store::slugify;
use crate::vault::Vault;
use std::fs;
use std::path::Path;
use walkdir::WalkDir;

/// Większe pliki w konfliktach to zdjęcia i dokumenty, a nie notatki.
const MAX_CONFLICT_TEXT: u64 = 5 * 1024 * 1024;

impl Vault {
    /// Zapisuje plik w folderze `files/` regionu i zwraca jego ścieżkę
    /// względem vaulta. Nazwa jest oczyszczana i, gdy trzeba, numerowana.
    pub fn save_attachment(
        &self,
        project: &str,
        region: &str,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<String> {
        let dir_rel = format!("projects/{project}/regions/{region}/files");
        // resolve() pilnuje, żeby projekt i region nie wyszły poza vault.
        let dir = self.resolve(&dir_rel)?;
        if project.starts_with('.') || region.starts_with('.') {
            return Err(Error::InvalidPath(dir_rel));
        }
        Ok(format!("{dir_rel}/{}", save_in(&dir, file_name, bytes)?))
    }

    /// Czyta plik z vaulta (np. zdjęcie do wyświetlenia).
    pub fn read_attachment(&self, rel: &str) -> Result<Vec<u8>> {
        let full = self.resolve(rel)?;
        if !full.is_file() {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        Ok(fs::read(full)?)
    }

    /// Przenosi do kosza obiekt albo tablicę, a razem z nimi załączniki,
    /// których nic innego nie używa. `drafts` to niezapisane zmiany z aplikacji:
    /// załączniki, o których w nich mowa, też zostają.
    pub fn delete_with_attachments(&self, rel: &str, drafts: &str) -> Result<()> {
        let unused = self.unused_after(rel, drafts).unwrap_or_default();
        if rel.ends_with(".canvas") {
            self.delete_canvas(rel)?;
        } else {
            self.delete_object(rel)?;
        }
        for path in unused {
            // Notatka jest już w koszu. Załącznik, którego nie da się
            // przenieść, po prostu zostaje na miejscu.
            let _ = self.region_file(&path).and_then(|full| self.move_to_trash(&full));
        }
        Ok(())
    }

    /// Załączniki używane tylko przez `rel`. `None`, gdy nie da się sprawdzić
    /// wszystkich plików: wtedy żaden załącznik nie może trafić do kosza.
    fn unused_after(&self, rel: &str, drafts: &str) -> Option<Vec<String>> {
        let text = fs::read_to_string(self.resolve(rel).ok()?).ok()?;
        let mut found = embedded(&text);
        if rel.ends_with(".canvas") {
            found.extend(board_files(&text));
        }
        found.sort();
        found.dedup();
        // Tylko załączniki z tego samego regionu, o nazwach nadanych przez aplikację.
        found.retain(|path| {
            file_region(path).is_some_and(|(project, region, top)| {
                top == ATTACHMENTS && rel.starts_with(&format!("projects/{project}/regions/{region}/"))
            }) && path.chars().all(|c| c.is_ascii_alphanumeric() || "/-_.".contains(c))
                && self.region_file(path).is_ok()
        });
        if found.is_empty() {
            return Some(found);
        }
        let mut texts = self.other_texts(rel)?;
        texts.push(drafts.to_lowercase());
        found.retain(|path| !texts.iter().any(|text| mentions(text, &path.to_lowercase())));
        Some(found)
    }

    /// Treść (małymi literami) wszystkich notatek i tablic oprócz `rel`, także
    /// spoza `projects/` i z nierozwiązanych konfliktów. `None`, gdy któregoś
    /// pliku nie da się odczytać albo nie jest pobrany z iCloud.
    fn other_texts(&self, rel: &str) -> Option<Vec<String>> {
        let own = self.resolve(rel).ok()?;
        let conflicts = self.root().join(".titanium/conflicts");
        let mut out = Vec::new();
        for (start, in_conflicts) in [(self.root(), false), (conflicts.as_path(), true)] {
            if !start.exists() {
                continue;
            }
            let walk = WalkDir::new(start).into_iter().filter_entry(|e| {
                e.depth() == 0 || e.file_type().is_file() || !e.file_name().to_string_lossy().starts_with('.')
            });
            for entry in walk {
                let entry = entry.ok()?;
                let name = entry.file_name().to_string_lossy().to_lowercase();
                let path = entry.path();
                if !entry.file_type().is_file() || path == own {
                    continue;
                }
                // Plik, którego nie ma na tym komputerze: `.nazwa.md.icloud`.
                let wanted = match name.strip_prefix('.') {
                    Some(hidden) => hidden.strip_suffix(".icloud").map(|real| (real, true)),
                    None => Some((name.as_str(), false)),
                };
                let Some((real, missing)) = wanted else { continue };
                if !in_conflicts && !real.ends_with(".md") && !real.ends_with(".canvas") {
                    continue;
                }
                if missing {
                    return None;
                }
                if in_conflicts && entry.metadata().ok()?.len() > MAX_CONFLICT_TEXT {
                    continue;
                }
                out.push(String::from_utf8_lossy(&fs::read(path).ok()?).to_lowercase());
            }
        }
        Some(out)
    }
}

/// Ścieżki osadzone albo podlinkowane w tekście: `![[ścieżka]]`, `![[ścieżka|300]]`
/// i `[[ścieżka]]` (np. zdjęcie główne miejsca w polu `photo`). Linki do obiektów
/// odpadają później, bo nie leżą w `files/`.
fn embedded(text: &str) -> Vec<String> {
    text.split("[[")
        .skip(1)
        .filter_map(|rest| rest.split_once("]]"))
        .filter_map(|(inner, _)| inner.split('|').next())
        .map(|path| path.trim().to_string())
        .collect()
}

/// Pliki na kartach tablicy.
fn board_files(text: &str) -> Vec<String> {
    let board: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    let nodes = board["nodes"].as_array().into_iter().flatten();
    nodes.filter_map(|n| n["file"].as_str()).map(str::to_string).collect()
}

/// Czy w tekście jest mowa o pliku `path` (oba małymi literami). Liczy się też
/// sama nazwa i skrócona ścieżka, bo tak zapisuje linki np. Obsidian. Pomijamy
/// tylko pełne ścieżki innych plików i dłuższe nazwy z taką samą końcówką.
fn mentions(text: &str, path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    text.match_indices(name).any(|(at, _)| {
        let before = &text[..at];
        let start = before
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace() || r#"[]()<>"'|=,`"#.contains(*c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        let prefix = &before[start..];
        let longer_name = prefix.ends_with(|c: char| c.is_alphanumeric() || "-_.".contains(c));
        if longer_name && !prefix.ends_with("%2f") {
            return false;
        }
        let full = format!("{prefix}{name}");
        full == path || file_region(&full).is_none()
    })
}

/// Zapisuje nowy plik w folderze i zwraca jego nazwę. Niczego nie nadpisuje.
pub(crate) fn save_in(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<String> {
    fs::create_dir_all(dir)?;
    let (stem, ext) = split_name(file_name);
    let base = match slugify(stem).as_str() {
        "bez-tytulu" => "plik".to_string(),
        s => s.to_string(),
    };
    let name = unique_name(dir, &base, &ext);
    write_atomic(&dir.join(&name), bytes)?;
    Ok(name)
}

/// "Zdjęcie Turbo.JPG" → ("Zdjęcie Turbo", "jpg"). Dziwne rozszerzenia → "bin".
fn split_name(name: &str) -> (&str, String) {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && !ext.is_empty()
                && ext.len() <= 8
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            (stem, ext.to_ascii_lowercase())
        }
        _ => (name, "bin".to_string()),
    }
}

fn unique_name(dir: &Path, base: &str, ext: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}-{n}.{ext}")
        };
        if !dir.join(&name).exists() {
            return name;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::new_id;

    #[test]
    fn split_name_cases() {
        assert_eq!(split_name("Zdjęcie Turbo.JPG"), ("Zdjęcie Turbo", "jpg".into()));
        assert_eq!(split_name("../../etc/passwd"), ("passwd", "bin".into()));
        assert_eq!(split_name("archiwum.tar.gz"), ("archiwum.tar", "gz".into()));
        assert_eq!(split_name(".ukryty"), (".ukryty", "bin".into()));
        assert_eq!(split_name("dziwne.r@r"), ("dziwne.r@r", "bin".into()));
    }

    #[test]
    fn save_and_read_attachments() {
        let dir = std::env::temp_dir().join(format!("titanium-att-{}", new_id()));
        let vault = Vault::init(&dir).unwrap();

        let a = vault
            .save_attachment("e36", "silnik", "Montaż turbo.JPG", b"jpeg-1")
            .unwrap();
        let b = vault
            .save_attachment("e36", "silnik", "Montaż turbo.jpg", b"jpeg-2")
            .unwrap();
        assert_eq!(a, "projects/e36/regions/silnik/files/montaz-turbo.jpg");
        assert_eq!(b, "projects/e36/regions/silnik/files/montaz-turbo-2.jpg");
        assert_eq!(vault.read_attachment(&a).unwrap(), b"jpeg-1");
        assert_eq!(vault.read_attachment(&b).unwrap(), b"jpeg-2");

        // Ścieżki poza vaultem i nieistniejące pliki są odrzucane.
        assert!(vault.read_attachment("../x.jpg").is_err());
        assert!(vault.read_attachment("projects/e36/brak.jpg").is_err());
        assert!(vault.save_attachment("..", "silnik", "x.jpg", b"x").is_err());
        assert!(vault.save_attachment("e36", ".titanium", "x.jpg", b"x").is_err());

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_mentions_of_the_same_file_only() {
        let path = "projects/e36/regions/silnik/files/image.png";
        for text in [
            "![[projects/e36/regions/silnik/files/image.png]]",
            "![[image.png|300]]",
            "[zdjęcie](../files/image.png)",
            "silnik%2ffiles%2fimage.png",
            r#"{"file":"projects\/e36\/regions\/silnik\/files\/image.png"}"#,
        ] {
            assert!(mentions(text, path), "{text}");
        }
        for text in [
            "![[projects/e36/regions/hamulce/files/image.png]]",
            "![[projects/e36/regions/silnik/files/my-image.png]]",
            "![[projects/e36/regions/silnik/files/image-2.png]]",
            "żółty tekst",
        ] {
            assert!(!mentions(text, path), "{text}");
        }
    }

    #[test]
    fn deleting_a_note_trashes_only_its_unused_attachments() {
        use crate::model::{ObjectPatch, ObjectType};
        let dir = std::env::temp_dir().join(format!("titanium-clean-{}", new_id()));
        let vault = Vault::init(&dir).unwrap();
        let save = |region: &str, name: &str| vault.save_attachment("e36", region, name, b"foto").unwrap();
        let note = |title: &str, files: &[&String]| {
            let body: String = files.iter().map(|f| format!("![[{f}|300]]\n")).collect();
            let patch = ObjectPatch { title: Some(title.into()), body: Some(body), ..Default::default() };
            let note = vault.create_with("e36", Some("silnik"), ObjectType::Note, None, patch).unwrap();
            note.path.to_string_lossy().into_owned()
        };
        let exists = |rel: &String| dir.join(rel).exists();

        let own = save("silnik", "image.png");
        let shared = save("silnik", "wspolne.png");
        let board = save("silnik", "tablica.png");
        let described = save("silnik", "opisane.png");
        let draft = save("silnik", "szkic.png");
        let conflict = save("silnik", "konflikt.png");
        let other_region = save("hamulce", "image.png");
        let document = vault.save_file("e36", "silnik", "", "plik.png", b"foto").unwrap();
        let all = [&own, &shared, &board, &described, &draft, &conflict, &other_region, &document];
        let first = note("Pierwsza", &all);
        let second = note("Druga", &[&shared, &other_region]);
        vault.ensure_file_note(&described).unwrap();
        let text = format!(r#"{{"nodes":[{{"id":"a","type":"file","file":"{board}"}}],"edges":[]}}"#);
        let canvas = vault.create_canvas_with("e36", "silnik", "Plan", &text).unwrap();
        fs::create_dir_all(dir.join(".titanium/conflicts/x")).unwrap();
        fs::write(dir.join(".titanium/conflicts/x/wersja"), format!("![[{conflict}]]")).unwrap();

        vault.delete_with_attachments(&first, &format!("![[{draft}]]")).unwrap();
        assert!(!exists(&first) && !exists(&own));
        assert!(all[1..].iter().all(|f| exists(f)));
        assert_eq!(vault.trash_info().unwrap().items, 2);

        // Ostatnia notatka i tablica zabierają swoje zdjęcia.
        vault.delete_with_attachments(&second, "").unwrap();
        assert!(!exists(&shared) && exists(&other_region));
        vault.delete_with_attachments(&canvas.path, "").unwrap();
        assert!(!exists(&canvas.path) && !exists(&board));

        // Gdy nie wszystko da się sprawdzić, zdjęcie zostaje.
        let kept = save("silnik", "zostaje.png");
        let third = note("Trzecia", &[&kept]);
        fs::write(dir.join("projects/e36/regions/silnik/notes/.inna.md.icloud"), "").unwrap();
        vault.delete_with_attachments(&third, "").unwrap();
        assert!(!exists(&third) && exists(&kept));
        assert!(vault.delete_with_attachments(&third, "").is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}
