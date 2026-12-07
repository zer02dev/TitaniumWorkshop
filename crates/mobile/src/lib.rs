//! Funkcje telefonu, których nie da się zrobić w samym Ruście.
//!
//! Na Androidzie: token urządzenia w magazynie kluczy systemu (Android
//! Keystore) i odczyt tekstu ze zdjęcia (ML Kit, offline). Na komputerze wtyczka nic nie robi, bo token trzyma systemowy
//! magazyn haseł przez `keyring`.

use tauri::plugin::{Builder, TauriPlugin};
use tauri::Runtime;

#[cfg(target_os = "android")]
mod android;

#[cfg(target_os = "android")]
pub use android::{TextReader, Tokens};

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("titanium")
        .setup(|_app, _api| {
            #[cfg(target_os = "android")]
            {
                use tauri::Manager;
                let handle = _api.register_android_plugin("app.titaniumworkshop.plugin", "TitaniumPlugin")?;
                _app.manage(TextReader::new(handle.clone()));
                _app.manage(Tokens::new(handle));
            }
            Ok(())
        })
        .build()
}
