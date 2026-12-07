use serde::{Deserialize, Serialize};
use tauri::plugin::PluginHandle;
use tauri::Runtime;

/// Tokeny zaszyfrowane kluczem z Android Keystore. Klucz nie opuszcza
/// magazynu systemu, a zaszyfrowane dane leżą w prywatnej pamięci aplikacji.
pub struct Tokens<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct Key<'a> {
    key: &'a str,
}

#[derive(Serialize)]
struct Save<'a> {
    key: &'a str,
    value: &'a str,
}

#[derive(Deserialize)]
struct Loaded {
    value: Option<String>,
}

#[derive(Deserialize)]
struct Done {}

impl<R: Runtime> Tokens<R> {
    pub(crate) fn new(handle: PluginHandle<R>) -> Self {
        Self(handle)
    }

    /// Czeka na odpowiedź Androida, więc nie wolno wołać z głównego wątku.
    pub fn save(&self, key: &str, value: &str) -> Result<(), String> {
        self.0.run_mobile_plugin::<Done>("save", Save { key, value }).map(drop).map_err(unavailable)
    }

    pub fn load(&self, key: &str) -> Result<Option<String>, String> {
        self.0.run_mobile_plugin::<Loaded>("load", Key { key }).map(|l| l.value).map_err(unavailable)
    }

    pub fn delete(&self, key: &str) -> Result<(), String> {
        self.0.run_mobile_plugin::<Done>("delete", Key { key }).map(drop).map_err(unavailable)
    }
}

fn unavailable(e: impl std::fmt::Display) -> String {
    format!("Magazyn kluczy telefonu jest niedostępny: {e}. Token nie zostanie zapisany w zwykłym pliku.")
}

/// Odczyt tekstu ze zdjęcia na telefonie (ML Kit z modelem w aplikacji).
pub struct TextReader<R: Runtime>(PluginHandle<R>);

#[derive(Serialize)]
struct Image<'a> {
    path: &'a str,
}

#[derive(Deserialize)]
struct Lines {
    lines: Vec<String>,
}

impl<R: Runtime> TextReader<R> {
    pub(crate) fn new(handle: PluginHandle<R>) -> Self {
        Self(handle)
    }

    /// Linie tekstu ze zdjęcia w pliku `path`. Nie wołać z głównego wątku.
    pub fn read(&self, path: &str) -> Result<Vec<String>, String> {
        self.0
            .run_mobile_plugin::<Lines>("recognizeText", Image { path })
            .map(|l| l.lines)
            .map_err(|e| e.to_string())
    }
}
