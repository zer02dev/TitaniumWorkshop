//! Serwer synchronizacji TitaniumWorkshop.
//!
//! Źródłem prawdy są dziennik w bazie SQLite i treści plików. Zmianę
//! potwierdzamy dopiero, gdy jedno i drugie jest trwale zapisane.

pub mod backup;
pub mod db;
pub mod error;
pub mod http;
pub mod mirror;
pub mod storage;
pub mod tls;

pub use error::{Error, Result};
