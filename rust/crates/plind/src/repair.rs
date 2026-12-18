//! Idempotent configuration/feed/runtime repair.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use plin_config::{snapshot_path, Config, ConfigStore};
use plin_open_tables::FeedStore;
use plin_runtime::RuntimeStore;
use serde::Serialize;

use crate::error::DaemonError;
use crate::redact::RedactionContext;
use crate::util::now_rfc3339;

pub const REPAIR_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct RepairAction {
    pub kind: String,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairIssue {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepairReport {
    pub schema: u32,
    pub checked_at: String,
    pub changed: bool,
    pub actions: Vec<RepairAction>,
    pub remaining_issues: Vec<RepairIssue>,
    pub config_path: PathBuf,
    pub config_valid: bool,
    pub config_recovered: bool,
    pub feed_staging_cleaned: usize,
    pub runtime_active: Option<String>,
    pub runtime_installed: Vec<String>,
}

/// Runs checks and safe repairs that do not require root:
/// * recovers a corrupt active config from a valid `.bak` snapshot;
/// * validates strict config;
/// * cleans stale feed staging through the pinned `FeedStore` API;
/// * validates runtime active/installed records and reports actionable issues.
///
/// Every step is idempotent; a second run with no new corruption reports no
/// actions and `changed = false`.
pub fn repair(config_path: &Path, data_dir: &Path) -> Result<RepairReport, DaemonError> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let redaction =
        RedactionContext::for_paths(home.as_deref(), Some(config_path), Some(data_dir), &[]);
    let mut actions = Vec::new();
    let mut issues = Vec::new();
    let mut config_valid = false;
    let mut config_recovered = false;

    match fs::symlink_metadata(config_path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                issues.push(RepairIssue {
                    code: "config_symlink".to_string(),
                    message: format!(
                        "active configuration {} is a symlink; refused; replace it with a regular file",
                        redaction.redact(&config_path.display().to_string())
                    ),
                });
            } else if !metadata.file_type().is_file() {
                issues.push(RepairIssue {
                    code: "config_not_regular".to_string(),
                    message: format!(
                        "configuration path {} is not a regular file",
                        redaction.redact(&config_path.display().to_string())
                    ),
                });
            } else {
                match ConfigStore::load_with_recovery(config_path) {
                    Ok(loaded) => {
                        if loaded.recovered_from.is_some() {
                            // `load_with_recovery` is read-only; persist the
                            // recovered valid config with the same validated
                            // bytes while keeping the snapshot intact.
                            match ConfigStore::save_atomic(config_path, &loaded.config) {
                                Ok(()) => {
                                    config_recovered = true;
                                    config_valid = true;
                                    actions.push(RepairAction {
                                        kind: "config_recovered_from_backup".to_string(),
                                        detail: format!(
                                            "restored valid configuration at {} from last valid snapshot {}",
                                            redaction.redact(&config_path.display().to_string()),
                                            redaction
                                                .redact(&snapshot_path(config_path).display().to_string()),
                                        ),
                                    });
                                }
                                Err(error) => {
                                    issues.push(RepairIssue {
                                        code: "config_recovery_write_failed".to_string(),
                                        message: redaction.redact(&error.to_string()),
                                    });
                                }
                            }
                        } else {
                            config_valid = true;
                        }
                    }
                    Err(error) => {
                        // Provide an actionable message; never include raw config content.
                        issues.push(RepairIssue {
                            code: "config_invalid".to_string(),
                            message: format!(
                                "configuration could not be recovered: {}",
                                redaction.redact(&error.to_string())
                            ),
                        });
                    }
                }
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            issues.push(RepairIssue {
                code: "config_missing".to_string(),
                message: format!(
                    "configuration {} does not exist; run `plin validate-config` after creating it",
                    redaction.redact(&config_path.display().to_string())
                ),
            });
        }
        Err(source) => {
            issues.push(RepairIssue {
                code: "config_io".to_string(),
                message: redaction.redact(&source.to_string()),
            });
        }
    }
    if config_recovered {
        // Verify the recovered active file is actually strict-valid.
        config_valid = Config::load_strict(config_path).is_ok();
    }

    let store = FeedStore::new(data_dir);
    let mut feed_staging_cleaned = 0usize;
    match store.cleanup_stale_staging() {
        Ok(cleaned) => {
            feed_staging_cleaned = cleaned;
            if cleaned > 0 {
                actions.push(RepairAction {
                    kind: "cleaned_stale_feed_staging".to_string(),
                    detail: format!("removed {cleaned} stale feed staging entr(y/ies)"),
                });
            }
        }
        Err(error) => {
            issues.push(RepairIssue {
                code: "feed_staging_cleanup_failed".to_string(),
                message: redaction.redact(&error.to_string()),
            });
        }
    }

    let runtimes_dir = data_dir.join("runtimes");
    let runtime_store = RuntimeStore::new(&runtimes_dir);
    let mut runtime_active = None;
    let mut runtime_installed = Vec::new();
    match fs::symlink_metadata(&runtimes_dir) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                issues.push(RepairIssue {
                    code: "runtime_store_symlink".to_string(),
                    message: format!(
                        "runtime store {} is a symlink; refused",
                        redaction.redact(&runtimes_dir.display().to_string())
                    ),
                });
            } else if !metadata.file_type().is_dir() {
                issues.push(RepairIssue {
                    code: "runtime_store_invalid".to_string(),
                    message: format!(
                        "runtime store {} is not a directory",
                        redaction.redact(&runtimes_dir.display().to_string())
                    ),
                });
            } else {
                match runtime_store.list_installed() {
                    Ok(installed) => {
                        runtime_installed = installed;
                        match runtime_store.active() {
                            Ok(active) => {
                                runtime_active = active.clone();
                                match active {
                                    Some(id) if !runtime_installed.contains(&id) => {
                                        issues.push(RepairIssue {
                                            code: "runtime_active_missing".to_string(),
                                            message: format!(
                                                "active runtime `{id}` is not installed under {}; run `plin rollback` or reinstall the runtime",
                                                redaction.redact(&runtimes_dir.display().to_string())
                                            ),
                                        });
                                    }
                                    None if !runtime_installed.is_empty() => {
                                        issues.push(RepairIssue {
                                            code: "runtime_no_active".to_string(),
                                            message: format!(
                                                "{} runtime(s) are installed but no active runtime is recorded; run `plin rollback` or activate a verified runtime",
                                                runtime_installed.len()
                                            ),
                                        });
                                    }
                                    _ => {}
                                }
                            }
                            Err(error) => {
                                issues.push(RepairIssue {
                                    code: "runtime_state_invalid".to_string(),
                                    message: redaction.redact(&error.to_string()),
                                });
                            }
                        }
                    }
                    Err(error) => {
                        issues.push(RepairIssue {
                            code: "runtime_store_invalid".to_string(),
                            message: redaction.redact(&error.to_string()),
                        });
                    }
                }
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => {
            issues.push(RepairIssue {
                code: "runtime_store_io".to_string(),
                message: redaction.redact(&source.to_string()),
            });
        }
    }

    Ok(RepairReport {
        schema: REPAIR_SCHEMA,
        checked_at: now_rfc3339(),
        changed: !actions.is_empty(),
        actions,
        remaining_issues: issues,
        config_path: config_path.to_path_buf(),
        config_valid,
        config_recovered,
        feed_staging_cleaned,
        runtime_active,
        runtime_installed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plin_core::XdgPaths;

    fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config/config.toml");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        ConfigStore::save_atomic(&config_path, &Config::example()).unwrap();
        (dir, config_path, data_dir)
    }

    #[test]
    fn recovers_corrupt_config_cleans_staging_and_is_idempotent() {
        let (_dir, config_path, data_dir) = setup();
        // Create a valid .bak snapshot with different usable content then
        // corrupt the active file.
        let mut changed = Config::example();
        changed.preferences.default_profile = "cabinet".to_string();
        ConfigStore::save_atomic(&config_path, &changed).unwrap();
        fs::write(&config_path, b"schema = 1\n[profiles.broken\n").unwrap();
        // Stale staging directory in feed layout.
        let staging = data_dir.join("feed/staging/stale-entry");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("junk.vpx"), b"junk").unwrap();

        let first = repair(&config_path, &data_dir).unwrap();
        assert!(first.changed);
        assert!(first.config_recovered);
        assert!(first.config_valid);
        assert_eq!(first.feed_staging_cleaned, 1);
        assert!(first
            .actions
            .iter()
            .any(|action| action.kind == "config_recovered_from_backup"));
        assert!(Config::load_strict(&config_path).is_ok());
        assert!(!staging.exists());

        let second = repair(&config_path, &data_dir).unwrap();
        assert!(!second.changed, "{:?}", second.actions);
        assert!(second.actions.is_empty());
        assert_eq!(second.feed_staging_cleaned, 0);
        assert!(second.config_valid);
        assert!(!second.config_recovered);
    }

    #[test]
    fn reports_unrecoverable_config_and_missing_config() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("cfg/config.toml");
        let data_dir = dir.path().join("data");
        let report = repair(&config_path, &data_dir).unwrap();
        assert!(report
            .remaining_issues
            .iter()
            .any(|issue| issue.code == "config_missing"));
        assert!(!report.changed);

        fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        fs::write(&config_path, b"not valid toml [[[").unwrap();
        let report = repair(&config_path, &data_dir).unwrap();
        assert!(report
            .remaining_issues
            .iter()
            .any(|issue| issue.code == "config_invalid"));
        assert!(!report.changed);
    }

    #[test]
    fn checks_runtime_active_record() {
        let (_dir, config_path, data_dir) = setup();
        let store = RuntimeStore::new(data_dir.join("runtimes"));
        fs::create_dir_all(data_dir.join("runtimes/vpx-missing")).unwrap();
        fs::write(
            data_dir.join("runtimes/.state.json"),
            br#"{"active":"vpx-missing","previous":null}"#,
        )
        .unwrap();
        let report = repair(&config_path, &data_dir).unwrap();
        assert!(report
            .remaining_issues
            .iter()
            .any(|issue| issue.code == "runtime_active_missing"));
        let _ = store;
        let _ = XdgPaths::from_env();
    }
}
