//! Rdzeń TitaniumWorkshop.
//!
//! Nie zależy od Tauri: ten sam kod posłuży aplikacji desktopowej,
//! przyszłemu `titanium-server` i ewentualnej wersji WASM.

pub mod error;
pub mod frontmatter;
pub mod model;
pub mod vault;

pub use error::{Error, Result};
pub use model::{new_id, Meta, Object, ObjectRef, ObjectType};
pub use vault::{
    ProjectSummary, RegionSummary, ScanError, ScanReport, Vault, VaultConfig, VaultSummary,
    DEFAULT_REGIONS,
};
