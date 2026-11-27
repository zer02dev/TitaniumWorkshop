use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, Debouncer};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, State};
use titanium_core::{ObjectData, ObjectPatch, ObjectRef, ObjectType, Vault, VaultSummary};

/// Otwarty vault + obserwator zmian w jego folderze.
#[derive(Default)]
struct AppState {
    vault: Mutex<Option<Vault>>,
    watcher: Mutex<Option<Debouncer<RecommendedWatcher>>>,
}

type CmdResult<T> = Result<T, String>;

fn with_vault<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&Vault) -> titanium_core::Result<T>,
) -> CmdResult<T> {
    let guard = state.vault.lock().map_err(|_| "Błąd stanu aplikacji".to_string())?;
    let vault = guard.as_ref().ok_or("Nie otwarto vaulta")?;
    f(vault).map_err(|e| e.to_string())
}

/// Otwiera vault, zaczyna obserwować jego folder i zwraca podsumowanie.
/// Każda zmiana plików (z apki, iCloud, edytora, AI) wysyła do UI
/// zdarzenie `vault-changed`.
#[tauri::command]
fn open_vault(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<VaultSummary> {
    let vault = Vault::open(expand_home(&path)).map_err(|e| e.to_string())?;
    let summary = vault.summary().map_err(|e| e.to_string())?;

    let handle = app.clone();
    let mut debouncer = new_debouncer(Duration::from_millis(300), move |res: DebounceEventResult| {
        if res.is_ok() {
            let _ = handle.emit("vault-changed", ());
        }
    })
    .map_err(|e| e.to_string())?;
    debouncer
        .watcher()
        .watch(vault.root(), RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;

    *state.watcher.lock().map_err(|_| "Błąd stanu aplikacji")? = Some(debouncer);
    *state.vault.lock().map_err(|_| "Błąd stanu aplikacji")? = Some(vault);
    Ok(summary)
}

#[tauri::command]
fn vault_summary(state: State<'_, AppState>) -> CmdResult<VaultSummary> {
    with_vault(&state, |v| v.summary())
}

#[tauri::command]
fn list_objects(
    state: State<'_, AppState>,
    project: String,
    region: String,
    object_type: ObjectType,
) -> CmdResult<Vec<ObjectData>> {
    with_vault(&state, |v| {
        Ok(v.list_objects(&project, &region, object_type)?
            .iter()
            .map(|o| o.to_data())
            .collect())
    })
}

#[tauri::command]
fn create_object(
    state: State<'_, AppState>,
    project: String,
    region: String,
    object_type: ObjectType,
    title: String,
    status: Option<String>,
) -> CmdResult<ObjectData> {
    with_vault(&state, |v| {
        Ok(v.create_object(&project, &region, object_type, &title, status)?.to_data())
    })
}

#[tauri::command]
fn update_object(state: State<'_, AppState>, path: String, patch: ObjectPatch) -> CmdResult<ObjectData> {
    with_vault(&state, |v| Ok(v.update_object(&path, patch)?.to_data()))
}

/// Wszystkie obiekty projektu: do podpowiedzi linków `[[...]]` i nawigacji.
#[tauri::command]
fn project_objects(state: State<'_, AppState>, project: String) -> CmdResult<Vec<ObjectRef>> {
    with_vault(&state, |v| {
        Ok(v.project_objects(&project)?.iter().map(|o| o.to_ref()).collect())
    })
}

/// Obiekty, które linkują do `slug` ("wspomniane w").
#[tauri::command]
fn backlinks(state: State<'_, AppState>, project: String, slug: String) -> CmdResult<Vec<ObjectRef>> {
    with_vault(&state, |v| v.backlinks(&project, &slug))
}

#[tauri::command]
fn delete_object(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    with_vault(&state, |v| v.delete_object(&path))
}

/// Ścieżka do przykładowego vaulta z repo. Tylko w buildzie deweloperskim.
#[tauri::command]
fn example_vault_path() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../examples/vault");
    p.canonicalize()
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            open_vault,
            vault_summary,
            list_objects,
            create_object,
            update_object,
            delete_object,
            project_objects,
            backlinks,
            example_vault_path
        ])
        .run(tauri::generate_context!())
        .expect("błąd podczas uruchamiania TitaniumWorkshop");
}
