//! Żądania i odpowiedzi HTTP, wspólne dla serwera i klienta (`/api/v1`).

use crate::hash::Hash;
use crate::path::SyncPath;
use crate::protocol::{Blob, Entry, Op, OpResult, Version};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Główna wersja API. Inna wersja zatrzymuje synchronizację.
pub const API_VERSION: u32 = 1;
/// Najwięcej operacji lub treści w jednym żądaniu.
pub const MAX_ITEMS: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Info {
    pub api: u32,
    pub version: String,
    /// Największy plik, jaki przyjmie serwer.
    pub max_blob: u64,
}

/// Powód błędu, po którym klient wybiera reakcję.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// Nieznany token albo urządzenie odłączone.
    Unauthorized,
    Forbidden,
    NotFound,
    BadRequest,
    UnsupportedApi,
    HistoryMismatch,
    BlobMismatch,
    BlobRejected,
    BlobNotFound,
    NoSpace,
    /// Zły, użyty albo wygasły kod parowania (celowo bez rozróżnienia).
    InvalidCode,
    TooManyAttempts,
    LastAdmin,
    Internal,
    /// Kod z nowszej wersji serwera.
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: ErrorCode,
    pub message: String,
}

// --- Synchronizacja ---

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangesQuery {
    pub cursor_seq: u64,
    pub cursor_chain: Hash,
    pub tip_seq: u64,
    pub tip_chain: Hash,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingRequest {
    pub blobs: Vec<Blob>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingResponse {
    pub missing: Vec<Hash>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UploadQuery {
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushRequest {
    pub tip: Version,
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<OpResult>,
}

// --- Urządzenia ---

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Wszystkie vaulty i panel.
    Admin,
    /// Tylko wskazane vaulty.
    Member,
}

/// Token tworzy urządzenie, a serwer dostaje tylko jego skrót. Dzięki temu
/// po utracie odpowiedzi można powtórzyć to samo żądanie.
#[derive(Clone, Serialize, Deserialize)]
pub struct PairRequest {
    pub code_id: String,
    pub secret: String,
    pub token_hash: Hash,
    pub device_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Me {
    pub device_id: String,
    pub name: String,
    pub role: Role,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub role: Role,
    /// Vaulty urządzenia z rolą `member`.
    pub vaults: Vec<String>,
    pub created_ms: i64,
    pub last_seen_ms: Option<i64>,
    /// Kiedy odłączono urządzenie.
    pub revoked_ms: Option<i64>,
}

/// Zmiana urządzenia: pola `None` zostają bez zmian.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateDevice {
    pub name: Option<String>,
    pub role: Option<Role>,
    pub vaults: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatePairing {
    pub role: Role,
    #[serde(default)]
    pub vaults: Vec<String>,
}

/// Dane jednorazowego kodu. Adres i odcisk klucza dodaje ten, kto go pokazuje.
#[derive(Clone, Serialize, Deserialize)]
pub struct Pairing {
    pub code_id: String,
    pub secret: String,
    pub expires_ms: i64,
}

/// Kod do przepisania na nowe urządzenie:
/// `titanium://<adres>/#<odcisk>.<id>.<sekret>`.
#[derive(Clone, PartialEq, Eq)]
pub struct PairingCode {
    /// `host:port`
    pub address: String,
    /// SHA-256 klucza publicznego serwera.
    pub fingerprint: Hash,
    pub code_id: String,
    pub secret: String,
}

impl fmt::Display for PairingCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "titanium://{}/#{}.{}.{}", self.address, self.fingerprint, self.code_id, self.secret)
    }
}

impl FromStr for PairingCode {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        const BAD: &str = "niepoprawny kod parowania";
        let (address, rest) = s.trim().strip_prefix("titanium://").and_then(|s| s.split_once("/#")).ok_or(BAD)?;
        let [fingerprint, code_id, secret] = rest.split('.').collect::<Vec<_>>()[..] else {
            return Err(BAD);
        };
        let plain = |s: &str| !s.is_empty() && s.len() <= 100 && s.bytes().all(|b| b.is_ascii_alphanumeric());
        if !valid_address(address) || !plain(code_id) || !plain(secret) {
            return Err(BAD);
        }
        Ok(Self {
            address: address.into(),
            fingerprint: Hash::try_from(fingerprint.to_string()).map_err(|_| BAD)?,
            code_id: code_id.into(),
            secret: secret.into(),
        })
    }
}

/// `host:port`, `1.2.3.4:port` albo `[ipv6]:port`, bez niczego więcej.
pub fn valid_address(address: &str) -> bool {
    let Some((host, port)) = address.rsplit_once(':') else {
        return false;
    };
    let host_ok = match host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        Some(v6) => v6.parse::<std::net::Ipv6Addr>().is_ok(),
        None => {
            !host.is_empty()
                && host.len() <= 253
                && host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        }
    };
    host_ok && port.bytes().all(|b| b.is_ascii_digit()) && port.parse::<u16>().is_ok_and(|p| p > 0)
}

// --- Vaulty i panel ---

/// Identyfikator vaulta jest też nazwą folderu na serwerze.
pub fn valid_vault_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateVault {
    /// `id` z `.titanium/vault.toml`.
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultInfo {
    pub id: String,
    pub name: String,
    pub created_ms: i64,
    /// Bieżące pliki.
    pub files: u64,
    pub bytes: u64,
    /// Wszystkie wersje razem (powtórzona treść liczy się raz).
    pub history_bytes: u64,
    pub tip: Version,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryQuery {
    /// Tylko wersje tej ścieżki.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<SyncPath>,
    /// Tylko wpisy starsze niż ten numer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub entry: Entry,
    pub device_name: Option<String>,
}

/// Przywrócenie starszej wersji jako nowej zmiany. Historia zostaje.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreRequest {
    pub op_id: String,
    pub path: SyncPath,
    /// Numer wpisu z treścią do przywrócenia.
    pub seq: u64,
    /// Bieżąca wersja, którą widział użytkownik.
    pub parent: Version,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EventsQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<i64>,
}

/// Zdarzenie w dzienniku serwera. Bez treści plików i tokenów.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventInfo {
    pub id: i64,
    pub time_ms: i64,
    pub kind: String,
    /// Urządzenie, które wywołało zdarzenie (brak = serwer lub polecenie).
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskSpace {
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    pub version: String,
    pub started_ms: i64,
    pub now_ms: i64,
    /// Dysk z danymi vaultów i dysk z bazą. Brak = nieznane.
    pub data_disk: Option<DiskSpace>,
    pub state_disk: Option<DiskSpace>,
    /// Poniżej tylu wolnych bajtów serwer nie przyjmuje nowych treści.
    pub reserve: u64,
    /// Ostatni udany eksport bazy.
    pub export_ms: Option<i64>,
    pub export_error: Option<String>,
    /// Problemy z czytelną kopią plików.
    pub mirror_errors: Vec<String>,
    /// Stan komputera ze skryptu systemowego. Brak lub starsze niż 30 minut
    /// = nieznane, nigdy „w porządku”.
    pub host: Option<serde_json::Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_code_round_trip() {
        for address in ["192.168.1.10:8443", "serwer.local:443", "[fd00::1]:8443"] {
            let code = PairingCode {
                address: address.into(),
                fingerprint: Hash::of(b"klucz"),
                code_id: "01ABC".into(),
                secret: "0123abcd".into(),
            };
            assert!(format!(" {code}\n").parse() == Ok(code));
        }
    }

    #[test]
    fn bad_codes_are_rejected() {
        let f = Hash::of(b"");
        for bad in [
            String::new(),
            format!("https://a:1/#{f}.a.b"),
            format!("titanium://a/#{f}.a.b"),
            format!("titanium://a:0/#{f}.a.b"),
            format!("titanium://a:+1/#{f}.a.b"),
            format!("titanium://user@a:1/#{f}.a.b"),
            format!("titanium://a/x:1/#{f}.a.b"),
            format!("titanium://[x]:1/#{f}.a.b"),
            format!("titanium://a:1/#{f}.a"),
            format!("titanium://a:1/#{f}.a.b.c"),
            format!("titanium://a:1/#{f}..b"),
            "titanium://a:1/#abc.a.b".into(),
        ] {
            assert!(bad.parse::<PairingCode>().is_err(), "{bad}");
        }
    }

    #[test]
    fn vault_ids_are_safe_folder_names() {
        assert!(valid_vault_id("01J9ZK3V8M2Q4R6T8W0Y2A4C6E"));
        for bad in ["", "..", "a/b", ".server", "a b", "ą", &"a".repeat(65)] {
            assert!(!valid_vault_id(bad), "{bad}");
        }
    }

    #[test]
    fn unknown_error_codes_are_tolerated() {
        let body: ErrorBody = serde_json::from_str(r#"{"error":"nowy_kod","message":"x"}"#).unwrap();
        assert_eq!(body.error, ErrorCode::Unknown);
    }
}
