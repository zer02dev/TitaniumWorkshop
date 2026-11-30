//! Synchronizacja w aplikacji: magazyn haseł systemu i polecenia dla UI.
//!
//! Polecenia czekają na sieć lub dysk, więc działają poza wątkiem okna.
//! Token nigdy nie trafia do interfejsu.

use crate::{vaults, CmdResult};
use keyring::v1::{Entry, Error};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use titanium_client::agent::{cloud_service, Agent, Host, Overview, Preview};
use titanium_sync::api::{self, DeviceInfo, EventInfo, HistoryItem, HistoryQuery, Role, UpdateDevice, VaultInfo};
use titanium_sync::conflicts::{Choice, Conflict, Details};
use titanium_sync::protocol::Version;
use titanium_sync::SyncPath;

/// Synchronizacja albo powód, dla którego nie działa. Reszta aplikacji
/// działa bez niej.
pub struct Sync(Result<Arc<Agent>, String>);

struct Desktop {
    app: AppHandle,
    tokens: Tokens,
}

/// Wpisy w magazynie haseł systemu pod jedną nazwą usługi.
struct Tokens {
    service: String,
}

impl Tokens {
    fn entry(&self, key: &str) -> Result<Entry, String> {
        Entry::new(&self.service, key).map_err(unavailable)
    }

    fn save(&self, key: &str, token: &str) -> Result<(), String> {
        self.entry(key)?.set_password(token).map_err(unavailable)
    }

    fn load(&self, key: &str) -> Result<Option<String>, String> {
        match self.entry(key)?.get_password() {
            Ok(token) => Ok(Some(token)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(unavailable(e)),
        }
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(unavailable(e)),
        }
    }
}

/// Opis błędu bez treści wpisu, którą niektóre błędy mają w środku.
fn unavailable(e: Error) -> String {
    let reason = match e {
        Error::NoStorageAccess(e) | Error::PlatformFailure(e) => format!(": {e}"),
        Error::NoDefaultStore => ": brak magazynu haseł w systemie".into(),
        _ => String::new(),
    };
    format!("Systemowy magazyn haseł jest niedostępny{reason}. Token nie zostanie zapisany w zwykłym pliku.")
}

impl Host for Desktop {
    fn save_token(&self, key: &str, token: &str) -> Result<(), String> {
        self.tokens.save(key, token)
    }

    fn load_token(&self, key: &str) -> Result<Option<String>, String> {
        self.tokens.load(key)
    }

    fn delete_token(&self, key: &str) -> Result<(), String> {
        self.tokens.delete(key)
    }

    fn synced_by(&self, root: &Path) -> Option<String> {
        synced_by(root)
    }

    fn changed(&self) {
        let _ = self.app.emit("sync-changed", ());
    }
}

fn synced_by(root: &Path) -> Option<String> {
    let real = std::fs::canonicalize(root).unwrap_or_else(|_| root.into());
    let in_icloud = |dir: &str| root.starts_with(dir) || real.starts_with(dir);
    if vaults::icloud_dirs().iter().any(|(dir, _)| in_icloud(dir)) {
        return Some("iCloud Drive".into());
    }
    cloud_service(root).map(Into::into)
}

impl Sync {
    pub fn new(app: &AppHandle, files: Arc<Mutex<()>>) -> Self {
        let agent = app.path().app_local_data_dir().map_err(|e| e.to_string()).and_then(|dir| {
            let tokens = Tokens { service: app.config().identifier.clone() };
            let host = Desktop { app: app.clone(), tokens };
            Agent::new(dir.join("sync"), Box::new(host), files)
        });
        Self(agent.map(Arc::new))
    }

    fn agent(&self) -> CmdResult<Arc<Agent>> {
        self.0.clone()
    }

    pub fn open(&self, root: &Path) {
        if let Ok(agent) = &self.0 {
            agent.open(Some(root));
        }
    }

    pub fn files_changed(&self) {
        if let Ok(agent) = &self.0 {
            agent.files_changed();
        }
    }

    pub fn shutdown(&self) {
        if let Ok(agent) = &self.0 {
            agent.shutdown();
        }
    }
}

/// Wykonuje `f` w osobnym wątku, żeby nie zatrzymać okna.
async fn run<T: Send + 'static>(
    sync: &State<'_, Sync>,
    f: impl FnOnce(&Agent) -> Result<T, String> + Send + 'static,
) -> CmdResult<T> {
    let agent = sync.agent()?;
    tauri::async_runtime::spawn_blocking(move || f(&agent)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn sync_overview(sync: State<'_, Sync>) -> CmdResult<Overview> {
    run(&sync, |a| Ok(a.overview())).await
}

#[tauri::command]
pub async fn sync_pair(sync: State<'_, Sync>, code: String, name: String) -> CmdResult<()> {
    run(&sync, move |a| a.pair(&code, &name)).await
}

#[tauri::command]
pub async fn sync_forget_server(sync: State<'_, Sync>) -> CmdResult<()> {
    run(&sync, |a| a.forget_server()).await
}

#[tauri::command]
pub async fn sync_vaults(sync: State<'_, Sync>) -> CmdResult<Vec<VaultInfo>> {
    run(&sync, |a| a.vaults()).await
}

#[derive(Serialize)]
pub struct NewCode {
    code: String,
    expires_ms: i64,
}

#[tauri::command]
pub async fn sync_create_code(sync: State<'_, Sync>, role: Role, vaults: Vec<String>) -> CmdResult<NewCode> {
    let (code, expires_ms) = run(&sync, move |a| a.create_code(role, vaults)).await?;
    Ok(NewCode { code, expires_ms })
}

#[tauri::command]
pub async fn sync_link(sync: State<'_, Sync>, root: PathBuf) -> CmdResult<()> {
    run(&sync, move |a| a.link(&root)).await
}

#[tauri::command]
pub async fn sync_unlink(sync: State<'_, Sync>, root: PathBuf) -> CmdResult<()> {
    run(&sync, move |a| a.unlink(&root)).await
}

#[tauri::command]
pub async fn sync_reconnect(sync: State<'_, Sync>, root: PathBuf) -> CmdResult<()> {
    run(&sync, move |a| a.reconnect(&root)).await
}

#[tauri::command]
pub async fn sync_answer(sync: State<'_, Sync>, root: PathBuf, question: u64, accept: bool) -> CmdResult<()> {
    run(&sync, move |a| a.answer(&root, question, accept)).await
}

#[tauri::command]
pub async fn sync_now(sync: State<'_, Sync>) -> CmdResult<()> {
    run(&sync, |a| {
        a.sync_now();
        Ok(())
    })
    .await
}

/// Pobiera vault do `<parent>/<name>` i zwraca ścieżkę do otwarcia.
#[tauri::command]
pub async fn sync_download(
    sync: State<'_, Sync>,
    vault: String,
    parent: String,
    name: String,
) -> CmdResult<String> {
    let name = vaults::check_name(&name)?.to_string();
    let parent = crate::expand_home(&parent);
    if !parent.is_dir() {
        return Err("Wybrana lokalizacja nie istnieje".into());
    }
    // Taka sama postać ścieżki, jaką aplikacja ma po otwarciu vaulta.
    let root = parent.join(name);
    run(&sync, move |a| {
        a.download(&vault, &root)?;
        Ok(root.to_string_lossy().into_owned())
    })
    .await
}

#[tauri::command]
pub async fn list_conflicts(sync: State<'_, Sync>, root: PathBuf) -> CmdResult<Vec<Conflict>> {
    run(&sync, move |a| a.conflicts(&root)).await
}

#[tauri::command]
pub async fn read_conflict(sync: State<'_, Sync>, root: PathBuf, id: String) -> CmdResult<Details> {
    run(&sync, move |a| a.conflict(&root, &id)).await
}

#[tauri::command]
pub async fn resolve_conflict(
    sync: State<'_, Sync>,
    root: PathBuf,
    id: String,
    seen: String,
    choice: Choice,
) -> CmdResult<()> {
    run(&sync, move |a| a.resolve(&root, &id, &seen, choice)).await
}

// --- Panel „Serwer” ---

#[tauri::command]
pub async fn server_overview(sync: State<'_, Sync>) -> CmdResult<api::Overview> {
    run(&sync, |a| a.server_overview()).await
}

#[tauri::command]
pub async fn server_devices(sync: State<'_, Sync>) -> CmdResult<Vec<DeviceInfo>> {
    run(&sync, |a| a.devices()).await
}

#[tauri::command]
pub async fn update_device(sync: State<'_, Sync>, id: String, change: UpdateDevice) -> CmdResult<DeviceInfo> {
    run(&sync, move |a| a.update_device(&id, &change)).await
}

#[tauri::command]
pub async fn revoke_device(sync: State<'_, Sync>, id: String) -> CmdResult<()> {
    run(&sync, move |a| a.revoke_device(&id)).await
}

#[tauri::command]
pub async fn server_events(sync: State<'_, Sync>, before: Option<i64>) -> CmdResult<Vec<EventInfo>> {
    run(&sync, move |a| a.server_events(before)).await
}

#[tauri::command]
pub async fn server_history(
    sync: State<'_, Sync>,
    vault: String,
    query: HistoryQuery,
) -> CmdResult<Vec<HistoryItem>> {
    run(&sync, move |a| a.history(&vault, &query)).await
}

#[tauri::command]
pub async fn preview_version(
    sync: State<'_, Sync>,
    vault: String,
    path: SyncPath,
    seq: u64,
) -> CmdResult<Preview> {
    run(&sync, move |a| a.preview(&vault, &path, seq)).await
}

#[tauri::command]
pub async fn restore_version(
    sync: State<'_, Sync>,
    vault: String,
    path: SyncPath,
    seq: u64,
    parent: Version,
) -> CmdResult<()> {
    run(&sync, move |a| a.restore_version(&vault, &path, seq, &parent)).await
}

#[cfg(test)]
mod tests {
    use super::Tokens;

    /// Używa prawdziwego magazynu haseł, więc uruchamiamy go ręcznie:
    /// `cargo test -p titanium-workshop -- --ignored system_password_store`
    #[test]
    #[ignore = "zapisuje i usuwa testowy wpis w magazynie haseł systemu"]
    fn system_password_store_saves_and_deletes_tokens() {
        let tokens = Tokens { service: "app.titaniumworkshop.keyring-test".into() };
        let key = format!("test-{}", std::process::id());
        assert_eq!(tokens.load(&key), Ok(None));
        let saved = tokens.save(&key, "pierwszy").and_then(|()| tokens.save(&key, "drugi"));
        let loaded = tokens.load(&key);
        let deleted = tokens.delete(&key);
        assert_eq!((saved, loaded, deleted), (Ok(()), Ok(Some("drugi".into())), Ok(())));
        assert_eq!(tokens.load(&key), Ok(None));
        assert_eq!(tokens.delete(&key), Ok(()));
    }
}
