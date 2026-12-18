//! Runtime verification/rollback and profile-apply helpers shared by the CLI
//! and future daemon endpoints.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use plin_config::{Config, ConfigStore};
use plin_core::XdgPaths;
use plin_runtime::{
    verify_payload, GlibcVersion, RuntimeError, RuntimeManifest, RuntimeStore, TrustStore,
    VerifyPolicy,
};
use serde::{Deserialize, Serialize};

use crate::error::DaemonError;
use crate::util::{decode_hex, ensure_private_dir, read_file_strict};

pub const RUNTIME_OPS_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct ProfileApplyReport {
    pub schema: u32,
    pub config_path: PathBuf,
    pub profile: String,
    pub previous_default: String,
    pub new_default: String,
    pub changed: bool,
    pub snapshot_path: PathBuf,
}

/// Validates configuration strictly, requires `profile_name` to exist, then
/// atomically persists the config with a `.bak` snapshot of the prior file.
pub fn apply_profile(
    config_path: &Path,
    profile_name: &str,
) -> Result<ProfileApplyReport, DaemonError> {
    if profile_name.trim().is_empty() || profile_name.chars().any(char::is_control) {
        return Err(DaemonError::invalid(
            "invalid_request",
            "profile name must not be empty or contain control characters",
        ));
    }
    let mut config =
        Config::load_strict(config_path).map_err(|error| DaemonError::InvalidInput {
            code: "invalid_config",
            message: format!(
                "failed to load configuration {}: {error}",
                config_path.display()
            ),
        })?;
    if !config.profiles.contains_key(profile_name) {
        let available: Vec<&str> = config.profiles.keys().map(String::as_str).collect();
        return Err(DaemonError::InvalidInput {
            code: "unknown_profile",
            message: format!(
                "profile `{profile_name}` is not defined in {}; available profiles: {}",
                config_path.display(),
                available.join(", ")
            ),
        });
    }
    let previous = config.preferences.default_profile.clone();
    let mut changed = false;
    if previous != profile_name {
        config.preferences.default_profile = profile_name.to_string();
        ConfigStore::save_atomic(config_path, &config)?;
        changed = true;
    }
    Ok(ProfileApplyReport {
        schema: RUNTIME_OPS_SCHEMA,
        config_path: config_path.to_path_buf(),
        profile: profile_name.to_string(),
        previous_default: previous,
        new_default: profile_name.to_string(),
        changed,
        snapshot_path: plin_config::snapshot_path(config_path),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeVerifyReport {
    pub schema: u32,
    pub valid: bool,
    pub manifest_path: PathBuf,
    pub payload_path: PathBuf,
    pub runtime_id: String,
    pub version: String,
    pub adapter: String,
    pub target: String,
    pub vpx_commit: String,
    pub glibc_floor: String,
    pub files: usize,
    pub trusted_key_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeKeyFile {
    key_id: String,
    algorithm: String,
    public_key: String,
    #[serde(default)]
    #[allow(dead_code)]
    test_only: bool,
}

fn load_runtime_keys(keys_dir: &Path) -> Result<TrustStore, DaemonError> {
    let metadata = fs::symlink_metadata(keys_dir).map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            DaemonError::InvalidInput {
                code: "keys_dir_missing",
                message: format!(
                    "runtime keys directory {} does not exist",
                    keys_dir.display()
                ),
            }
        } else {
            DaemonError::io(keys_dir, source)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(DaemonError::forbidden(format!(
            "refusing symlinked runtime keys directory {}",
            keys_dir.display()
        )));
    }
    if !metadata.file_type().is_dir() {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("{} is not a directory", keys_dir.display()),
        ));
    }
    let mut paths = Vec::new();
    for entry in fs::read_dir(keys_dir).map_err(|source| DaemonError::io(keys_dir, source))? {
        let entry = entry.map_err(|source| DaemonError::io(keys_dir, source))?;
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) == Some("json") {
            paths.push(path);
        }
    }
    paths.sort();
    if paths.is_empty() {
        return Err(DaemonError::InvalidInput {
            code: "no_runtime_keys",
            message: format!(
                "no runtime public key JSON files found in {}",
                keys_dir.display()
            ),
        });
    }
    let mut trust = TrustStore::new();
    for path in paths {
        let bytes = read_file_strict(&path)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| DaemonError::InvalidInput {
            code: "invalid_key_file",
            message: format!("runtime key file {} is not UTF-8", path.display()),
        })?;
        let parsed: RuntimeKeyFile =
            serde_json::from_str(text).map_err(|error| DaemonError::InvalidInput {
                code: "invalid_key_file",
                message: format!("invalid runtime key file {}: {error}", path.display()),
            })?;
        if parsed.algorithm != "ed25519" {
            return Err(DaemonError::InvalidInput {
                code: "unsupported_algorithm",
                message: format!(
                    "runtime key `{}` uses unsupported algorithm `{}`; only ed25519 is supported",
                    parsed.key_id, parsed.algorithm
                ),
            });
        }
        if parsed.key_id.trim().is_empty() || parsed.key_id.chars().any(char::is_control) {
            return Err(DaemonError::InvalidInput {
                code: "invalid_key_file",
                message: format!("runtime key file {} has invalid key_id", path.display()),
            });
        }
        let key_bytes = if let Some(decoded) = decode_hex(&parsed.public_key, 32) {
            decoded
        } else {
            plin_open_tables::decode_base64_standard(&parsed.public_key, "public_key").map_err(
                |_| DaemonError::InvalidInput {
                    code: "invalid_key_file",
                    message: format!(
                        "runtime key `{}` public_key must be 32-byte base64 or 64-char hex",
                        parsed.key_id
                    ),
                },
            )?
        };
        if key_bytes.len() != 32 {
            return Err(DaemonError::InvalidInput {
                code: "invalid_key_file",
                message: format!(
                    "runtime key `{}` public_key must decode to 32 bytes",
                    parsed.key_id
                ),
            });
        }
        let mut array = [0u8; 32];
        array.copy_from_slice(&key_bytes);
        trust
            .add_key(parsed.key_id, array)
            .map_err(map_runtime_key_error)?;
    }
    Ok(trust)
}

fn map_runtime_key_error(error: RuntimeError) -> DaemonError {
    DaemonError::InvalidInput {
        code: "invalid_key_file",
        message: error.to_string(),
    }
}

fn runtime_verify_policy() -> VerifyPolicy {
    VerifyPolicy::new(
        ["linux-x86_64", "linux-aarch64"],
        ["vpx109"],
        GlibcVersion::new(2, 35),
    )
}

/// Verifies a signed runtime manifest and payload directory. Refuses
/// symlinked manifest/payload paths and requires an explicit trusted keys
/// directory because the walking skeleton embeds no runtime trust keys.
pub fn verify_runtime(
    manifest_path: &Path,
    payload_path: &Path,
    keys_dir: Option<&Path>,
) -> Result<RuntimeVerifyReport, DaemonError> {
    let Some(keys_dir) = keys_dir else {
        return Err(DaemonError::InvalidInput {
            code: "missing_keys_dir",
            message: "runtime verify requires --keys-dir <dir> with trusted ed25519 public key JSON files"
                .to_string(),
        });
    };
    let trust = load_runtime_keys(keys_dir)?;
    let bytes = read_file_strict(manifest_path)?;
    let text = std::str::from_utf8(&bytes).map_err(|_| {
        DaemonError::Runtime(RuntimeError::MalformedJson {
            message: format!("manifest {} is not UTF-8", manifest_path.display()),
        })
    })?;
    let manifest = RuntimeManifest::from_json_str(text)?;
    let policy = runtime_verify_policy();
    let verified = verify_payload(payload_path, &manifest, &trust, &policy)?;
    Ok(RuntimeVerifyReport {
        schema: RUNTIME_OPS_SCHEMA,
        valid: true,
        manifest_path: manifest_path.to_path_buf(),
        payload_path: payload_path.to_path_buf(),
        runtime_id: verified.manifest.signed.runtime_id,
        version: verified.manifest.signed.version,
        adapter: verified.manifest.signed.adapter,
        target: verified.manifest.signed.target,
        vpx_commit: verified.manifest.signed.vpx_commit,
        glibc_floor: verified.manifest.signed.glibc_floor,
        files: verified.manifest.signed.files.len(),
        trusted_key_ids: trust.key_ids().into_iter().map(str::to_string).collect(),
    })
}

#[derive(Debug, Clone, Serialize)]
pub struct RollbackConfigReport {
    pub path: PathBuf,
    pub present: bool,
    pub updated: bool,
    pub runtime_id: Option<String>,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RollbackReport {
    pub schema: u32,
    pub data_dir: PathBuf,
    pub runtime_store: PathBuf,
    pub previous_active: Option<String>,
    pub new_active: String,
    pub config: RollbackConfigReport,
    pub changed: bool,
}

/// Rolls the runtime store active pointer back to the previous runtime and
/// updates `runtime.id` in the active config atomically when it is valid.
///
/// The config update is fully prepared before the runtime pointer changes. If
/// the atomic config save fails, the runtime state swap is rolled back so the
/// runtime active/previous pair and config remain consistent and a retry does
/// not flip back unexpectedly.
pub fn rollback_runtime(
    config_path: &Path,
    data_dir: &Path,
) -> Result<RollbackReport, DaemonError> {
    rollback_runtime_with(config_path, data_dir, |path, config| {
        ConfigStore::save_atomic(path, config).map_err(DaemonError::from)
    })
}

fn rollback_runtime_with<F>(
    config_path: &Path,
    data_dir: &Path,
    save_config: F,
) -> Result<RollbackReport, DaemonError>
where
    F: FnOnce(&Path, &Config) -> Result<(), DaemonError>,
{
    let runtime_store = data_dir.join("runtimes");
    let store = RuntimeStore::new(&runtime_store);
    let (active_before, previous_before) =
        store
            .active_and_previous()
            .map_err(|error| DaemonError::InvalidInput {
                code: "runtime_state_invalid",
                message: format!(
                    "cannot read runtime state in {}: {error}",
                    runtime_store.display()
                ),
            })?;
    let Some(active_before_id) = active_before.clone() else {
        return Err(DaemonError::InvalidInput {
            code: "rollback_unavailable",
            message: format!(
                "no active runtime is recorded in {}; install two verified runtimes before rolling back",
                runtime_store.display()
            ),
        });
    };
    let Some(new_active) = previous_before.clone() else {
        return Err(DaemonError::InvalidInput {
            code: "rollback_unavailable",
            message: format!(
                "no previous runtime is available for rollback in {}; install the previous verified runtime first",
                runtime_store.display()
            ),
        });
    };

    // Prepare and validate the config update before mutating runtime state.
    let mut config_report = RollbackConfigReport {
        path: config_path.to_path_buf(),
        present: false,
        updated: false,
        runtime_id: None,
        warning: None,
    };
    let mut pending_config: Option<Config> = None;
    match fs::symlink_metadata(config_path) {
        Ok(metadata) => {
            config_report.present = true;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                config_report.warning = Some(format!(
                    "configuration {} is not a safe regular file; runtime.id was not updated",
                    config_path.display()
                ));
            } else {
                match Config::load_strict(config_path) {
                    Ok(mut config) => {
                        let config_runtime_id = config.runtime.id.clone();
                        if config_runtime_id != new_active {
                            config.runtime.id = new_active.clone();
                            config.validate_strict()?;
                            pending_config = Some(config);
                            config_report.runtime_id = Some(new_active.clone());
                        } else {
                            config_report.runtime_id = Some(config_runtime_id);
                        }
                    }
                    Err(error) => {
                        config_report.warning = Some(format!(
                            "configuration {} is invalid; runtime.id was not updated: {error}",
                            config_path.display()
                        ));
                    }
                }
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(DaemonError::io(config_path, source)),
    }

    let rolled_back = match store.rollback() {
        Ok(id) => id,
        Err(RuntimeError::NoActiveRuntime) => {
            return Err(DaemonError::InvalidInput {
                code: "rollback_unavailable",
                message: format!(
                    "no active runtime is recorded in {}; install two verified runtimes before rolling back",
                    runtime_store.display()
                ),
            });
        }
        Err(RuntimeError::NoPreviousRuntime) => {
            return Err(DaemonError::InvalidInput {
                code: "rollback_unavailable",
                message: format!(
                    "no previous runtime is available for rollback in {}; install the previous verified runtime first",
                    runtime_store.display()
                ),
            });
        }
        Err(error) => return Err(error.into()),
    };
    if rolled_back != new_active {
        // Defensive: concurrent state mutation between read and rollback.
        let restore = store.rollback();
        let _ = restore;
        return Err(DaemonError::InvalidInput {
            code: "runtime_state_changed",
            message: format!(
                "runtime state changed concurrently in {}; expected previous runtime `{new_active}`, found `{rolled_back}`",
                runtime_store.display()
            ),
        });
    }

    if let Some(config) = pending_config {
        if let Err(save_error) = save_config(config_path, &config) {
            // Failure-atomicity: undo the runtime swap so active/previous and
            // the config remain consistent and retries start from the same
            // state instead of toggling backwards.
            let restore_result = store.rollback();
            match restore_result {
                Ok(restored) if restored == active_before_id => {
                    let state_after = store.active_and_previous();
                    if state_after.as_ref().ok().is_some_and(|pair| {
                        pair.0.as_deref() == Some(active_before_id.as_str())
                            && pair.1 == previous_before
                    }) {
                        return Err(save_error);
                    }
                    return Err(DaemonError::InvalidInput {
                        code: "rollback_restore_failed",
                        message: format!(
                            "config update failed ({save_error}) and runtime state restoration could not be verified: {}",
                            state_after
                                .err()
                                .map(|error| error.to_string())
                                .unwrap_or_else(|| "state mismatch".to_string())
                        ),
                    });
                }
                Ok(restored) => {
                    return Err(DaemonError::InvalidInput {
                        code: "rollback_restore_failed",
                        message: format!(
                            "config update failed ({save_error}) and runtime state restored unexpected runtime `{restored}`"
                        ),
                    });
                }
                Err(restore_error) => {
                    return Err(DaemonError::InvalidInput {
                        code: "rollback_restore_failed",
                        message: format!(
                            "config update failed ({save_error}) and failed to restore runtime state: {restore_error}"
                        ),
                    });
                }
            }
        }
        config_report.updated = true;
        config_report.runtime_id = Some(new_active.clone());
    }

    Ok(RollbackReport {
        schema: RUNTIME_OPS_SCHEMA,
        data_dir: data_dir.to_path_buf(),
        runtime_store,
        previous_active: active_before,
        new_active,
        config: config_report,
        changed: true,
    })
}

/// Applies a profile default using XDG defaults.
pub fn apply_profile_default(
    profile_name: &str,
    config_path: Option<&Path>,
) -> Result<ProfileApplyReport, DaemonError> {
    let config_path = match config_path {
        Some(path) => path.to_path_buf(),
        None => XdgPaths::from_env()?.config_file(),
    };
    apply_profile(&config_path, profile_name)
}

/// Helper for tests and maintenance tools: list trusted runtime key IDs.
pub fn runtime_trust_key_ids(keys_dir: &Path) -> Result<Vec<String>, DaemonError> {
    let trust = load_runtime_keys(keys_dir)?;
    Ok(trust
        .key_ids()
        .into_iter()
        .map(str::to_string)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect())
}

/// Ensures the data directory exists with private permissions (used by CLI
/// commands that only need path validation).
pub fn ensure_data_dir(data_dir: &Path) -> Result<(), DaemonError> {
    ensure_private_dir(data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use plin_runtime::{RuntimeFile, RuntimeSignature, SignedRuntime};
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;

    fn hex_encode(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut out = String::new();
        for byte in bytes {
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
        out
    }

    #[test]
    fn profile_apply_updates_default_and_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut config = Config::example();
        let mut second = config.profiles.get("cabinet").unwrap().clone();
        for (index, display) in second.displays.iter_mut().enumerate() {
            let hash = hex_encode(&Sha256::digest(format!("p{index}").as_bytes()));
            display.id = format!("edid:sha256:{hash}");
        }
        second.match_displays = second.displays.iter().map(|d| d.id.clone()).collect();
        config.profiles.insert("desk".to_string(), second);
        ConfigStore::save_atomic(&config_path, &config).unwrap();

        let report = apply_profile(&config_path, "desk").unwrap();
        assert!(report.changed);
        assert_eq!(report.previous_default, "cabinet");
        assert_eq!(report.new_default, "desk");
        assert!(report.snapshot_path.is_file());
        let loaded = Config::load_strict(&config_path).unwrap();
        assert_eq!(loaded.preferences.default_profile, "desk");
        let backup = Config::load_strict(&report.snapshot_path).unwrap();
        assert_eq!(backup.preferences.default_profile, "cabinet");

        let again = apply_profile(&config_path, "desk").unwrap();
        assert!(!again.changed);
        let error = apply_profile(&config_path, "missing").unwrap_err();
        assert_eq!(error.kind(), "unknown_profile");
    }

    #[test]
    fn runtime_verify_rollback_failure_injection_and_unavailable_errors() {
        let dir = tempfile::tempdir().unwrap();
        let keys_dir = dir.path().join("keys");
        fs::create_dir_all(&keys_dir).unwrap();
        let key = SigningKey::from_bytes(&[7u8; 32]);
        let public = key.verifying_key().to_bytes();
        fs::write(
            keys_dir.join("key.json"),
            serde_json::json!({
                "key_id": "test-runtime-key",
                "algorithm": "ed25519",
                "public_key": hex_encode(&public),
            })
            .to_string(),
        )
        .unwrap();

        let make_runtime = |runtime_id: &str, version: &str| -> (PathBuf, PathBuf) {
            let payload = dir.path().join(format!("source-{runtime_id}"));
            fs::create_dir_all(payload.join("bin")).unwrap();
            let files_data = [
                ("bin/VPinballX_BGFX", b"#!/bin/sh\nexit 0\n".to_vec(), true),
                ("NOTICE.txt", b"notice".to_vec(), false),
            ];
            let mut files = Vec::new();
            for (path, contents, executable) in files_data {
                let full = payload.join(path);
                fs::write(&full, &contents).unwrap();
                files.push(RuntimeFile {
                    path: path.to_string(),
                    sha256: hex_encode(&Sha256::digest(&contents)),
                    size_bytes: contents.len() as u64,
                    executable,
                });
            }
            let signed = SignedRuntime {
                runtime_id: runtime_id.to_string(),
                version: version.to_string(),
                adapter: "vpx109".to_string(),
                target: "linux-x86_64".to_string(),
                vpx_commit: "01908a0fb".to_string(),
                glibc_floor: "2.35".to_string(),
                created_at: "2026-12-18T00:00:00Z".to_string(),
                files,
            };
            let signature = key.sign(&signed.canonical_bytes().unwrap());
            let manifest = RuntimeManifest {
                schema: 1,
                signed,
                signatures: vec![RuntimeSignature {
                    key_id: "test-runtime-key".to_string(),
                    algorithm: "ed25519".to_string(),
                    signature: hex_encode(&signature.to_bytes()),
                }],
            };
            let manifest_path = dir.path().join(format!("manifest-{runtime_id}.json"));
            fs::write(&manifest_path, manifest.to_json_pretty().unwrap()).unwrap();
            (manifest_path, payload)
        };
        let (manifest_one, payload_one) = make_runtime("vpx-test-1", "10.9.0-1");
        let (manifest_two, payload_two) = make_runtime("vpx-test-2", "10.9.0-2");
        let verify = verify_runtime(&manifest_one, &payload_one, Some(&keys_dir)).unwrap();
        assert!(verify.valid);
        assert_eq!(verify.runtime_id, "vpx-test-1");
        assert_eq!(verify.files, 2);

        let data_dir = dir.path().join("data");
        let store = plin_runtime::TrustStore::new()
            .with_hex("test-runtime-key", &hex_encode(&public))
            .unwrap();
        let policy = runtime_verify_policy();
        let runtime_store = RuntimeStore::new(data_dir.join("runtimes"));
        let manifest_obj =
            RuntimeManifest::from_json_str(&fs::read_to_string(&manifest_one).unwrap()).unwrap();
        runtime_store
            .install_from_dir(&payload_one, &manifest_obj, &store, &policy)
            .unwrap();
        let manifest_two_obj =
            RuntimeManifest::from_json_str(&fs::read_to_string(&manifest_two).unwrap()).unwrap();
        runtime_store
            .install_from_dir(&payload_two, &manifest_two_obj, &store, &policy)
            .unwrap();

        let config_path = dir.path().join("config.toml");
        let mut config = Config::example();
        config.runtime.id = "vpx-test-2".to_string();
        ConfigStore::save_atomic(&config_path, &config).unwrap();

        // Failure injection: a config save failure after the runtime swap must
        // restore active/previous and leave the config unchanged.
        let state_before = runtime_store.active_and_previous().unwrap();
        assert_eq!(
            state_before,
            (
                Some("vpx-test-2".to_string()),
                Some("vpx-test-1".to_string())
            )
        );
        let save_failed = rollback_runtime_with(&config_path, &data_dir, |_path, _config| {
            Err(DaemonError::invalid(
                "injected_save_failure",
                "injected config save failure",
            ))
        })
        .unwrap_err();
        assert_eq!(save_failed.kind(), "injected_save_failure");
        assert_eq!(
            runtime_store.active_and_previous().unwrap(),
            state_before,
            "runtime active/previous must be restored after config save failure"
        );
        assert_eq!(
            Config::load_strict(&config_path).unwrap().runtime.id,
            "vpx-test-2"
        );
        // Retry with the real atomic save succeeds without flipping backwards.
        let report = rollback_runtime(&config_path, &data_dir).unwrap();
        assert_eq!(report.previous_active.as_deref(), Some("vpx-test-2"));
        assert_eq!(report.new_active, "vpx-test-1");
        assert!(report.config.updated);
        assert_eq!(
            Config::load_strict(&config_path).unwrap().runtime.id,
            "vpx-test-1"
        );

        // Rollback toggles and updates config again; no previous after only one
        // active test covers unavailable.
        let store_one = RuntimeStore::new(dir.path().join("single"));
        let policy = runtime_verify_policy();
        store_one
            .install_from_dir(&payload_one, &manifest_obj, &store, &policy)
            .unwrap();
        let error = rollback_runtime(
            &dir.path().join("single-config"),
            &dir.path().join("single"),
        )
        .unwrap_err();
        assert_eq!(error.kind(), "rollback_unavailable");
        let _ = BTreeMap::<String, String>::new();
    }
}
