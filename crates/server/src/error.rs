//! Błędy serwera. Szczegóły błędów wewnętrznych trafiają tylko do logu.

use std::fmt;
use std::io;
use titanium_sync::api::ErrorCode;

#[derive(Debug)]
pub enum Error {
    /// Błąd, który można pokazać klientowi.
    Api(ErrorCode, String),
    Internal(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn api(code: ErrorCode, message: impl Into<String>) -> Self {
        Self::Api(code, message.into())
    }

    pub fn bad(message: impl Into<String>) -> Self {
        Self::api(ErrorCode::BadRequest, message)
    }

    pub fn not_found() -> Self {
        Self::api(ErrorCode::NotFound, "nie znaleziono")
    }

    pub fn no_space() -> Self {
        Self::api(ErrorCode::NoSpace, "na serwerze kończy się miejsce")
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Api(code, _) => *code,
            Self::Internal(_) => ErrorCode::Internal,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Api(_, message) | Self::Internal(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e.sqlite_error_code() {
            Some(rusqlite::ErrorCode::DiskFull) => Self::no_space(),
            _ => Self::Internal(format!("baza: {e}")),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => Self::no_space(),
            _ => Self::Internal(format!("pliki: {e}")),
        }
    }
}
