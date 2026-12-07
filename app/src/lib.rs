use notify_debouncer_mini::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_mini::{new_debouncer, DebounceEventResult, DebouncedEventBatch, Debouncer};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use titanium_core::fsutil::{create_vault_lock, lock_vault, VaultLock};
use titanium_core::{
    CodeMatch,
    CanvasInfo, FileList, FileUse, Misnamed, OldFile, ObjectData, ObjectPatch, ObjectRef, ObjectType, SearchHit, SettingsPatch, TrashInfo, Vault,
    VaultSettings, VaultSummary,
};

mod closing;
mod mcp;
mod sync;
mod vaults;

use sync::Sync;
use titanium_mcp::AccessFile;
use vaults::{VaultList, Vaults};

/// Otwarty vault + obserwator zmian w jego folderze + lista znanych vaultów.
struct AppState {
    vault: Mutex<Option<Vault>>,
    watcher: Mutex<Option<Debouncer<RecommendedWatcher>>>,
    vaults: Vaults,
    /// Blokada plików wspólna z synchronizacją. Bierzemy ją zawsze po `vault`.
    files: Arc<Mutex<()>>,
    /// Zgody na dostęp AI przez MCP.
    mcp: AccessFile,
}

impl AppState {
    /// Panika innego wątku nie psuje plików, więc nie blokuje kolejnych zapisów.
    /// Druga blokada chroni przed zapisem z serwera MCP, czyli z innego
    /// procesu. Jest pierwsza w krotce, więc zwalnia się przed `Mutex`.
    fn lock_files(&self, root: &std::path::Path) -> CmdResult<(Option<VaultLock>, MutexGuard<'_, ()>)> {
        let guard = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Ok((lock_vault(root).map_err(|e| e.to_string())?, guard))
    }
}

type CmdResult<T> = Result<T, String>;

fn with_vault<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&Vault) -> titanium_core::Result<T>,
) -> CmdResult<T> {
    let guard = state.vault.lock().map_err(|_| "Błąd stanu aplikacji".to_string())?;
    let vault = guard.as_ref().ok_or("Nie otwarto vaulta")?;
    let _files = state.lock_files(vault.root())?;
    f(vault).map_err(|e| e.to_string())
}

fn with_vault_mut<T>(
    state: &State<'_, AppState>,
    f: impl FnOnce(&mut Vault) -> titanium_core::Result<T>,
) -> CmdResult<T> {
    let mut guard = state.vault.lock().map_err(|_| "Błąd stanu aplikacji".to_string())?;
    let vault = guard.as_mut().ok_or("Nie otwarto vaulta")?;
    let _files = state.lock_files(vault.root())?;
    f(vault).map_err(|e| e.to_string())
}

/// Jak `with_vault`, ale tylko gdy otwarty jest vault, w którym zaczęto edycję.
/// Spóźniony zapis nie może trafić do innego vaulta po przełączeniu.
fn with_vault_at<T>(
    state: &State<'_, AppState>,
    root: Option<&str>,
    f: impl FnOnce(&Vault) -> titanium_core::Result<T>,
) -> CmdResult<T> {
    let guard = state.vault.lock().map_err(|_| "Błąd stanu aplikacji".to_string())?;
    let vault = guard.as_ref().ok_or("Nie otwarto vaulta")?;
    let _files = state.lock_files(vault.root())?;
    if root.is_some_and(|r| !same_root(vault.root(), r)) {
        return Err("Otwarto inny vault, więc zmiana nie została zapisana".into());
    }
    f(vault).map_err(|e| e.to_string())
}

/// `root` to ścieżka z `VaultSummary`, więc porównujemy ją w tej samej postaci.
fn same_root(open: &std::path::Path, root: &str) -> bool {
    open == std::path::Path::new(root)
}

// --- Ustawienia ---

#[tauri::command]
fn vault_settings(state: State<'_, AppState>) -> CmdResult<VaultSettings> {
    with_vault_mut(&state, |v| {
        v.reload_config()?;
        Ok(v.settings())
    })
}

#[tauri::command]
fn update_vault_settings(state: State<'_, AppState>, patch: SettingsPatch) -> CmdResult<VaultSettings> {
    with_vault_mut(&state, |v| v.update_settings(patch))
}

#[tauri::command]
fn trash_info(state: State<'_, AppState>) -> CmdResult<TrashInfo> {
    with_vault(&state, |v| v.trash_info())
}

#[tauri::command]
fn empty_trash(state: State<'_, AppState>) -> CmdResult<()> {
    with_vault(&state, |v| v.empty_trash())
}

#[tauri::command]
fn agents_md_current(state: State<'_, AppState>) -> CmdResult<bool> {
    with_vault(&state, |v| Ok(v.agents_md_current()))
}

#[tauri::command]
fn refresh_agents_md(state: State<'_, AppState>) -> CmdResult<()> {
    with_vault(&state, |v| v.refresh_agents_md())
}

/// Pokazuje w Finderze / Eksploratorze folder vaulta (`"vault"`) albo jego kosz (`"trash"`).
#[tauri::command]
fn reveal(state: State<'_, AppState>, target: String) -> CmdResult<()> {
    let path = with_vault(&state, |v| {
        Ok(match target.as_str() {
            "trash" => {
                let t = v.trash_dir();
                std::fs::create_dir_all(&t)?;
                t
            }
            _ => v.root().to_path_buf(),
        })
    })?;
    reveal_in_file_manager(&path).map_err(|e| format!("Nie udało się otworzyć folderu: {e}"))
}

/// Telefon nie ma menedżera plików, który dałoby się tak otworzyć.
#[cfg(mobile)]
fn reveal_in_file_manager(_: &std::path::Path) -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "niedostępne na telefonie"))
}

#[cfg(desktop)]
fn reveal_in_file_manager(path: &std::path::Path) -> std::io::Result<()> {
    use std::process::Command;
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut cmd = {
        let mut c = Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    cmd.spawn().map(|_| ())
}

/// Pokazuje plik w Finderze / Eksploratorze. Na Linuksie otwiera jego folder.
#[cfg(mobile)]
fn select_in_file_manager(path: &std::path::Path) -> std::io::Result<()> {
    reveal_in_file_manager(path)
}

/// Pokazuje plik w Finderze / Eksploratorze. Na Linuksie otwiera jego folder.
#[cfg(desktop)]
fn select_in_file_manager(path: &std::path::Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    return std::process::Command::new("open").arg("-R").arg(path).spawn().map(|_| ());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wymaga cudzysłowów tylko wokół samej ścieżki.
        let arg = format!("/select,\"{}\"", path.display());
        return std::process::Command::new("explorer").raw_arg(arg).spawn().map(|_| ());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    return reveal_in_file_manager(path.parent().unwrap_or(path));
}

#[derive(serde::Serialize)]
struct AppInfo {
    version: &'static str,
    config_dir: String,
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
        config_dir: app
            .path()
            .app_config_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Otwiera vault, zaczyna obserwować jego folder i zwraca podsumowanie.
/// Każda zmiana plików (z apki, iCloud, edytora, AI) wysyła do UI
/// zdarzenie `vault-changed`. Vault trafia na listę znanych vaultów.
#[tauri::command]
fn open_vault(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<VaultSummary> {
    let vault = Vault::open(expand_home(&path)).map_err(|e| e.to_string())?;
    activate(&app, &state, vault)
}

/// Tworzy nowy vault `<parent>/<name>` i od razu go otwiera.
#[tauri::command]
fn create_vault(
    app: AppHandle,
    state: State<'_, AppState>,
    parent: String,
    name: String,
) -> CmdResult<VaultSummary> {
    let name = vaults::check_name(&name)?;
    let parent = expand_home(&parent);
    if !parent.is_dir() {
        return Err("Wybrana lokalizacja nie istnieje".into());
    }
    let root = parent.join(name);
    if root.exists() {
        let empty = std::fs::read_dir(&root).map(|mut d| d.next().is_none()).unwrap_or(false);
        if !empty {
            return Err(format!("Folder „{name}” już istnieje w tej lokalizacji. Wybierz inną nazwę albo otwórz go jako istniejący vault."));
        }
    }
    let vault = Vault::init(&root).map_err(|e| e.to_string())?;
    activate(&app, &state, vault)
}

/// Znane vaulty i ostatnio otwarty.
#[tauri::command]
fn vault_list(state: State<'_, AppState>) -> VaultList {
    state.vaults.list()
}

/// Usuwa vault z listy w aplikacji. Folder z danymi zostaje.
#[tauri::command]
fn forget_vault(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    // Najpierw zgoda: vaulta spoza listy nie da się już wyłączyć w ustawieniach.
    state.mcp.forget(std::path::Path::new(&path)).map_err(|e| e.to_string())?;
    state.vaults.forget(&path).map_err(|e| e.to_string())
}

/// Na telefonie jedyne miejsce na vaulty: prywatna pamięć aplikacji.
#[tauri::command]
fn default_vault_location(app: AppHandle) -> Option<String> {
    #[cfg(mobile)]
    return vaults::mobile_location(&app);
    #[cfg(desktop)]
    {
        let _ = app;
        vaults::default_location()
    }
}

/// Foldery w iCloud Drive: `{ path, name }`, gdzie `name` to nazwa w iCloud Drive
/// (pusta dla samego iCloud Drive).
#[tauri::command]
fn icloud_dirs() -> Vec<serde_json::Value> {
    vaults::icloud_dirs()
        .into_iter()
        .map(|(path, name)| serde_json::json!({ "path": path, "name": name }))
        .collect()
}

fn activate(app: &AppHandle, state: &State<'_, AppState>, vault: Vault) -> CmdResult<VaultSummary> {
    let summary = vault.summary().map_err(|e| e.to_string())?;
    // Vault tylko do odczytu też da się otworzyć. MCP bez blokady nie zapisuje.
    let _ = create_vault_lock(vault.root());

    let handle = app.clone();
    let mut debouncer = new_debouncer(Duration::from_millis(300), move |res: DebounceEventResult| {
        // Pliki robocze i kosz nie zmieniają tego, co widać w aplikacji.
        let changed = match res {
            Ok(DebouncedEventBatch::Events(events)) => events.iter().any(|e| !is_internal(&e.path)),
            // Np. `Rescan`: część zdarzeń przepadła, więc mogło zmienić się wszystko.
            Ok(_) => true,
            Err(_) => false,
        };
        if changed {
            let _ = handle.emit("vault-changed", ());
            handle.state::<Sync>().files_changed();
        }
    })
    .map_err(|e| e.to_string())?;
    debouncer
        .watcher()
        .watch(vault.root(), RecursiveMode::Recursive)
        .map_err(|e| e.to_string())?;

    // Lista vaultów to wygoda: błąd zapisu nie blokuje otwarcia.
    let _ = state.vaults.remember(vault.root());
    *state.watcher.lock().map_err(|_| "Błąd stanu aplikacji")? = Some(debouncer);
    let root = vault.root().to_path_buf();
    *state.vault.lock().map_err(|_| "Błąd stanu aplikacji")? = Some(vault);
    // Synchronizacja poprzedniego vaulta się zatrzymuje. Znała tylko jego
    // folder, więc nie mogła zmienić plików nowego.
    app.state::<Sync>().open(&root);
    Ok(summary)
}

/// `.titanium/tmp`, `.titanium/trash` i plik blokady. Blokadę otwiera każda
/// operacja, więc na Linuksie jej zdarzenia odświeżałyby aplikację bez końca.
fn is_internal(path: &std::path::Path) -> bool {
    let parts: Vec<_> = path.iter().collect();
    parts.windows(2).any(|w| w[0] == ".titanium" && (w[1] == "tmp" || w[1] == "trash" || w[1] == "write.lock"))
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
fn read_object(state: State<'_, AppState>, path: String, id: Option<String>) -> CmdResult<ObjectData> {
    with_vault(&state, |v| Ok(v.read_object(&v.locate(&path, id.as_deref())?)?.to_data()))
}

#[tauri::command]
fn update_object(
    state: State<'_, AppState>,
    path: String,
    patch: ObjectPatch,
    root: Option<String>,
) -> CmdResult<ObjectData> {
    with_vault_at(&state, root.as_deref(), |v| Ok(v.update_object(&path, patch)?.to_data()))
}

// --- Tablice (JSON Canvas) ---

#[tauri::command]
fn list_canvases(state: State<'_, AppState>, project: String, region: String) -> CmdResult<Vec<CanvasInfo>> {
    with_vault(&state, |v| v.list_canvases(&project, &region))
}

#[tauri::command]
fn create_canvas(state: State<'_, AppState>, project: String, region: String, title: String) -> CmdResult<CanvasInfo> {
    with_vault(&state, |v| v.create_canvas(&project, &region, &title))
}

#[tauri::command]
fn read_canvas(state: State<'_, AppState>, path: String) -> CmdResult<String> {
    with_vault(&state, |v| v.read_canvas(&path))
}

#[tauri::command]
fn write_canvas(
    state: State<'_, AppState>,
    path: String,
    content: String,
    base: Option<String>,
    root: Option<String>,
) -> CmdResult<()> {
    with_vault_at(&state, root.as_deref(), |v| v.write_canvas(&path, &content, base.as_deref()))
}

#[tauri::command]
fn rename_canvas(state: State<'_, AppState>, path: String, title: String) -> CmdResult<CanvasInfo> {
    with_vault(&state, |v| v.rename_canvas(&path, &title))
}

#[tauri::command]
fn delete_canvas(state: State<'_, AppState>, path: String, root: String, drafts: String) -> CmdResult<()> {
    with_vault_at(&state, Some(&root), |v| v.delete_with_attachments(&path, &drafts))
}

/// Wyszukiwanie w całym vaulcie (tytuły i treść).
#[tauri::command]
fn search(state: State<'_, AppState>, query: String, limit: Option<usize>) -> CmdResult<Vec<SearchHit>> {
    with_vault(&state, |v| v.search(&query, limit.unwrap_or(30)))
}

#[tauri::command]
fn create_project(state: State<'_, AppState>, title: String) -> CmdResult<ObjectData> {
    with_vault(&state, |v| Ok(v.create_project(&title)?.to_data()))
}

#[tauri::command]
fn create_region(state: State<'_, AppState>, project: String, title: String) -> CmdResult<ObjectData> {
    with_vault(&state, |v| Ok(v.create_region(&project, &title)?.to_data()))
}

/// Nowa nazwa albo ikona projektu (region = null) albo regionu.
#[tauri::command]
fn update_container(
    state: State<'_, AppState>,
    project: String,
    region: Option<String>,
    patch: ObjectPatch,
    root: String,
) -> CmdResult<()> {
    with_vault_at(&state, Some(&root), |v| v.update_container(&project, region.as_deref(), patch).map(|_| ()))
}

/// Archiwizacja / przywrócenie projektu (region = null) albo regionu.
#[tauri::command]
fn set_archived(
    state: State<'_, AppState>,
    project: String,
    region: Option<String>,
    archived: bool,
) -> CmdResult<()> {
    with_vault(&state, |v| v.set_archived(&project, region.as_deref(), archived))
}

/// Usunięcie (do kosza vaulta) zarchiwizowanego projektu albo regionu.
#[tauri::command]
fn delete_container(state: State<'_, AppState>, project: String, region: Option<String>) -> CmdResult<()> {
    with_vault(&state, |v| v.delete_container(&project, region.as_deref()))
}

/// Obiekty danego typu na poziomie projektu (np. założenia całego projektu).
#[tauri::command]
fn list_project_level(
    state: State<'_, AppState>,
    project: String,
    object_type: ObjectType,
) -> CmdResult<Vec<ObjectData>> {
    with_vault(&state, |v| {
        Ok(v.list_project_objects(&project, object_type)?
            .iter()
            .map(|o| o.to_data())
            .collect())
    })
}

#[tauri::command]
fn create_project_level(
    state: State<'_, AppState>,
    project: String,
    object_type: ObjectType,
    title: String,
    status: Option<String>,
) -> CmdResult<ObjectData> {
    with_vault(&state, |v| {
        Ok(v.create_project_object(&project, object_type, &title, status)?.to_data())
    })
}

/// Wszystkie obiekty projektu: do podpowiedzi linków `[[...]]` i nawigacji.
#[tauri::command]
fn project_objects(state: State<'_, AppState>, project: String) -> CmdResult<Vec<ObjectRef>> {
    with_vault(&state, |v| {
        Ok(v.project_objects(&project)?.iter().map(|o| o.to_ref()).collect())
    })
}

/// Miejsca magazynu z całego projektu (drzewo, wybór miejsca w części).
#[tauri::command]
fn storage_places(state: State<'_, AppState>, project: String) -> CmdResult<Vec<ObjectData>> {
    let prefix = format!("projects/{project}/");
    with_vault(&state, |v| {
        Ok(v.storage_places()?
            .iter()
            .filter(|o| o.path.to_string_lossy().replace('\\', "/").starts_with(&prefix))
            .map(|o| o.to_data())
            .collect())
    })
}

/// Miejsca o kodzie najbliższym podanemu (z tolerancją pomyłek odczytu).
#[tauri::command]
fn find_storage_code(state: State<'_, AppState>, query: String, limit: Option<usize>) -> CmdResult<Vec<CodeMatch>> {
    with_vault(&state, |v| v.find_code(&query, limit.unwrap_or(10)))
}

/// Losowy wolny kod dla nowego miejsca.
#[tauri::command]
fn suggest_storage_code(state: State<'_, AppState>) -> CmdResult<String> {
    with_vault(&state, |v| v.suggest_code())
}

/// Obiekty, które linkują do `slug` ("wspomniane w").
#[tauri::command]
fn backlinks(state: State<'_, AppState>, project: String, slug: String) -> CmdResult<Vec<ObjectRef>> {
    with_vault(&state, |v| v.backlinks(&project, &slug))
}

/// Zapis załącznika. Treść pliku przychodzi jako surowe bajty (bez JSON-a),
/// a projekt, region i nazwa pliku w nagłówkach (zakodowane jak w URL).
#[tauri::command]
fn save_attachment(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> CmdResult<String> {
    let bytes = body_bytes(request.body())?;
    let header = |name: &str| header(&request, name);
    let (project, region, name) = (header("x-project")?, header("x-region")?, header("x-name")?);
    with_vault(&state, |v| v.save_attachment(&project, &region, &name, &bytes))
}

/// Wynik skanowania kodu pudełka: odczytany tekst i najbliższe miejsca.
#[derive(serde::Serialize)]
struct CodeScan {
    lines: Vec<String>,
    matches: Vec<titanium_core::CodeMatch>,
}

/// Kod pudełka ze zdjęcia (surowe bajty w treści żądania). Tekst odczytuje
/// ML Kit na telefonie, a dopasowanie do kodów robi `find_code_in_text`.
#[tauri::command]
async fn scan_storage_code(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> CmdResult<CodeScan> {
    let lines = read_text(&app, &body_bytes(request.body())?)?;
    let matches = with_vault(&state, |v| v.find_code_in_text(&lines, 8))?;
    Ok(CodeScan { lines, matches })
}

#[cfg(target_os = "android")]
fn read_text(app: &tauri::AppHandle, bytes: &[u8]) -> CmdResult<Vec<String>> {
    let dir = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("scan-{}.jpg", titanium_core::new_id()));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    let lines = app.state::<tauri_plugin_titanium::TextReader<tauri::Wry>>().read(&file.to_string_lossy());
    let _ = std::fs::remove_file(&file);
    lines
}

#[cfg(not(target_os = "android"))]
fn read_text(_app: &tauri::AppHandle, _bytes: &[u8]) -> CmdResult<Vec<String>> {
    Err("Skanowanie kodów działa tylko w aplikacji na telefon".into())
}

/// Jak `save_attachment`, ale do folderu modułu Pliki (`x-folder`)
/// i tylko w vaulcie, w którym zaczęto dodawanie (`x-root`).
#[tauri::command]
fn save_file(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> CmdResult<String> {
    let bytes = body_bytes(request.body())?;
    let header = |name: &str| header(&request, name);
    let (project, region, name) = (header("x-project")?, header("x-region")?, header("x-name")?);
    let (folder, root) = (header("x-folder")?, header("x-root")?);
    with_vault_at(&state, Some(&root), |v| v.save_file(&project, &region, &folder, &name, &bytes))
}

fn header(request: &tauri::ipc::Request<'_>, name: &str) -> CmdResult<String> {
    let raw = request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| format!("Brak nagłówka {name}"))?;
    Ok(percent_decode(raw))
}

/// Gdy WebView blokuje protokół `ipc:`, Tauri zamienia bajty na listę liczb.
fn body_bytes(body: &tauri::ipc::InvokeBody) -> CmdResult<std::borrow::Cow<'_, [u8]>> {
    match body {
        tauri::ipc::InvokeBody::Raw(bytes) => Ok(bytes.into()),
        tauri::ipc::InvokeBody::Json(value) => serde_json::from_value::<Vec<u8>>(value.clone())
            .map(Into::into)
            .map_err(|_| "Oczekiwano zawartości pliku".into()),
    }
}

/// Odczyt pliku z vaulta jako surowe bajty (UI robi z nich obrazek).
// Poza głównym wątkiem: duże zdjęcia nie mogą zatrzymywać okna.
#[tauri::command(async)]
fn read_file(state: State<'_, AppState>, path: String) -> CmdResult<tauri::ipc::Response> {
    with_vault(&state, |v| v.read_attachment(&path)).map(tauri::ipc::Response::new)
}

// --- Pliki ---

#[tauri::command]
fn list_files(state: State<'_, AppState>, project: String, region: String) -> CmdResult<FileList> {
    with_vault(&state, |v| v.list_files(&project, &region))
}

#[tauri::command]
fn ensure_file_note(state: State<'_, AppState>, path: String, root: Option<String>) -> CmdResult<ObjectData> {
    with_vault_at(&state, root.as_deref(), |v| v.ensure_file_note(&path).map(|o| o.to_data()))
}

#[tauri::command]
fn write_text_file(
    state: State<'_, AppState>,
    path: String,
    content: String,
    base: String,
    root: Option<String>,
) -> CmdResult<()> {
    with_vault_at(&state, root.as_deref(), |v| v.write_text_file(&path, &content, &base))
}

#[tauri::command]
fn file_uses(state: State<'_, AppState>, path: String) -> CmdResult<Vec<FileUse>> {
    with_vault(&state, |v| v.file_uses(&path))
}

#[tauri::command]
fn delete_file(state: State<'_, AppState>, path: String, root: Option<String>) -> CmdResult<()> {
    with_vault_at(&state, root.as_deref(), |v| v.delete_file(&path))
}

#[tauri::command]
fn create_folder(
    state: State<'_, AppState>,
    project: String,
    region: String,
    parent: String,
    name: String,
    root: String,
) -> CmdResult<String> {
    with_vault_at(&state, Some(&root), |v| v.create_folder(&project, &region, &parent, &name))
}

#[tauri::command]
fn rename_folder(
    state: State<'_, AppState>,
    project: String,
    region: String,
    folder: String,
    name: String,
    root: String,
) -> CmdResult<String> {
    with_vault_at(&state, Some(&root), |v| v.rename_folder(&project, &region, &folder, &name))
}

#[tauri::command]
fn delete_folder(
    state: State<'_, AppState>,
    project: String,
    region: String,
    folder: String,
    root: String,
) -> CmdResult<()> {
    with_vault_at(&state, Some(&root), |v| v.delete_folder(&project, &region, &folder))
}

#[tauri::command]
fn move_file(state: State<'_, AppState>, path: String, folder: String, root: String) -> CmdResult<String> {
    with_vault_at(&state, Some(&root), |v| v.move_file(&path, &folder))
}

#[tauri::command]
fn old_files(state: State<'_, AppState>, project: String, region: String) -> CmdResult<Vec<OldFile>> {
    with_vault(&state, |v| v.old_files(&project, &region))
}

#[tauri::command]
fn import_file(state: State<'_, AppState>, path: String, root: String) -> CmdResult<String> {
    with_vault_at(&state, Some(&root), |v| v.import_file(&path))
}

/// Otwiera plik w domyślnym programie (tylko bezpieczne typy).
#[tauri::command]
fn open_file(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let full = with_vault(&state, |v| v.openable_file(&path))?;
    reveal_in_file_manager(&full).map_err(|e| format!("Nie udało się otworzyć pliku: {e}"))
}

#[tauri::command]
fn reveal_file(state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let full = with_vault(&state, |v| v.region_file(&path))?;
    select_in_file_manager(&full).map_err(|e| format!("Nie udało się pokazać pliku: {e}"))
}

/// Dekodowanie "%C5%BC" → "ż" (nagłówki HTTP przenoszą tylko ASCII).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[tauri::command]
fn delete_object(
    state: State<'_, AppState>,
    path: String,
    id: Option<String>,
    root: String,
    drafts: String,
) -> CmdResult<()> {
    with_vault_at(&state, Some(&root), |v| v.delete_with_attachments(&v.locate(&path, id.as_deref())?, &drafts))
}

/// Obiekty, których plik nazywa się inaczej niż wynika z tytułu.
#[tauri::command(async)]
fn misnamed_objects(state: State<'_, AppState>) -> CmdResult<Vec<Misnamed>> {
    with_vault(&state, |v| v.misnamed())
}

#[tauri::command(async)]
fn fix_names(state: State<'_, AppState>, paths: Vec<String>, root: String) -> CmdResult<Vec<String>> {
    with_vault_at(&state, Some(&root), |v| Ok(v.fix_names(&paths)))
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
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(closing::menu).on_menu_event(|app, event| {
        if event.id() == closing::QUIT {
            closing::request(app);
        }
    });
    // Aktualizacje z GitHub Releases. Interfejs pyta przed instalacją
    // i najpierw zapisuje otwarte edytory. Telefon aktualizuje Obtainium.
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build()).plugin(tauri_plugin_process::init());
    // Skaner kodu parowania z ekranu komputera.
    #[cfg(mobile)]
    let builder = builder.plugin(tauri_plugin_barcode_scanner::init());
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_titanium::init())
        .manage(closing::Closing::default())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                closing::request(window.app_handle());
            }
        })
        .setup(|app| {
            let config_dir = app.path().app_config_dir()?;
            let files = Arc::new(Mutex::new(()));
            app.manage(Sync::new(app.handle(), files.clone()));
            app.manage(AppState {
                vault: Mutex::new(None),
                watcher: Mutex::new(None),
                mcp: AccessFile::new(config_dir.join("mcp.json")),
                vaults: Vaults::new(config_dir),
                files,
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            closing::close_started,
            closing::close_app,
            sync::sync_overview,
            sync::sync_pair,
            sync::sync_forget_server,
            sync::sync_vaults,
            sync::sync_create_code,
            sync::sync_link,
            sync::sync_unlink,
            sync::sync_reconnect,
            sync::sync_answer,
            sync::sync_now,
            sync::sync_download,
            sync::list_conflicts,
            sync::read_conflict,
            sync::resolve_conflict,
            sync::server_overview,
            sync::server_devices,
            sync::update_device,
            sync::revoke_device,
            sync::server_events,
            sync::server_history,
            sync::preview_version,
            sync::restore_version,
            open_vault,
            create_vault,
            vault_list,
            forget_vault,
            default_vault_location,
            icloud_dirs,
            vault_settings,
            update_vault_settings,
            trash_info,
            empty_trash,
            agents_md_current,
            refresh_agents_md,
            reveal,
            app_info,
            mcp::mcp_info,
            mcp::set_mcp_access,
            vault_summary,
            list_files,
            save_file,
            create_folder,
            rename_folder,
            delete_folder,
            move_file,
            old_files,
            import_file,
            ensure_file_note,
            write_text_file,
            file_uses,
            delete_file,
            open_file,
            reveal_file,
            list_objects,
            create_object,
            read_object,
            update_object,
            misnamed_objects,
            fix_names,
            delete_object,
            project_objects,
            list_project_level,
            create_project_level,
            search,
            list_canvases,
            create_canvas,
            read_canvas,
            write_canvas,
            rename_canvas,
            delete_canvas,
            create_project,
            create_region,
            update_container,
            set_archived,
            delete_container,
            backlinks,
            storage_places,
            find_storage_code,
            scan_storage_code,
            suggest_storage_code,
            save_attachment,
            read_file
        ])
        .build(tauri::generate_context!())
        .expect("błąd podczas uruchamiania TitaniumWorkshop")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<Sync>().shutdown();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::{body_bytes, is_internal, percent_decode, same_root};
    use std::path::Path;

    #[test]
    fn accepts_file_content_from_both_ipc_paths() {
        use tauri::ipc::InvokeBody;
        let bytes = vec![0, 127, 255];
        assert_eq!(*body_bytes(&InvokeBody::Raw(bytes.clone())).unwrap(), bytes);
        assert_eq!(*body_bytes(&InvokeBody::Json(serde_json::json!([0, 127, 255]))).unwrap(), bytes);
        for bad in [serde_json::json!([256]), serde_json::json!({ "0": 1 })] {
            assert!(body_bytes(&InvokeBody::Json(bad)).is_err());
        }
    }

    #[test]
    fn recognizes_the_vault_where_editing_started() {
        let open = Path::new("/Users/x/Vault A");
        assert!(same_root(open, "/Users/x/Vault A"));
        assert!(same_root(open, "/Users/x/Vault A/"));
        assert!(!same_root(open, "/Users/x/Vault B"));
    }

    #[test]
    fn working_files_do_not_refresh_the_app() {
        assert!(is_internal(Path::new("/v/.titanium/tmp/01ABC")));
        assert!(is_internal(Path::new("/v/.titanium/trash")));
        assert!(is_internal(Path::new("/v/.titanium/write.lock")));
        assert!(!is_internal(Path::new("/v/.titanium/conflicts/a/other.md")));
        assert!(!is_internal(Path::new("/v/projects/tmp/a.md")));
    }

    #[test]
    fn decodes_percent_encoding() {
        assert_eq!(percent_decode("Monta%C5%BC%20turbo.jpg"), "Montaż turbo.jpg");
        assert_eq!(percent_decode("bez-zmian"), "bez-zmian");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("a%zzb"), "a%zzb");
        assert_eq!(percent_decode("%41"), "A");
    }
}
