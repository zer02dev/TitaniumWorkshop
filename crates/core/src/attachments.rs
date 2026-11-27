//! Załączniki (zdjęcia, PDF-y): zwykłe pliki w `regions/<region>/files/`.
//!
//! W treści obiektów są osadzane składnią Obsidiana ze ścieżką względem
//! vaulta, np. `![[projects/e36/regions/silnik/files/montaz-turbo.jpg]]`.

use crate::error::{Error, Result};
use crate::store::slugify;
use crate::vault::Vault;
use std::fs;
use std::path::Path;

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
        fs::create_dir_all(&dir)?;

        let (stem, ext) = split_name(file_name);
        let base = match slugify(stem).as_str() {
            "bez-tytulu" => "plik".to_string(),
            s => s.to_string(),
        };
        let name = unique_name(&dir, &base, &ext);
        let full = dir.join(&name);
        let tmp = dir.join(format!(".{name}.tmp"));
        fs::write(&tmp, bytes)?;
        fs::rename(&tmp, &full)?;
        Ok(format!("{dir_rel}/{name}"))
    }

    /// Czyta plik z vaulta (np. zdjęcie do wyświetlenia).
    pub fn read_attachment(&self, rel: &str) -> Result<Vec<u8>> {
        let full = self.resolve(rel)?;
        if !full.is_file() {
            return Err(Error::InvalidPath(rel.to_string()));
        }
        Ok(fs::read(full)?)
    }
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
}
