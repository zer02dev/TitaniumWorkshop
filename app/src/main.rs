// Bez okna konsoli na Windowsie w wersji release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    // Program AI uruchamia aplikację jako serwer MCP: bez okna i bez Tauri.
    if let Some(code) = titanium_mcp::start(std::env::args_os().skip(1)) {
        return code;
    }
    titanium_workshop_lib::run();
    ExitCode::SUCCESS
}
