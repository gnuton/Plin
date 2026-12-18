use std::io;
use std::path::PathBuf;

use plin_config::{ConfigError, ConfigStoreError, ResolveError};
use plin_core::PlinError;
use plin_display::DisplayError;
use plin_open_tables::FeedError;
use plin_runtime::RuntimeError;
use plin_vpx::VpxError;
use thiserror::Error;

/// Errors produced by the `plind` library and binary.
#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("{message}")]
    InvalidInput { code: &'static str, message: String },
    #[error("{message}")]
    NotFound { message: String },
    #[error("{message}")]
    Conflict { message: String },
    #[error("{message}")]
    Forbidden { message: String },
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Plin(#[from] PlinError),
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    ConfigStore(#[from] ConfigStoreError),
    #[error(transparent)]
    Resolve(#[from] ResolveError),
    #[error(transparent)]
    Runtime(#[from] RuntimeError),
    #[error(transparent)]
    Vpx(#[from] VpxError),
    #[error(transparent)]
    Display(#[from] DisplayError),
    #[error(transparent)]
    Feed(#[from] FeedError),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("archive error: {message}")]
    Archive { message: String },
    #[error("diagnostics error: {message}")]
    Diagnostics { message: String },
}

impl DaemonError {
    pub fn invalid(code: &'static str, message: impl Into<String>) -> Self {
        Self::InvalidInput {
            code,
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound {
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict {
            message: message.into(),
        }
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::Forbidden {
            message: message.into(),
        }
    }

    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::InvalidInput { code, .. } => code,
            Self::NotFound { .. } => "not_found",
            Self::Conflict { .. } => "conflict",
            Self::Forbidden { .. } => "forbidden",
            Self::Io { .. } => "io",
            Self::Plin(error) => match error {
                PlinError::Io { .. } => "io",
                PlinError::SymlinkRejected { .. } => "symlink_rejected",
                PlinError::InvalidPath { .. } => "invalid_path",
                PlinError::InvalidEdid(_) => "invalid_edid",
                PlinError::InvalidTableId(_) => "invalid_table_id",
                PlinError::InvalidDisplayRole(_) => "invalid_display_role",
                PlinError::Unsupported(_) => "unsupported",
            },
            Self::Config(error) => error.kind(),
            Self::ConfigStore(error) => match error {
                ConfigStoreError::Config(inner) => inner.kind(),
                ConfigStoreError::RecoveryFailed { .. } => "recovery_failed",
            },
            Self::Resolve(_) => "resolve",
            Self::Runtime(_) => "runtime",
            Self::Vpx(_) => "vpx",
            Self::Display(_) => "display",
            Self::Feed(error) => error.kind(),
            Self::Json(_) => "json",
            Self::Archive { .. } => "archive",
            Self::Diagnostics { .. } => "diagnostics",
        }
    }
}

impl From<io::Error> for DaemonError {
    fn from(source: io::Error) -> Self {
        Self::Io {
            path: PathBuf::from("<io>"),
            source,
        }
    }
}
