//! Zamykanie aplikacji: najpierw interfejs zapisuje otwarte edytory.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

/// Tyle czekamy, aż interfejs odpowie, że zaczął zapisywać. Bez tego okna,
/// które przestało działać, nie dałoby się zamknąć.
const NO_ANSWER: Duration = Duration::from_secs(3);

/// Interfejs potwierdził ostatnią prośbę o zamknięcie.
#[derive(Default)]
pub struct Closing(AtomicBool);

/// Prosi interfejs o zapisanie zmian i zamknięcie aplikacji.
pub fn request(app: &AppHandle) {
    app.state::<Closing>().0.store(false, Ordering::SeqCst);
    let _ = app.emit("close-requested", ());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(NO_ANSWER);
        if !app.state::<Closing>().0.load(Ordering::SeqCst) {
            app.exit(0);
        }
    });
}

#[tauri::command]
pub fn close_started(closing: tauri::State<'_, Closing>) {
    closing.0.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub fn close_app(app: AppHandle) {
    app.exit(0);
}

/// Na macOS zwykłe „Zakończ” (⌘Q) kończy program bez pytania okna, więc
/// zastępujemy je własnym. Zakończenie z Docka i wylogowanie nadal omijają
/// tę drogę: chroni przed nimi zapis w trakcie pisania.
#[cfg(target_os = "macos")]
pub fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{Menu, MenuItem};
    let menu = Menu::default(app)?;
    if let Some(first) = menu.items()?.first().and_then(|item| item.as_submenu().cloned()) {
        let last = first.items()?.len().saturating_sub(1);
        first.remove_at(last)?;
        let title = format!("Zakończ {}", app.package_info().name);
        first.append(&MenuItem::with_id(app, QUIT, title, true, Some("CmdOrCtrl+Q"))?)?;
    }
    Ok(menu)
}

#[cfg(target_os = "macos")]
pub const QUIT: &str = "quit-after-saving";
