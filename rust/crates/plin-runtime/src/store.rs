//! Runtime store: staged atomic install, activation, listing, and rollback.
//!
//! Layout under `base_dir`:
//!
//! ```text
//! <base>/.state.json                    # { active, previous } pointer record (atomic)
//! <base>/<runtime_id>/manifest.json     # installed manifest (pretty JSON)
//! <base>/<runtime_id>/payload/...       # allowlisted runtime files only
//! <base>/.staging-<pid>-<counter>/      # private temporary staging (cleaned on failure)
//! ```
//!
//! Payload files are copied from the verified source, re-verified inside the
//! staging directory, then the whole staging directory is renamed to
//! `<base>/<runtime_id>` atomically. The active pointer is updated with an
//! atomic write only after the rename succeeds; any failure leaves the
//! previously active runtime and pointer untouched.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::manifest::{validate_runtime_id, RuntimeManifest};
use crate::trust::TrustStore;
use crate::verify::{manifest_join, verify_payload, VerifiedRuntime, VerifyPolicy};

const STATE_FILE: &str = ".state.json";
const MANIFEST_FILE: &str = "manifest.json";
const PAYLOAD_DIR: &str = "payload";

static STAGING_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RuntimeState {
    active: Option<String>,
    previous: Option<String>,
}

/// Installed runtime store rooted at a directory such as
/// `$XDG_DATA_HOME/plin/runtimes`.
pub struct RuntimeStore {
    base_dir: PathBuf,
}

struct StagingGuard {
    path: Option<PathBuf>,
}

impl StagingGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn path(&self) -> &Path {
        self.path.as_deref().expect("staging path is armed")
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

impl RuntimeStore {
    /// Creates a store handle for `base_dir` without touching the filesystem.
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Returns the directory of an installed runtime id.
    pub fn runtime_dir(&self, runtime_id: &str) -> PathBuf {
        self.base_dir.join(runtime_id)
    }

    /// Returns the active runtime id, if any.
    pub fn active(&self) -> Result<Option<String>, RuntimeError> {
        Ok(self.read_state()?.active)
    }

    /// Returns `(active, previous)` runtime ids without modifying state.
    pub fn active_and_previous(&self) -> Result<(Option<String>, Option<String>), RuntimeError> {
        let state = self.read_state()?;
        Ok((state.active, state.previous))
    }

    /// Lists installed runtime ids in ascending deterministic order.
    pub fn list_installed(&self) -> Result<Vec<String>, RuntimeError> {
        match fs::symlink_metadata(&self.base_dir) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(RuntimeError::SymlinkRejected {
                        path: self.base_dir.clone(),
                    });
                }
                if !metadata.file_type().is_dir() {
                    return Err(RuntimeError::InvalidState {
                        message: format!(
                            "runtime store base {} is not a directory",
                            self.base_dir.display()
                        ),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(source) => return Err(RuntimeError::io(&self.base_dir, source)),
        }

        let entries = fs::read_dir(&self.base_dir)
            .map_err(|source| RuntimeError::io(&self.base_dir, source))?;
        let mut ids = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| RuntimeError::io(&self.base_dir, source))?;
            let name_os = entry.file_name();
            let Some(name) = name_os.to_str() else {
                continue;
            };
            if name.starts_with('.') || validate_runtime_id(name).is_err() {
                continue;
            }
            let runtime_path = entry.path();
            let metadata = fs::symlink_metadata(&runtime_path)
                .map_err(|source| RuntimeError::io(&runtime_path, source))?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                continue;
            }
            let manifest_path = runtime_path.join(MANIFEST_FILE);
            if let Ok(manifest_metadata) = fs::symlink_metadata(&manifest_path) {
                if manifest_metadata.file_type().is_file() {
                    ids.push(name.to_string());
                }
            }
        }
        ids.sort();
        Ok(ids)
    }

    /// Verifies a source payload, stages only the listed files, re-verifies
    /// the staged copy, writes `manifest.json`, renames the staged directory
    /// into place, and activates the runtime atomically.
    ///
    /// Re-installing the same `runtime_id` with the same signed payload is
    /// idempotent (the existing payload is verified again and activated). A
    /// different signed manifest for an existing `runtime_id` is rejected.
    /// All verification happens before anything is copied; failures clean up
    /// staging and never change the active runtime.
    pub fn install_from_dir(
        &self,
        source_dir: impl AsRef<Path>,
        manifest: &RuntimeManifest,
        trust: &TrustStore,
        policy: &VerifyPolicy,
    ) -> Result<VerifiedRuntime, RuntimeError> {
        let source_dir = source_dir.as_ref();
        // Verifies manifest structure/signature/policy and the entire source
        // payload (allowlist-only) before creating anything under base_dir.
        verify_payload(source_dir, manifest, trust, policy)?;

        let runtime_id = &manifest.signed.runtime_id;
        let target = self.runtime_dir(runtime_id);

        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(RuntimeError::SymlinkRejected { path: target });
                }
                if !metadata.file_type().is_dir() {
                    return Err(RuntimeError::RuntimeAlreadyExists {
                        runtime_id: runtime_id.clone(),
                    });
                }
                let existing_manifest = self.read_installed_manifest(runtime_id)?;
                if existing_manifest.signed != manifest.signed
                    || existing_manifest.schema != manifest.schema
                {
                    return Err(RuntimeError::RuntimeAlreadyExists {
                        runtime_id: runtime_id.clone(),
                    });
                }
                let verified = verify_payload(&target.join(PAYLOAD_DIR), manifest, trust, policy)?;
                self.set_active(runtime_id)?;
                return Ok(verified);
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(RuntimeError::io(&target, source)),
        }

        self.ensure_base_dir()?;
        let mut staging = self.create_staging_dir()?;
        let staged_payload = staging.path().join(PAYLOAD_DIR);
        fs::create_dir(&staged_payload)
            .map_err(|source| RuntimeError::io(&staged_payload, source))?;

        let mut files = manifest.signed.files.clone();
        files.sort_by(|left, right| left.path.cmp(&right.path));
        for file in &files {
            let source_path = manifest_join(source_dir, &file.path);
            let bytes =
                plin_core::read_file_no_symlink(&source_path).map_err(RuntimeError::from)?;
            let destination = manifest_join(&staged_payload, &file.path);
            let mode = if file.executable { 0o755 } else { 0o644 };
            plin_core::atomic_write_with_mode(&destination, &bytes, mode)
                .map_err(RuntimeError::from)?;
        }

        // Re-verify the staged copy before writing metadata and activating.
        verify_payload(&staged_payload, manifest, trust, policy)?;
        let manifest_bytes = manifest.to_json_pretty()?;
        plin_core::atomic_write(&staging.path().join(MANIFEST_FILE), &manifest_bytes)
            .map_err(RuntimeError::from)?;

        match fs::symlink_metadata(&target) {
            Ok(_) => {
                return Err(RuntimeError::RuntimeAlreadyExists {
                    runtime_id: runtime_id.clone(),
                })
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(RuntimeError::io(&target, source)),
        }

        fs::rename(staging.path(), &target).map_err(|source| RuntimeError::io(&target, source))?;
        staging.disarm();

        if let Err(error) = self.set_active(runtime_id) {
            // Do not leave a newly renamed runtime behind if pointer update fails.
            let _ = fs::remove_dir_all(&target);
            return Err(error);
        }

        Ok(VerifiedRuntime {
            root: target.join(PAYLOAD_DIR),
            manifest: manifest.clone(),
        })
    }

    /// Atomically activates an already-installed runtime, recording the
    /// previously active runtime for rollback.
    pub fn activate(&self, runtime_id: &str) -> Result<(), RuntimeError> {
        validate_runtime_id(runtime_id)?;
        self.ensure_installed(runtime_id)?;
        self.set_active(runtime_id)
    }

    /// Switches the active pointer to the previous runtime and records the
    /// old active runtime as the new previous (so repeated rollback toggles).
    /// Returns the newly active runtime id.
    pub fn rollback(&self) -> Result<String, RuntimeError> {
        let state = self.read_state()?;
        let Some(active) = state.active else {
            return Err(RuntimeError::NoActiveRuntime);
        };
        let Some(previous) = state.previous else {
            return Err(RuntimeError::NoPreviousRuntime);
        };
        self.ensure_installed(&previous)?;
        let next = RuntimeState {
            active: Some(previous.clone()),
            previous: Some(active),
        };
        self.write_state(&next)?;
        Ok(previous)
    }

    fn ensure_base_dir(&self) -> Result<(), RuntimeError> {
        match fs::symlink_metadata(&self.base_dir) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(RuntimeError::SymlinkRejected {
                        path: self.base_dir.clone(),
                    });
                }
                if !metadata.file_type().is_dir() {
                    return Err(RuntimeError::InvalidState {
                        message: format!(
                            "runtime store base {} is not a directory",
                            self.base_dir.display()
                        ),
                    });
                }
                Ok(())
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                fs::create_dir_all(&self.base_dir)
                    .map_err(|source| RuntimeError::io(&self.base_dir, source))
            }
            Err(source) => Err(RuntimeError::io(&self.base_dir, source)),
        }
    }

    fn create_staging_dir(&self) -> Result<StagingGuard, RuntimeError> {
        use std::os::unix::fs::DirBuilderExt;

        for _ in 0..64 {
            let counter = STAGING_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = self
                .base_dir
                .join(format!(".staging-{}-{counter}", std::process::id()));
            match fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(StagingGuard::new(path)),
                Err(source) if source.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(source) => return Err(RuntimeError::io(path, source)),
            }
        }
        Err(RuntimeError::InvalidState {
            message: "could not allocate a private staging directory".to_string(),
        })
    }

    fn ensure_installed(&self, runtime_id: &str) -> Result<(), RuntimeError> {
        let target = self.runtime_dir(runtime_id);
        match fs::symlink_metadata(&target) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(RuntimeError::SymlinkRejected { path: target });
                }
                if !metadata.file_type().is_dir() {
                    return Err(RuntimeError::RuntimeNotInstalled {
                        runtime_id: runtime_id.to_string(),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                return Err(RuntimeError::RuntimeNotInstalled {
                    runtime_id: runtime_id.to_string(),
                });
            }
            Err(source) => return Err(RuntimeError::io(&target, source)),
        }
        let manifest = self.read_installed_manifest(runtime_id)?;
        if manifest.signed.runtime_id != runtime_id {
            return Err(RuntimeError::InvalidState {
                message: format!(
                    "installed manifest in `{runtime_id}` declares runtime_id `{}`",
                    manifest.signed.runtime_id
                ),
            });
        }
        Ok(())
    }

    fn read_installed_manifest(&self, runtime_id: &str) -> Result<RuntimeManifest, RuntimeError> {
        let manifest_path = self.runtime_dir(runtime_id).join(MANIFEST_FILE);
        let bytes = match plin_core::read_file_no_symlink(&manifest_path) {
            Ok(bytes) => bytes,
            Err(plin_core::PlinError::Io { source, .. })
                if source.kind() == io::ErrorKind::NotFound =>
            {
                return Err(RuntimeError::RuntimeNotInstalled {
                    runtime_id: runtime_id.to_string(),
                });
            }
            Err(error) => return Err(RuntimeError::from(error)),
        };
        let text = std::str::from_utf8(&bytes).map_err(|error| RuntimeError::InvalidState {
            message: format!(
                "manifest {} is not valid UTF-8: {error}",
                manifest_path.display()
            ),
        })?;
        RuntimeManifest::from_json_str(text).map_err(|error| RuntimeError::InvalidState {
            message: format!("manifest {} is invalid: {error}", manifest_path.display()),
        })
    }

    fn set_active(&self, runtime_id: &str) -> Result<(), RuntimeError> {
        let mut state = self.read_state()?;
        if state.active.as_deref() == Some(runtime_id) {
            return Ok(());
        }
        state.previous = state.active.take().or(state.previous);
        state.active = Some(runtime_id.to_string());
        self.write_state(&state)
    }

    fn read_state(&self) -> Result<RuntimeState, RuntimeError> {
        let state_path = self.base_dir.join(STATE_FILE);
        match fs::symlink_metadata(&state_path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(RuntimeError::SymlinkRejected { path: state_path });
                }
                if !metadata.file_type().is_file() {
                    return Err(RuntimeError::InvalidState {
                        message: format!("state path {} is not a file", state_path.display()),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                return Ok(RuntimeState::default());
            }
            Err(source) => return Err(RuntimeError::io(state_path, source)),
        }
        let bytes =
            fs::read(&state_path).map_err(|source| RuntimeError::io(&state_path, source))?;
        let state: RuntimeState =
            serde_json::from_slice(&bytes).map_err(|error| RuntimeError::InvalidState {
                message: format!("state file {} is invalid: {error}", state_path.display()),
            })?;
        for (field, value) in [
            ("active", state.active.as_deref()),
            ("previous", state.previous.as_deref()),
        ] {
            if let Some(id) = value {
                validate_runtime_id(id).map_err(|_| RuntimeError::InvalidState {
                    message: format!("state field `{field}` has invalid runtime id `{id}`"),
                })?;
            }
        }
        Ok(state)
    }

    fn write_state(&self, state: &RuntimeState) -> Result<(), RuntimeError> {
        self.ensure_base_dir()?;
        let mut bytes =
            serde_json::to_vec_pretty(state).map_err(|error| RuntimeError::InvalidState {
                message: format!("failed to serialize runtime state: {error}"),
            })?;
        bytes.push(b'\n');
        plin_core::atomic_write(&self.base_dir.join(STATE_FILE), &bytes).map_err(RuntimeError::from)
    }
}
