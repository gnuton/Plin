use std::io;
use std::path::PathBuf;

use thiserror::Error;

/// Shared error type for Plin libraries and binaries.
#[derive(Debug, Error)]
pub enum PlinError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("refusing symlink path: {path}")]
    SymlinkRejected { path: PathBuf },
    #[error("invalid path {path}: {reason}")]
    InvalidPath { path: PathBuf, reason: String },
    #[error("invalid EDID fingerprint: {0}")]
    InvalidEdid(String),
    #[error("invalid table id: {0}")]
    InvalidTableId(String),
    #[error("invalid display role: {0}")]
    InvalidDisplayRole(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
}

impl PlinError {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn invalid_path(path: impl Into<PathBuf>, reason: impl Into<String>) -> Self {
        Self::InvalidPath {
            path: path.into(),
            reason: reason.into(),
        }
    }
}

/// Convenience result alias using [`PlinError`].
pub type Result<T> = std::result::Result<T, PlinError>;
