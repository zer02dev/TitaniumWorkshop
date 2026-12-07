//! Rdzeń TitaniumWorkshop.
//!
//! Nie zależy od Tauri: ten sam kod posłuży aplikacji desktopowej,
//! przyszłemu `titanium-server` i ewentualnej wersji WASM.

pub mod attachments;
pub mod canvas;
pub mod error;
pub mod files;
pub mod frontmatter;
pub mod fsutil;
pub mod links;
pub mod model;
pub mod naming;
pub mod projects;
pub mod search;
pub mod settings;
pub mod storage;
pub mod store;
pub mod vault;

pub use canvas::CanvasInfo;
pub use error::{Error, Result};
pub use files::{FileInfo, FileList, FileUse, OldFile};
pub use model::{new_id, Meta, Object, ObjectBase, ObjectData, ObjectPatch, ObjectRef, ObjectType};
pub use naming::Misnamed;
pub use search::SearchHit;
pub use settings::{SettingsPatch, TrashInfo, VaultSettings, MODULE_KEYS};
pub use storage::{CodeMatch, CODE_ALPHABET};
pub use store::slugify;
pub use vault::{
    ProjectSummary, RegionSummary, ScanError, ScanReport, TaskStatus, Vault, VaultConfig, VaultSummary,
    DEFAULT_REGIONS, DEFAULT_TASK_STATUSES,
};
