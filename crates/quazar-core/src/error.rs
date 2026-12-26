//! Error types for `quazar-core`.

use std::path::PathBuf;

/// Convenient result alias used throughout the crate.
pub type Result<T> = std::result::Result<T, QuazarError>;

/// All errors that can be produced by the core.
#[derive(Debug, thiserror::Error)]
pub enum QuazarError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("YAML error: {0}")]
    Yaml(#[from] serde_yaml::Error),

    #[error("TOML serialization error: {0}")]
    TomlSer(#[from] toml::ser::Error),

    #[error("TOML parse error: {0}")]
    TomlDe(#[from] toml::de::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("ZIP error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("already exists: {0}")]
    AlreadyExists(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("attachment rejected: {0}")]
    Attachment(String),

    #[error("password error: {0}")]
    Password(String),

    #[error("backup error: {0}")]
    Backup(String),

    #[error("invalid path: {0}")]
    InvalidPath(PathBuf),

    #[error("corrupt data: {0}")]
    Corrupt(String),
}
