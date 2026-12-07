//! Ustawienia dostępu AI (MCP) i polecenie, którym program AI uruchamia
//! aplikację jako serwer. Sam serwer jest w `titanium-mcp`.

use crate::{with_vault_at, AppState, CmdResult};
use serde::Serialize;
use tauri::State;
use titanium_core::Vault;
use titanium_mcp::{Access, AccessFile};

#[derive(Serialize)]
pub struct McpInfo {
    #[serde(flatten)]
    access: Access,
    /// Nazwa serwera w programie AI, osobna dla każdego vaulta.
    name: String,
    command: String,
    args: Vec<String>,
    /// Aplikacja działa z miejsca, które wkrótce zniknie.
    temporary: bool,
}

/// Program AI uruchamia aplikację jako serwer tylko na komputerze.
#[cfg(mobile)]
fn info(_: &AccessFile, _: &Vault) -> titanium_core::Result<McpInfo> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "dostęp AI (MCP) działa tylko na komputerze").into())
}

#[cfg(desktop)]
fn info(file: &AccessFile, vault: &Vault) -> titanium_core::Result<McpInfo> {
    use std::path::PathBuf;
    use titanium_core::slugify;
    // AppImage działa z tymczasowego folderu. Stałą ścieżkę podaje w `APPIMAGE`.
    let command = match std::env::var_os("APPIMAGE") {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()?,
    };
    let command = command.to_string_lossy().into_owned();
    // macOS uruchamia tak aplikacje spoza folderu Programy albo z obrazu DMG.
    let temporary = command.contains("/AppTranslocation/") || command.starts_with("/Volumes/");
    let root = std::fs::canonicalize(vault.root())?;
    let folder = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(McpInfo {
        access: file.get(vault),
        name: format!("titanium-{}", slugify(&folder)),
        command,
        args: vec![
            "mcp".into(),
            "--vault".into(),
            root.to_string_lossy().into_owned(),
            "--settings".into(),
            file.path().to_string_lossy().into_owned(),
        ],
        temporary,
    })
}

#[tauri::command]
pub fn mcp_info(state: State<'_, AppState>, root: String) -> CmdResult<McpInfo> {
    with_vault_at(&state, Some(&root), |v| info(&state.mcp, v))
}

/// Działa od następnego wywołania, także w już połączonym programie AI.
#[tauri::command]
pub fn set_mcp_access(state: State<'_, AppState>, root: String, access: Access) -> CmdResult<McpInfo> {
    with_vault_at(&state, Some(&root), |v| {
        // Na telefonie `info` zwraca błąd, więc niczego nie zapisujemy.
        info(&state.mcp, v)?;
        state.mcp.set(v, access)?;
        info(&state.mcp, v)
    })
}
