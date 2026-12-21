use thiserror::Error;

/// Unified error type returned by VirtMon core and platform backends.
#[derive(Debug, Error)]
pub enum VirtMonError {
    #[error("monitor not found: {0}")]
    MonitorNotFound(String),

    #[error("resolution preset not found: {0}")]
    PresetNotFound(String),

    #[error("invalid monitor configuration: {0}")]
    InvalidConfig(String),

    #[error("backend '{backend}' is unavailable: {reason}")]
    BackendUnavailable { backend: String, reason: String },

    #[error("backend '{backend}' does not support operation: {operation}")]
    UnsupportedOperation { backend: String, operation: String },

    #[error("driver or system requirement missing: {0}")]
    MissingRequirement(String),

    #[error("platform error: {0}")]
    Platform(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, VirtMonError>;
