use std::fmt;
use std::io;
use std::path::PathBuf;

use serde::Serialize;
use thiserror::Error;

use plin_core::{DisplayRole, PlinError};

/// A single typed configuration validation problem, identified by its
/// configuration field path (for example `profiles.cabinet.displays[0].scale`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ValidationIssue {
    pub path: String,
    pub message: String,
}

impl ValidationIssue {
    pub fn new(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ValidationIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// Errors produced when loading, parsing, validating, or serializing config.
#[derive(Debug)]
pub enum ConfigError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Toml {
        path: PathBuf,
        source: toml::de::Error,
    },
    InvalidUtf8 {
        path: PathBuf,
        message: String,
    },
    Validation(Vec<ValidationIssue>),
    SymlinkRejected {
        path: PathBuf,
    },
    InvalidPath {
        path: PathBuf,
        reason: String,
    },
    Serialize {
        message: String,
    },
    Core(PlinError),
}

impl ConfigError {
    /// Stable machine-readable error kind for JSON output and tests.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Io { .. } => "io",
            Self::Toml { .. } => "toml",
            Self::InvalidUtf8 { .. } => "invalid_utf8",
            Self::Validation(_) => "validation",
            Self::SymlinkRejected { .. } => "symlink",
            Self::InvalidPath { .. } => "invalid_path",
            Self::Serialize { .. } => "serialize",
            Self::Core(_) => "core",
        }
    }

    /// Returns validation issues when this is a validation error.
    pub fn issues(&self) -> &[ValidationIssue] {
        match self {
            Self::Validation(issues) => issues,
            _ => &[],
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "I/O error at {}: {source}", path.display()),
            Self::Toml { path, source } => {
                write!(f, "TOML parse error in {}: {source}", path.display())
            }
            Self::InvalidUtf8 { path, message } => {
                write!(
                    f,
                    "configuration {} is not valid UTF-8: {message}",
                    path.display()
                )
            }
            Self::Validation(issues) => {
                write!(f, "configuration validation failed")?;
                for issue in issues {
                    write!(f, "; {issue}")?;
                }
                Ok(())
            }
            Self::SymlinkRejected { path } => {
                write!(f, "refusing symlink configuration path: {}", path.display())
            }
            Self::InvalidPath { path, reason } => {
                write!(f, "invalid configuration path {}: {reason}", path.display())
            }
            Self::Serialize { message } => {
                write!(f, "failed to serialize configuration: {message}")
            }
            Self::Core(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Toml { source, .. } => Some(source),
            Self::Core(error) => Some(error),
            _ => None,
        }
    }
}

impl From<PlinError> for ConfigError {
    fn from(error: PlinError) -> Self {
        match error {
            PlinError::Io { path, source } => Self::Io { path, source },
            PlinError::SymlinkRejected { path } => Self::SymlinkRejected { path },
            PlinError::InvalidPath { path, reason } => Self::InvalidPath { path, reason },
            other => Self::Core(other),
        }
    }
}

/// Errors produced by [`crate::ConfigStore`].
#[derive(Debug)]
pub enum ConfigStoreError {
    Config(ConfigError),
    RecoveryFailed {
        active_path: PathBuf,
        active_error: String,
        backup_path: PathBuf,
        backup_error: String,
    },
}

impl ConfigStoreError {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Config(error) => error.kind(),
            Self::RecoveryFailed { .. } => "recovery_failed",
        }
    }

    pub fn issues(&self) -> &[ValidationIssue] {
        match self {
            Self::Config(error) => error.issues(),
            Self::RecoveryFailed { .. } => &[],
        }
    }
}

impl fmt::Display for ConfigStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "{error}"),
            Self::RecoveryFailed {
                active_path,
                active_error,
                backup_path,
                backup_error,
            } => write!(
                f,
                "failed to recover configuration from snapshot {} after {} failed: {backup_error} (active error: {active_error})",
                backup_path.display(),
                active_path.display()
            ),
        }
    }
}

impl std::error::Error for ConfigStoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(error) => Some(error),
            Self::RecoveryFailed { .. } => None,
        }
    }
}

impl From<ConfigError> for ConfigStoreError {
    fn from(error: ConfigError) -> Self {
        Self::Config(error)
    }
}

/// Errors produced by profile matching and table resolution.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ResolveError {
    #[error("invalid connected display fingerprint `{value}`")]
    InvalidFingerprint { value: String },
    #[error("connected displays match multiple profiles: {profiles:?}")]
    AmbiguousProfileMatch {
        connected: Vec<String>,
        profiles: Vec<String>,
    },
    #[error("unknown profile `{profile}`")]
    UnknownProfile { profile: String },
    #[error(
        "no profile matches connected displays and default profile `{default_profile}` is unavailable"
    )]
    NoMatchingProfile {
        connected: Vec<String>,
        default_profile: String,
    },
    #[error("invalid launch override at {field}: {message}")]
    InvalidOverride { field: String, message: String },
    #[error("profile `{profile}` has no `{role}` display to override")]
    MissingDisplayForRole { profile: String, role: DisplayRole },
}
