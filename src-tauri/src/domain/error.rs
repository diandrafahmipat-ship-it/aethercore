use serde::Serialize;
use thiserror::Error;

/// Domain-level error taxonomy across all AetherCore layers.
/// Production code MUST propagate typed errors rather than panicking.
#[derive(Debug, Error)]
pub enum DomainError {
    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Resource not found: {0}")]
    NotFound(String),

    #[error("State conflict: {0}")]
    Conflict(String),

    #[error("Security violation: {0}")]
    Security(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Storage error: {0}")]
    Storage(String),

    #[error("Network/API error: {0}")]
    Network(String),

    #[error("Process error: {0}")]
    Process(String),

    #[error("Configuration parse/write error: {0}")]
    Config(String),

    #[error("Backup error: {0}")]
    Backup(String),

    #[error("Cloud authentication/sync error: {0}")]
    Cloud(String),

    #[error("Archive integrity error: {0}")]
    Archive(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

pub type DomainResult<T> = Result<T, DomainError>;

/// User-facing serialized IPC error returned to the Tauri frontend.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IpcError {
    pub code: String,
    pub message: String,
}

impl From<DomainError> for IpcError {
    fn from(err: DomainError) -> Self {
        let code = match &err {
            DomainError::Validation(_) => "VALIDATION_ERROR",
            DomainError::NotFound(_) => "NOT_FOUND",
            DomainError::Conflict(_) => "STATE_CONFLICT",
            DomainError::Security(_) => "SECURITY_VIOLATION",
            DomainError::Io(_) => "IO_ERROR",
            DomainError::Storage(_) => "STORAGE_ERROR",
            DomainError::Network(_) => "NETWORK_ERROR",
            DomainError::Process(_) => "PROCESS_ERROR",
            DomainError::Config(_) => "CONFIG_ERROR",
            DomainError::Backup(_) => "BACKUP_ERROR",
            DomainError::Cloud(_) => "CLOUD_ERROR",
            DomainError::Archive(_) => "ARCHIVE_ERROR",
            DomainError::Internal(_) => "INTERNAL_ERROR",
        };
        Self {
            code: code.to_string(),
            message: err.to_string(),
        }
    }
}
