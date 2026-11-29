use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("plik nie zaczyna się od frontmattera YAML (---)")]
    MissingFrontmatter,

    #[error("błąd YAML: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("błąd odczytu vault.toml: {0}")]
    TomlDe(#[from] toml::de::Error),

    #[error("błąd zapisu vault.toml: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("błąd I/O: {0}")]
    Io(#[from] std::io::Error),

    #[error("to nie jest vault TitaniumWorkshop (brak .titanium/vault.toml): {}", .0.display())]
    NotAVault(PathBuf),

    #[error("vault już istnieje: {}", .0.display())]
    VaultExists(PathBuf),

    #[error("niedozwolona ścieżka: {0}")]
    InvalidPath(String),

    /// Wartość na dysku jest inna niż ta, od której zaczęto edycję.
    /// UI rozpoznaje ten błąd po początku komunikatu (`isConflict` w `api.ts`).
    #[error("konflikt zapisu: {0}")]
    Conflict(String),

    #[error("niepoprawne dane: {0}")]
    InvalidInput(String),
}

pub type Result<T> = std::result::Result<T, Error>;
