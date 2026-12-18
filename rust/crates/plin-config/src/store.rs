use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use plin_core::{atomic_write, ensure_not_symlink_path, read_file_no_symlink};

use crate::config::Config;
use crate::error::{ConfigError, ConfigStoreError};

pub const SNAPSHOT_SUFFIX: &str = ".bak";

/// Returns the deterministic snapshot path for `config_path`:
/// `<config_path>.bak` (for example `config.toml.bak`).
pub fn snapshot_path(config_path: &Path) -> PathBuf {
    let mut path: OsString = config_path.as_os_str().to_os_string();
    path.push(SNAPSHOT_SUFFIX);
    PathBuf::from(path)
}

/// Result of [`ConfigStore::load_with_recovery`].
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    pub config: Config,
    /// Human-readable warning when the active config was corrupt or invalid
    /// and the last valid snapshot was loaded instead.
    pub recovery_warning: Option<String>,
    /// Snapshot path used for recovery, when recovery occurred.
    pub recovered_from: Option<PathBuf>,
}

impl LoadedConfig {
    pub fn was_recovered(&self) -> bool {
        self.recovery_warning.is_some()
    }
}

/// Persistence and snapshot recovery for Plin's TOML configuration.
///
/// Snapshot scheme: the previous valid active config is retained as the
/// sibling file `<config_path>.bak` (`config.toml.bak` for the default XDG
/// path). Saves validate the new config, atomically copy the existing valid
/// active bytes to the snapshot, then atomically replace the active file.
/// Corrupt or truncated active configs are never copied over a valid snapshot.
/// Loads never follow symlinks and never overwrite the active file.
pub struct ConfigStore;

impl ConfigStore {
    /// Atomically saves `config` to `config_path` and keeps the previous valid
    /// active file as the `.bak` snapshot.
    pub fn save_atomic(
        config_path: impl AsRef<Path>,
        config: &Config,
    ) -> Result<(), ConfigStoreError> {
        let config_path = config_path.as_ref();
        config.validate_strict()?;

        let backup_path = snapshot_path(config_path);
        ensure_path_safe(config_path)?;
        ensure_path_safe(&backup_path)?;

        let serialized = config.to_toml_string()?;
        if serialized.is_empty() {
            return Err(ConfigError::Serialize {
                message: "serialized configuration is empty".to_string(),
            }
            .into());
        }

        // Keep the existing active bytes as the snapshot only when the active
        // file is itself valid. Corrupt active files must not overwrite the
        // last valid snapshot.
        match fs::symlink_metadata(config_path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(ConfigError::SymlinkRejected {
                        path: config_path.to_path_buf(),
                    }
                    .into());
                }
                if metadata.file_type().is_file() {
                    if Config::load_strict(config_path).is_ok() {
                        let previous_bytes =
                            read_file_no_symlink(config_path).map_err(ConfigError::from)?;
                        atomic_write(&backup_path, &previous_bytes).map_err(ConfigError::from)?;
                    }
                } else {
                    return Err(ConfigError::InvalidPath {
                        path: config_path.to_path_buf(),
                        reason: "existing path is not a regular file".to_string(),
                    }
                    .into());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(ConfigError::Io {
                    path: config_path.to_path_buf(),
                    source,
                }
                .into());
            }
        }

        atomic_write(config_path, serialized.as_bytes()).map_err(ConfigError::from)?;
        Ok(())
    }

    /// Loads the active config, falling back to the last valid `.bak`
    /// snapshot when the active file is corrupt, truncated, or invalid.
    /// Symlink config paths are refused. Recovery is read-only: the active
    /// file is left in place until a later successful save.
    pub fn load_with_recovery(
        config_path: impl AsRef<Path>,
    ) -> Result<LoadedConfig, ConfigStoreError> {
        let config_path = config_path.as_ref();
        let backup_path = snapshot_path(config_path);
        ensure_path_safe(config_path)?;
        ensure_path_safe(&backup_path)?;

        match Config::load_strict(config_path) {
            Ok(config) => Ok(LoadedConfig {
                config,
                recovery_warning: None,
                recovered_from: None,
            }),
            Err(active_error) => {
                if !is_recoverable(&active_error) {
                    return Err(ConfigStoreError::Config(active_error));
                }

                let backup_exists = match fs::symlink_metadata(&backup_path) {
                    Ok(metadata) => {
                        if metadata.file_type().is_symlink() {
                            return Err(ConfigStoreError::Config(ConfigError::SymlinkRejected {
                                path: backup_path,
                            }));
                        }
                        metadata.file_type().is_file()
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                    Err(source) => {
                        return Err(ConfigStoreError::Config(ConfigError::Io {
                            path: backup_path,
                            source,
                        }));
                    }
                };

                if !backup_exists {
                    return Err(ConfigStoreError::Config(active_error));
                }

                match Config::load_strict(&backup_path) {
                    Ok(config) => {
                        let warning = format!(
                            "warning: active config {} is invalid ({active_error}); recovered from last valid snapshot {}",
                            config_path.display(),
                            backup_path.display()
                        );
                        Ok(LoadedConfig {
                            config,
                            recovery_warning: Some(warning),
                            recovered_from: Some(backup_path),
                        })
                    }
                    Err(backup_error) => {
                        if matches!(
                            backup_error,
                            ConfigError::Io {
                                ref source,
                                ..
                            } if source.kind() == io::ErrorKind::NotFound
                        ) {
                            return Err(ConfigStoreError::Config(active_error));
                        }
                        Err(ConfigStoreError::RecoveryFailed {
                            active_path: config_path.to_path_buf(),
                            active_error: active_error.to_string(),
                            backup_path,
                            backup_error: backup_error.to_string(),
                        })
                    }
                }
            }
        }
    }
}

fn ensure_path_safe(path: &Path) -> Result<(), ConfigStoreError> {
    ensure_not_symlink_path(path).map_err(ConfigError::from)?;
    Ok(())
}

fn is_recoverable(error: &ConfigError) -> bool {
    matches!(
        error,
        ConfigError::Toml { .. } | ConfigError::Validation(_) | ConfigError::InvalidUtf8 { .. }
    )
}
