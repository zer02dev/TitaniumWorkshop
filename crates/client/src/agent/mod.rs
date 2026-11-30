//! Synchronizacja w tle na jednym urządzeniu: parowanie, połączone foldery
//! i przebiegi dla otwartego vaulta. Nie zależy od Tauri.
//!
//! ```text
//! <folder>/config.json   serwer i połączone foldery, bez sekretów
//! <folder>/state/<id>/   stan jednego połączenia (`DiskStore`)
//! <folder>/recovery/     wersje zastąpione przez synchronizację (30 dni)
//! <folder>/lock          blokada: jedna uruchomiona aplikacja
//! ```
//!
//! Każde połączenie folderu ma własne `id` i własny stan. „Połącz od nowa”
//! nadaje nowe `id`, więc zaczyna od podglądu i niczego nie usuwa.

mod config;
mod panel;
mod worker;

pub use config::{cloud_service, Server};
pub use panel::Preview;
pub use worker::{Phase, Question, Status};

use crate::{Client, Error, Token};
use config::{folder_id, Config, Link, Pending};
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use titanium_sync::api::*;
use titanium_sync::conflicts::{self, Choice, Conflict, ConflictError, Details};
use titanium_sync::disk::{DiskFs, MAX_FILE_SIZE};
use titanium_sync::vault_id;
use ulid::Ulid;
use worker::Worker;

/// Komunikat dla użytkownika.
pub type Result<T> = std::result::Result<T, String>;

/// To, co daje aplikacja: magazyn haseł, powiadomienia i wiedza o folderach.
pub trait Host: Send + Sync {
    fn save_token(&self, key: &str, token: &str) -> Result<()>;
    /// `None` = nie ma takiego wpisu. Błąd = magazyn jest niedostępny.
    fn load_token(&self, key: &str) -> Result<Option<String>>;
    fn delete_token(&self, key: &str) -> Result<()>;
    /// Nazwa innej usługi, która synchronizuje ten folder.
    fn synced_by(&self, root: &Path) -> Option<String>;
    /// Zmienił się stan synchronizacji.
    fn changed(&self);
}

/// Stan dla interfejsu. Nie ma w nim tokenu.
#[derive(Debug, Clone, Serialize)]
pub struct Overview {
    pub server: Option<Server>,
    /// Otwarty vault jest połączony z serwerem.
    pub linked: bool,
    /// Usługa, przez którą otwartego vaulta nie można połączyć.
    pub blocked_by: Option<String>,
    pub status: Option<Status>,
    /// Trwające pobieranie vaulta do nowego folderu.
    pub download: Option<Status>,
}

pub(crate) struct Shared {
    dir: PathBuf,
    host: Box<dyn Host>,
    /// Blokada plików wspólna z zapisami aplikacji.
    files: Arc<Mutex<()>>,
}

impl Shared {
    fn state_dir(&self, link: &Link) -> PathBuf {
        self.dir.join("state").join(&link.id)
    }

    fn recovery_dir(&self) -> PathBuf {
        self.dir.join("recovery")
    }

    fn client(&self, server: &Server) -> Result<Client> {
        let token = self.host.load_token(&server.key)?.ok_or("W magazynie haseł nie ma tokenu. Sparuj urządzenie ponownie.")?;
        Client::new(&server.address, &server.fingerprint, Some(Token::from_saved(token))).map_err(text)
    }
}

pub struct Agent {
    shared: Arc<Shared>,
    config: Mutex<Config>,
    /// Parowanie i zmiany połączeń idą po kolei.
    busy: Mutex<()>,
    open: Mutex<Open>,
    download: Mutex<Option<Arc<Mutex<Status>>>>,
    _lock: File,
}

#[derive(Default)]
struct Open {
    root: Option<PathBuf>,
    worker: Option<Worker>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn text(e: impl ToString) -> String {
    e.to_string()
}

impl Agent {
    pub fn new(dir: PathBuf, host: Box<dyn Host>, files: Arc<Mutex<()>>) -> Result<Self> {
        fs::create_dir_all(&dir).map_err(text)?;
        let guard = OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")).map_err(text)?;
        guard.try_lock().map_err(|_| "TitaniumWorkshop jest już uruchomiony. Synchronizacja działa tylko w jednym oknie.")?;
        // Uszkodzonych ustawień nie nadpisujemy pustymi.
        let config = Config::load(&dir)?;
        config.remove_old_states(&dir);
        Ok(Self {
            shared: Arc::new(Shared { dir, host, files }),
            config: Mutex::new(config),
            busy: Mutex::new(()),
            open: Mutex::default(),
            download: Mutex::default(),
            _lock: guard,
        })
    }

    pub fn overview(&self) -> Overview {
        let server = lock(&self.config).server.clone();
        let (root, status) = {
            let open = lock(&self.open);
            (open.root.clone(), open.worker.as_ref().map(Worker::status))
        };
        let linked = root.as_deref().is_some_and(|r| lock(&self.config).link(r).is_some());
        let blocked_by = root.as_deref().and_then(|r| self.shared.host.synced_by(r));
        let download = lock(&self.download).as_ref().map(|s| lock(s).clone());
        Overview { server, linked, blocked_by, status, download }
    }

    /// Zapisuje zmianę ustawień. Gdy się nie uda, zostają poprzednie.
    fn update<T>(&self, f: impl FnOnce(&mut Config) -> T) -> Result<T> {
        let mut config = lock(&self.config);
        let mut next = config.clone();
        let out = f(&mut next);
        next.save(&self.shared.dir)?;
        *config = next;
        Ok(out)
    }

    fn server(&self) -> Result<Server> {
        lock(&self.config).server.clone().ok_or_else(|| "To urządzenie nie jest połączone z serwerem".into())
    }

    fn client(&self) -> Result<Client> {
        self.shared.client(&self.server()?)
    }

    // --- Serwer ---

    /// Paruje urządzenie. Po błędzie połączenia można użyć tego samego kodu:
    /// token jest już zapisany, więc powtórzenie niczego nie zepsuje.
    pub fn pair(&self, code: &str, name: &str) -> Result<()> {
        let _busy = lock(&self.busy);
        let code: PairingCode = code.parse()?;
        let name = name.trim();
        if name.is_empty() {
            return Err("Podaj nazwę urządzenia".into());
        }
        let (old, pending) = {
            let config = lock(&self.config);
            (config.server.clone(), config.pending.clone())
        };
        let host = &self.shared.host;
        let mut saved = None;
        if let Some(pending) = pending.as_ref().filter(|p| p.code_id == code.code_id) {
            saved = host.load_token(&pending.key)?.map(|token| (pending.key.clone(), Token::from_saved(token)));
        }
        let (key, token) = match saved {
            Some(saved) => saved,
            None => {
                let (key, token) = (Ulid::new().to_string(), Token::generate().map_err(text)?);
                host.save_token(&key, token.secret())?;
                if host.load_token(&key)?.as_deref() != Some(token.secret()) {
                    return Err("Magazyn haseł nie zapisał tokenu".into());
                }
                self.update(|c| c.pending = Some(Pending { code_id: code.code_id.clone(), key: key.clone() }))?;
                if let Some(unused) = pending {
                    let _ = host.delete_token(&unused.key);
                }
                (key, token)
            }
        };
        let me = match Client::pair(&code, &token, name) {
            Ok((_, me)) => me,
            Err(e) => {
                // Serwer odrzucił kod, więc ten token nigdy nie zadziała.
                if matches!(e, Error::Api(ErrorCode::InvalidCode, _)) {
                    self.update(|c| c.pending = None)?;
                    let _ = host.delete_token(&key);
                }
                return Err(e.to_string());
            }
        };
        let server = Server { address: code.address, fingerprint: code.fingerprint, key, me };
        self.update(|c| {
            c.server = Some(server);
            c.pending = None;
        })?;
        if let Some(old) = old {
            let _ = host.delete_token(&old.key);
        }
        self.restart();
        Ok(())
    }

    /// Zapomina serwer na tym urządzeniu. Pliki i połączenia folderów zostają,
    /// a na serwerze urządzenie musi odłączyć administrator.
    pub fn forget_server(&self) -> Result<()> {
        let _busy = lock(&self.busy);
        let server = self.server()?;
        self.stop_worker();
        // Najpierw token: jeśli się nie uda, urządzenie nadal wie, że go ma.
        let result = self
            .shared
            .host
            .delete_token(&server.key)
            .and_then(|()| self.update(|c| c.server = None));
        self.restart();
        result
    }

    pub fn vaults(&self) -> Result<Vec<VaultInfo>> {
        self.client()?.vaults().map_err(text)
    }

    /// Jednorazowy kod dla kolejnego urządzenia (tylko administrator).
    /// Zwykłe urządzenie dostaje dostęp tylko do podanych vaultów.
    pub fn create_code(&self, role: Role, vaults: Vec<String>) -> Result<(String, i64)> {
        let server = self.server()?;
        let client = self.shared.client(&server)?;
        let pairing = client.create_pairing(&CreatePairing { role, vaults }).map_err(text)?;
        let code = PairingCode {
            address: server.address,
            fingerprint: server.fingerprint,
            code_id: pairing.code_id,
            secret: pairing.secret,
        };
        Ok((code.to_string(), pairing.expires_ms))
    }

    // --- Otwarty vault ---

    /// Aplikacja otworzyła albo zamknęła vault. Poprzedni przestaje się
    /// synchronizować: trwający przebieg kończy się w bezpiecznym miejscu
    /// i zna tylko swój folder.
    pub fn open(&self, root: Option<&Path>) {
        let same = {
            let open = lock(&self.open);
            open.root.as_deref() == root && open.worker.is_some()
        };
        if !same {
            self.stop_worker();
            lock(&self.open).root = root.map(Path::to_path_buf);
            self.restart();
        }
    }

    fn stop_worker(&self) {
        let worker = lock(&self.open).worker.take();
        drop(worker);
    }

    /// Uruchamia synchronizację otwartego vaulta, jeśli jest połączony.
    fn restart(&self) {
        {
            let mut open = lock(&self.open);
            open.worker = None;
            let config = lock(&self.config);
            let link = open.root.as_deref().and_then(|r| config.link(r));
            if let (Some(link), Some(server)) = (link, &config.server) {
                open.worker = Some(Worker::start(self.shared.clone(), link.clone(), server.clone()));
            }
        }
        self.shared.host.changed();
    }

    /// Folder otwartego vaulta. `root` z interfejsu musi się zgadzać, żeby
    /// spóźnione kliknięcie nie dotyczyło innego vaulta.
    fn open_root(&self, root: &Path) -> Result<PathBuf> {
        let open = lock(&self.open).root.clone();
        open.filter(|r| r == root).ok_or_else(|| "Otwarto inny vault".into())
    }

    fn check_location(&self, root: &Path) -> Result<()> {
        match self.shared.host.synced_by(root) {
            Some(name) => Err(format!(
                "Ten folder synchronizuje już {name}. Dwie synchronizacje jednego folderu mogłyby zepsuć pliki. Użyj folderu poza {name}."
            )),
            None => Ok(()),
        }
    }

    /// Łączy otwarty vault z serwerem. Zanim zmieni się jakikolwiek plik,
    /// użytkownik musi zatwierdzić podgląd.
    pub fn link(&self, root: &Path) -> Result<()> {
        let _busy = lock(&self.busy);
        let root = self.open_root(root)?;
        self.check_location(&root)?;
        if lock(&self.config).link(&root).is_some() {
            return Err("Ten vault jest już połączony".into());
        }
        let toml = fs::read(root.join(titanium_sync::path::VAULT_TOML)).map_err(text)?;
        let id = vault_id(&toml).filter(|id| valid_vault_id(id)).ok_or("Vault nie ma poprawnego identyfikatora")?;
        let server = self.server()?;
        let client = self.shared.client(&server)?;
        if !client.vaults().map_err(text)?.iter().any(|v| v.id == id) {
            let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            client.create_vault(&CreateVault { id: id.clone(), name }).map_err(|e| match e {
                Error::Api(ErrorCode::Forbidden, _) => {
                    "Tego vaulta nie ma na serwerze albo to urządzenie nie ma do niego dostępu. Poproś administratora.".into()
                }
                e => e.to_string(),
            })?;
        }
        let link = Link::new(&id, &root)?;
        self.update(|c| c.links.push(link))?;
        self.restart();
        Ok(())
    }

    /// Przestaje synchronizować vault. Pliki zostają tu i na serwerze.
    pub fn unlink(&self, root: &Path) -> Result<()> {
        let _busy = lock(&self.busy);
        let root = self.open_root(root)?;
        self.update(|c| c.links.retain(|l| l.root != root))?;
        self.restart();
        Ok(())
    }

    /// Zapomina wspólną historię i zaczyna od podglądu. Niczego nie usuwa.
    pub fn reconnect(&self, root: &Path) -> Result<()> {
        let _busy = lock(&self.busy);
        let root = self.open_root(root)?;
        self.check_location(&root)?;
        let old = lock(&self.config).link(&root).cloned().ok_or("Ten vault nie jest połączony")?;
        let new = Link::new(&old.vault_id, &root)?;
        self.update(|c| {
            c.links.retain(|l| l.root != root);
            c.links.push(new);
        })?;
        self.restart();
        Ok(())
    }

    /// Odpowiedź na pytanie o numerze `question`. Odmowa usunięć i zgoda
    /// przy innej historii serwera oznaczają połączenie od nowa.
    pub fn answer(&self, root: &Path, question: u64, accept: bool) -> Result<()> {
        self.open_root(root)?;
        let reconnect = {
            let open = lock(&self.open);
            let worker = open.worker.as_ref().ok_or("Synchronizacja nie działa")?;
            worker.answer(question, accept)?
        };
        match reconnect {
            true => self.reconnect(root),
            false => Ok(()),
        }
    }

    /// Pliki vaulta się zmieniły.
    pub fn files_changed(&self) {
        if let Some(worker) = &lock(&self.open).worker {
            worker.files_changed();
        }
    }

    pub fn sync_now(&self) {
        if let Some(worker) = &lock(&self.open).worker {
            worker.sync_now();
        }
    }

    /// Pobiera vault z serwera do nowego albo pustego folderu. Przerwane
    /// pobieranie można powtórzyć dla tego samego folderu.
    pub fn download(&self, vault: &str, root: &Path) -> Result<()> {
        let _busy = lock(&self.busy);
        if !valid_vault_id(vault) {
            return Err("Niepoprawny identyfikator vaulta".into());
        }
        self.check_location(root)?;
        if lock(&self.open).root.as_deref() == Some(root) {
            return Err("Ten vault jest już otwarty".into());
        }
        let server = self.server()?;
        // Literówka w adresie czy brak dostępu nie zostawi pustego folderu.
        if !self.shared.client(&server)?.vaults().map_err(text)?.iter().any(|v| v.id == vault) {
            return Err("Tego vaulta nie ma na serwerze".into());
        }
        let started = lock(&self.config).links.iter().find(|l| l.vault_id == vault && l.root == root).cloned();
        let started = started.filter(|l| folder_id(root).is_ok_and(|id| id == l.folder));
        let link = match started {
            Some(link) => link,
            None => {
                fs::create_dir_all(root).map_err(text)?;
                if fs::read_dir(root).map_err(text)?.next().is_some() {
                    return Err("Wybrany folder nie jest pusty".into());
                }
                let link = Link::new(vault, root)?;
                self.update(|c| {
                    c.links.retain(|l| l.root != root);
                    c.links.push(link.clone());
                })?;
                link
            }
        };
        let status = Arc::new(Mutex::new(Status::new(&link)));
        *lock(&self.download) = Some(status.clone());
        let result = worker::download(&self.shared, &link, &server, &status);
        *lock(&self.download) = None;
        self.shared.host.changed();
        result
    }

    /// Przed zamknięciem aplikacji: daje przebiegowi chwilę na dokończenie
    /// kroku. Jeśli nie zdąży, następny przebieg zacznie od tego miejsca.
    pub fn shutdown(&self) {
        let worker = lock(&self.open).worker.take();
        if let Some(worker) = worker {
            worker.stop_and_wait();
        }
    }

    // --- Konflikty (także bez połączenia z serwerem) ---

    fn disk(&self, root: &Path) -> Result<DiskFs> {
        let root = self.open_root(root)?;
        DiskFs::attach(root, self.shared.recovery_dir(), self.shared.files.clone(), MAX_FILE_SIZE).map_err(text)
    }

    pub fn conflicts(&self, root: &Path) -> Result<Vec<Conflict>> {
        conflicts::list(&mut self.disk(root)?).map_err(text)
    }

    pub fn conflict(&self, root: &Path, id: &str) -> Result<Details> {
        conflicts::read(&mut self.disk(root)?, id).map_err(text)
    }

    pub fn resolve(&self, root: &Path, id: &str, seen: &str, choice: Choice) -> Result<()> {
        let result = conflicts::resolve(&mut self.disk(root)?, id, seen, choice);
        self.files_changed();
        result.map_err(|e: ConflictError| e.to_string())
    }
}
