//! Panel „Serwer”. Uprawnienia sprawdza serwer, a nie aplikacja.

use super::{text, Agent, Result};
use crate::{Client, Error, HttpRemote};
use serde::Serialize;
use std::io::{self, Write};
use titanium_sync::api::*;
use titanium_sync::protocol::{OpResult, Remote, Version};
use titanium_sync::{Hash, SyncPath};
use ulid::Ulid;

/// Większych plików nie pokazujemy w podglądzie.
const MAX_PREVIEW: u64 = 1024 * 1024;

/// Treść starszej wersji. `text` = `None` dla plików binarnych i dużych.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Preview {
    pub size: u64,
    pub text: Option<String>,
}

impl Agent {
    pub fn server_overview(&self) -> Result<Overview> {
        self.client()?.overview().map_err(text)
    }

    pub fn devices(&self) -> Result<Vec<DeviceInfo>> {
        self.client()?.devices().map_err(text)
    }

    pub fn update_device(&self, id: &str, change: &UpdateDevice) -> Result<DeviceInfo> {
        if self.is_me(id)? && change.role.is_some_and(|role| role != Role::Admin) {
            return Err("Nie możesz odebrać uprawnień administratora urządzeniu, którego używasz".into());
        }
        self.client()?.update_device(id, change).map_err(text)
    }

    pub fn revoke_device(&self, id: &str) -> Result<()> {
        if self.is_me(id)? {
            return Err("Nie możesz odłączyć urządzenia, którego używasz. Zrób to z innego administratora.".into());
        }
        self.client()?.revoke_device(id).map_err(text)
    }

    fn is_me(&self, id: &str) -> Result<bool> {
        Ok(self.server()?.me.device_id == id)
    }

    pub fn server_events(&self, before: Option<i64>) -> Result<Vec<EventInfo>> {
        self.client()?.events(&EventsQuery { before }).map_err(text)
    }

    /// Wpisy od najnowszych, dla całego vaulta albo jednego pliku.
    pub fn history(&self, vault: &str, query: &HistoryQuery) -> Result<Vec<HistoryItem>> {
        self.client()?.history(vault, query).map_err(text)
    }

    /// Podgląd wersji pliku. Treść musi zgadzać się z historią.
    pub fn preview(&self, vault: &str, path: &SyncPath, seq: u64) -> Result<Preview> {
        let client = self.client()?;
        let blob = version(&client, vault, path, seq)?.entry.op.blob.ok_or("W tej wersji plik jest usunięty")?;
        if blob.size > MAX_PREVIEW {
            return Ok(Preview { size: blob.size, text: None });
        }
        let mut content = Limited(Vec::new());
        HttpRemote::new(client, vault).get_blob(&blob.hash, &mut content).map_err(text)?;
        let Limited(content) = content;
        if content.len() as u64 != blob.size || Hash::of(&content) != blob.hash {
            return Err("Treść z serwera nie zgadza się z historią".into());
        }
        let text = String::from_utf8(content).ok().filter(|t| !t.contains('\0'));
        Ok(Preview { size: blob.size, text })
    }

    /// Przywraca starszą wersję jako nową zmianę. `parent` to bieżąca wersja,
    /// którą widział użytkownik: nowsza zmiana zatrzyma przywracanie.
    pub fn restore_version(&self, vault: &str, path: &SyncPath, seq: u64, parent: &Version) -> Result<()> {
        let client = self.client()?;
        let request =
            RestoreRequest { op_id: Ulid::new().to_string(), path: path.clone(), seq, parent: parent.clone() };
        let result = match client.restore(vault, &request) {
            // Odpowiedź mogła zginąć. Ta sama operacja nie wykona się dwa razy.
            Err(Error::Offline(_)) => client.restore(vault, &request),
            result => result,
        };
        match result.map_err(text)? {
            OpResult::Accepted { .. } => {
                // Zmiana dotrze też sygnałem z serwera, o ile vault jest otwarty.
                self.sync_now();
                Ok(())
            }
            OpResult::Stale => Err("Ten plik ma już nowszą wersję. Sprawdź historię jeszcze raz.".into()),
            OpResult::MissingBlob => Err("Na serwerze brakuje treści tej wersji".into()),
            OpResult::Rejected { reason } => Err(reason),
        }
    }
}

fn version(client: &Client, vault: &str, path: &SyncPath, seq: u64) -> Result<HistoryItem> {
    let query = HistoryQuery { path: Some(path.clone()), before: seq.checked_add(1) };
    let found = client.history(vault, &query).map_err(text)?.into_iter().next();
    found.filter(|h| h.entry.version.seq == seq).ok_or_else(|| "Nie ma takiej wersji pliku".into())
}

/// Nie przyjmie więcej, niż pokazujemy, nawet gdy serwer wyśle za dużo.
struct Limited(Vec<u8>);

impl Write for Limited {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if (self.0.len() + buf.len()) as u64 > MAX_PREVIEW {
            return Err(io::Error::other("serwer wysłał więcej danych, niż powinien"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
