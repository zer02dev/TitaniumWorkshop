use std::path::PathBuf;
use titanium_core::{Vault, VaultSummary};

/// Otwiera vault i zwraca podsumowanie dla UI.
#[tauri::command]
async fn open_vault(path: String) -> Result<VaultSummary, String> {
    let path = expand_home(&path);
    Vault::open(&path)
        .and_then(|v| v.summary())
        .map_err(|e| e.to_string())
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
        .invoke_handler(tauri::generate_handler![open_vault, example_vault_path])
        .run(tauri::generate_context!())
        .expect("błąd podczas uruchamiania TitaniumWorkshop");
}
