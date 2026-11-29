//! Treści plików na dysku z danymi.
//!
//! ```text
//! <dane>/.server/instance            identyfikator, taki sam jak w bazie
//! <dane>/.server/db-export/server.db ostatni eksport bazy
//! <dane>/<vault>/blobs/ab/<sha256>   treści wszystkich wersji
//! <dane>/<vault>/uploads/            trwające wysyłki
//! <dane>/<vault>/files/              czytelna kopia (zob. `mirror`)
//! ```

use crate::db::{Content, Db};
use crate::error::{Error, Result};
use futures_util::{Stream, StreamExt};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use titanium_sync::api::{DiskSpace, ErrorCode};
use titanium_sync::hash::Hasher;
use titanium_sync::path::VAULT_TOML;
use titanium_sync::protocol::{Blob, Op};
use titanium_sync::Hash;
use tokio::io::AsyncWriteExt;
use ulid::Ulid;

/// Tyle najwyżej czekamy na kolejny fragment wysyłanego pliku.
const CHUNK_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct Storage {
    pub data: PathBuf,
    pub max_blob: u64,
    /// Tyle miejsca zawsze zostawiamy wolne.
    pub reserve: u64,
}

impl Storage {
    /// Sprawdza, czy to właściwy dysk z danymi dla tej bazy.
    ///
    /// Chroni przed zapisem w pustym folderze, gdy dysk nie jest
    /// podłączony, i przed cichym startem z nową bazą po utracie starej.
    pub fn check_instance(&self, db: &Db) -> Result<()> {
        let id = db.meta("server_id")?.ok_or_else(|| Error::Internal("baza nie ma identyfikatora".into()))?;
        let marker = self.instance_marker();
        match fs::read_to_string(&marker) {
            Ok(found) if found.trim() == id => {}
            Ok(_) => return Err(Error::Internal("dane na dysku należą do innej bazy serwera".into())),
            Err(e) if e.kind() == ErrorKind::NotFound && db.meta("initialized")?.is_none() => {
                if !self.data.is_dir() {
                    return Err(Error::Internal("folder z danymi nie istnieje".into()));
                }
                create_dirs(&self.data, Path::new(".server"))?;
                titanium_core::fsutil::write_atomic(&marker, id.as_bytes())?;
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(Error::Internal(
                    "na dysku z danymi brakuje pliku .server/instance: czy dysk jest podłączony?".into(),
                ))
            }
            Err(e) => return Err(e.into()),
        }
        if db.meta("initialized")?.is_none() {
            db.set_meta("initialized", "1")?;
        }
        Ok(())
    }

    pub fn instance_marker(&self) -> PathBuf {
        self.data.join(".server/instance")
    }

    pub fn export_dir(&self) -> PathBuf {
        self.data.join(".server/db-export")
    }

    pub fn vault_dir(&self, vault: &str) -> PathBuf {
        self.data.join(vault)
    }

    pub fn blob_path(&self, vault: &str, hash: &Hash) -> PathBuf {
        self.data.join(blob_dir(vault, hash)).join(hash.as_str())
    }

    /// Usuwa niedokończone wysyłki z poprzedniego uruchomienia.
    pub fn clean_uploads(&self, vault: &str) -> Result<()> {
        match fs::remove_dir_all(self.vault_dir(vault).join("uploads")) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }

    pub fn has(&self, vault: &str, blob: &Blob) -> Result<bool> {
        match fs::symlink_metadata(self.blob_path(vault, &blob.hash)) {
            Ok(meta) => Ok(meta.is_file() && meta.len() == blob.size),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Sprawdza, czy treść operacji jest trwale zapisana i dozwolona.
    ///
    /// Nazwy utrwalamy tutaj, a nie po wysłaniu: treść mogło przed chwilą
    /// zapisać inne urządzenie albo serwer tuż przed awarią. `synced` to
    /// foldery utrwalone już w tym żądaniu.
    pub fn check_op(&self, vault: &str, op: &Op, synced: &RefCell<BTreeSet<PathBuf>>) -> Result<Content> {
        let Some(blob) = &op.blob else {
            return Ok(Content::Ready);
        };
        if blob.size > self.max_blob {
            return Ok(Content::Rejected(self.too_large()));
        }
        if !self.has(vault, blob)? {
            return Ok(Content::Missing);
        }
        if op.path.as_str() == VAULT_TOML {
            let content = if blob.size <= 1024 * 1024 { fs::read(self.blob_path(vault, &blob.hash))? } else { Vec::new() };
            if titanium_sync::vault_id(&content).as_deref() != Some(vault) {
                return Ok(Content::Rejected("to są ustawienia innego vaulta albo uszkodzony plik".into()));
            }
        }
        let path = self.blob_path(vault, &blob.hash);
        for dir in path.ancestors().skip(1).take_while(|d| d.starts_with(&self.data)) {
            if synced.borrow_mut().insert(dir.to_path_buf()) {
                sync_dir(dir)?;
            }
        }
        Ok(Content::Ready)
    }

    fn too_large(&self) -> String {
        format!("plik jest większy niż {} MB", self.max_blob / 1024 / 1024)
    }

    /// Czy po zapisaniu `size` bajtów zostanie wymagana rezerwa. Gdy nie
    /// wiadomo, ile jest miejsca, nie przyjmujemy nowych treści.
    pub fn check_space(&self, size: u64) -> Result<()> {
        match disk_space(&self.data) {
            Some(space) if space.free >= self.reserve.saturating_add(size) => Ok(()),
            _ => Err(Error::no_space()),
        }
    }

    /// Przyjmuje treść strumieniowo. Pod właściwą nazwą pojawia się dopiero
    /// sprawdzona i trwale zapisana, a samą nazwę utrwala [`Self::check_op`].
    pub async fn put<B, E>(
        &self,
        vault: &str,
        blob: &Blob,
        body: impl Stream<Item = std::result::Result<B, E>>,
    ) -> Result<()>
    where
        B: AsRef<[u8]>,
        E: std::fmt::Display,
    {
        if blob.size > self.max_blob {
            return Err(Error::api(ErrorCode::BlobRejected, self.too_large()));
        }
        self.check_space(blob.size)?;
        let mismatch = || Error::api(ErrorCode::BlobMismatch, "treść nie zgadza się ze skrótem");

        let uploads = create_dirs(&self.data, &Path::new(vault).join("uploads"))?;
        let upload = Upload(uploads.join(Ulid::new().to_string()));
        let mut file = tokio::fs::File::create_new(&upload.0).await?;
        let mut hasher = Hasher::new();
        let mut size = 0u64;
        let mut body = std::pin::pin!(body);
        loop {
            let next = tokio::time::timeout(CHUNK_TIMEOUT, body.next())
                .await
                .map_err(|_| Error::bad("przerwano wysyłanie: zbyt długa cisza"))?;
            let Some(chunk) = next else { break };
            let chunk = chunk.map_err(|e| Error::bad(format!("przerwano wysyłanie: {e}")))?;
            let chunk = chunk.as_ref();
            size += chunk.len() as u64;
            if size > blob.size {
                return Err(mismatch());
            }
            hasher.update(chunk);
            file.write_all(chunk).await?;
        }
        if size != blob.size || hasher.finish() != blob.hash {
            return Err(mismatch());
        }
        file.flush().await?;
        file.sync_all().await?;
        drop(file);

        let (data, dir, name) = (self.data.clone(), blob_dir(vault, &blob.hash), blob.hash.to_string());
        blocking(move || {
            let dir = create_dirs(&data, &dir)?;
            Ok(fs::rename(&upload.0, dir.join(name))?)
        })
        .await
    }
}

fn blob_dir(vault: &str, hash: &Hash) -> PathBuf {
    Path::new(vault).join("blobs").join(&hash.as_str()[..2])
}

/// Plik wysyłki. Znika, jeśli nie stał się treścią (także po rozłączeniu).
struct Upload(PathBuf);

impl Drop for Upload {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Uruchamia kod, który czeka na dysk, poza wątkami obsługującymi sieć.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| Error::Internal(format!("zadanie: {e}")))?
}

/// Utrwala nazwy w folderze. W odróżnieniu od aplikacji błąd przerywa
/// zapis, bo serwer zaraz potwierdzi go klientowi.
pub fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

/// Tworzy brakujące foldery w `root` (który musi istnieć) i je utrwala.
pub fn create_dirs(root: &Path, rel: &Path) -> io::Result<PathBuf> {
    let mut dir = root.to_path_buf();
    for part in rel.components() {
        let parent = dir.clone();
        dir.push(part);
        match fs::create_dir(&dir) {
            Ok(()) => sync_dir(&parent)?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists && dir.is_dir() => {}
            Err(e) => return Err(e),
        }
    }
    Ok(dir)
}

/// Kopiuje plik trwale. Cel nie może istnieć.
pub fn copy_durable(source: &mut dyn io::Read, target: &Path) -> io::Result<()> {
    let mut out = File::create_new(target)?;
    io::copy(source, &mut out)?;
    out.flush()?;
    out.sync_all()?;
    target.parent().map_or(Ok(()), sync_dir)
}

pub fn disk_space(path: &Path) -> Option<DiskSpace> {
    let stat = rustix::fs::statvfs(path).ok()?;
    Some(DiskSpace {
        free: stat.f_bavail.checked_mul(stat.f_frsize)?,
        total: stat.f_blocks.checked_mul(stat.f_frsize)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::TestDb;
    use futures_util::stream;

    fn storage(t: &TestDb) -> Storage {
        let data = t.dir.join("data");
        fs::create_dir_all(&data).unwrap();
        Storage { data, max_blob: 100, reserve: 0 }
    }

    fn blob(content: &str) -> Blob {
        Blob { hash: Hash::of(content.as_bytes()), size: content.len() as u64 }
    }

    async fn put(s: &Storage, blob: &Blob, chunks: &[&'static str]) -> Result<()> {
        s.put("V1", blob, stream::iter(chunks.iter().map(|c| Ok::<_, String>(*c)))).await
    }

    #[tokio::test]
    async fn stores_only_verified_content() {
        let t = TestDb::new();
        let s = storage(&t);
        let b = blob("abcdef");
        for bad in [&["abc", "deX"][..], &["abc"], &["abcdef", "g"], &[]] {
            assert_eq!(put(&s, &b, bad).await.unwrap_err().code(), ErrorCode::BlobMismatch);
        }
        assert!(!s.has("V1", &b).unwrap());
        let broken = stream::iter([Ok("abc"), Err("rozłączono")]);
        assert!(s.put("V1", &b, broken).await.is_err());

        put(&s, &b, &["abc", "def"]).await.unwrap();
        put(&s, &b, &["abcdef"]).await.unwrap();
        assert!(s.has("V1", &b).unwrap() && !s.has("V2", &b).unwrap());
        // Ten sam skrót z innym rozmiarem to nie jest ta treść.
        assert!(!s.has("V1", &Blob { size: 5, ..b.clone() }).unwrap());
        put(&s, &blob(""), &[]).await.unwrap();
        assert_eq!(fs::read_dir(t.dir.join("data/V1/uploads")).unwrap().count(), 0);

        let big = Blob { hash: Hash::of(b""), size: 101 };
        assert_eq!(put(&s, &big, &[]).await.unwrap_err().code(), ErrorCode::BlobRejected);
        let full = Storage { reserve: u64::MAX, ..s };
        assert_eq!(put(&full, &b, &["abcdef"]).await.unwrap_err().code(), ErrorCode::NoSpace);
    }

    #[tokio::test]
    async fn settings_must_belong_to_the_vault() {
        let t = TestDb::new();
        let s = storage(&t);
        for (content, ok) in [("id = \"V1\"", true), ("id = \"V2\"", false), ("id = ", false)] {
            let op = crate::db::tests::op("1", VAULT_TOML, None, Some(content));
            let check = || s.check_op("V1", &op, &RefCell::default()).unwrap();
            assert!(matches!(check(), Content::Missing));
            put(&s, &blob(content), &[content]).await.unwrap();
            assert_eq!(matches!(check(), Content::Ready), ok, "{content}");
        }
    }

    #[test]
    fn wrong_or_missing_disk_is_refused() {
        let t = TestDb::new();
        let s = storage(&t);
        let none = Storage { data: t.dir.join("brak"), ..s.clone() };
        assert!(none.check_instance(&t.db).is_err());
        s.check_instance(&t.db).unwrap();
        s.check_instance(&t.db).unwrap();
        // Nowa baza przy starych danych.
        let other = TestDb::new();
        assert!(s.check_instance(&other.db).is_err());
        // Dysk nie jest podłączony: folder jest, ale pusty.
        fs::remove_dir_all(&s.data).unwrap();
        fs::create_dir(&s.data).unwrap();
        assert!(s.check_instance(&t.db).is_err());
    }
}
