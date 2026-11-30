//! Synchronizacja TitaniumWorkshop: protokół, scalanie i silnik.
//!
//! Najważniejsza zasada: żadna zmiana nie ginie po cichu. Gdy wersji nie da
//! się bezpiecznie połączyć, zostają obie.
//!
//! Nie zależy od Tauri ani od konkretnej sieci. Silnik widzi dysk, serwer
//! i swój stan przez cechy `VaultFs`, `Remote` i `StateStore`. Protokół
//! i scalanie nie używają plików ani sieci.

pub mod api;
pub mod conflicts;
pub mod disk;
pub mod engine;
pub mod fs;
pub mod hash;
pub mod merge;
pub mod names;
pub mod path;
pub mod protocol;
pub mod state;
pub mod store;

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

pub use engine::{connect, reset, sync, vault_id, Approval, Paused, Report, SyncError, SyncResult};
pub use hash::Hash;
pub use path::{PathError, SyncPath};
