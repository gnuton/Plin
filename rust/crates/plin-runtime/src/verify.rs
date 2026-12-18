//! Signature, policy, and allowlist-only filesystem payload verification.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use ed25519_dalek::Signature;
use sha2::{Digest, Sha256};

use crate::error::RuntimeError;
use crate::glibc::GlibcVersion;
use crate::manifest::{decode_lower_hex, encode_lower_hex, RuntimeFile, RuntimeManifest};
use crate::trust::TrustStore;

/// Policy applied to a manifest before signature trust and filesystem checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyPolicy {
    /// Allowed manifest `target` values (for example `linux-x86_64`).
    pub allowed_targets: Vec<String>,
    /// Allowed manifest `adapter` values (for example `vpx109`).
    pub allowed_adapters: Vec<String>,
    /// Maximum accepted `glibc_floor`, compared numerically.
    pub max_glibc: GlibcVersion,
}

impl VerifyPolicy {
    pub fn new(
        allowed_targets: impl IntoIterator<Item = impl Into<String>>,
        allowed_adapters: impl IntoIterator<Item = impl Into<String>>,
        max_glibc: GlibcVersion,
    ) -> Self {
        Self {
            allowed_targets: allowed_targets.into_iter().map(Into::into).collect(),
            allowed_adapters: allowed_adapters.into_iter().map(Into::into).collect(),
            max_glibc,
        }
    }
}

/// Result of verifying a runtime payload directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedRuntime {
    /// Root of the verified payload files (not the manifest or runtime root).
    pub root: PathBuf,
    pub manifest: RuntimeManifest,
}

/// Verifies manifest structure, policy, and at least one trusted signature.
pub fn verify_manifest(
    manifest: &RuntimeManifest,
    trust: &TrustStore,
    policy: &VerifyPolicy,
) -> Result<(), RuntimeError> {
    manifest.validate_structure()?;
    verify_policy(manifest, policy)?;
    verify_signature(manifest, trust)
}

/// Verifies target/adapter allowlists and numeric glibc floor.
pub fn verify_policy(
    manifest: &RuntimeManifest,
    policy: &VerifyPolicy,
) -> Result<(), RuntimeError> {
    if !policy
        .allowed_targets
        .iter()
        .any(|target| target == &manifest.signed.target)
    {
        return Err(RuntimeError::PolicyRejected {
            field: "target".to_string(),
            value: manifest.signed.target.clone(),
            message: format!(
                "allowed targets: {}",
                if policy.allowed_targets.is_empty() {
                    "<none>".to_string()
                } else {
                    policy.allowed_targets.join(", ")
                }
            ),
        });
    }
    if !policy
        .allowed_adapters
        .iter()
        .any(|adapter| adapter == &manifest.signed.adapter)
    {
        return Err(RuntimeError::PolicyRejected {
            field: "adapter".to_string(),
            value: manifest.signed.adapter.clone(),
            message: format!(
                "allowed adapters: {}",
                if policy.allowed_adapters.is_empty() {
                    "<none>".to_string()
                } else {
                    policy.allowed_adapters.join(", ")
                }
            ),
        });
    }
    let floor = GlibcVersion::parse(&manifest.signed.glibc_floor).map_err(|reason| {
        RuntimeError::ManifestInvalid {
            field: "signed.glibc_floor".to_string(),
            message: reason,
        }
    })?;
    if floor > policy.max_glibc {
        return Err(RuntimeError::PolicyRejected {
            field: "glibc_floor".to_string(),
            value: manifest.signed.glibc_floor.clone(),
            message: format!("exceeds maximum supported glibc {}", policy.max_glibc),
        });
    }
    Ok(())
}

/// Verifies that at least one signature matches a trusted key.
///
/// Unknown key IDs are ignored when another trusted signature is valid. If no
/// signature verifies, trusted signatures with bad cryptographic material are
/// reported as [`RuntimeError::InvalidSignature`]; otherwise all signatures
/// were unknown and [`RuntimeError::UnknownKey`] is returned.
pub fn verify_signature(
    manifest: &RuntimeManifest,
    trust: &TrustStore,
) -> Result<(), RuntimeError> {
    manifest.validate_structure()?;
    let payload = manifest.canonical_payload()?;
    let mut unknown_keys = Vec::new();
    let mut failed_keys = Vec::new();

    for signature in &manifest.signatures {
        let Some(verifying_key) = trust.verifying_key(&signature.key_id) else {
            unknown_keys.push(signature.key_id.clone());
            continue;
        };
        let signature_bytes = decode_lower_hex(&signature.signature, 64).map_err(|reason| {
            RuntimeError::InvalidHex {
                field: format!("signatures[{}].signature", signature.key_id),
                reason,
            }
        })?;
        let parsed_signature = Signature::from_slice(&signature_bytes).map_err(|_| {
            RuntimeError::InvalidSignature {
                key_ids: vec![signature.key_id.clone()],
            }
        })?;
        match verifying_key.verify_strict(&payload, &parsed_signature) {
            Ok(()) => return Ok(()),
            Err(_) => failed_keys.push(signature.key_id.clone()),
        }
    }

    if !failed_keys.is_empty() {
        return Err(RuntimeError::InvalidSignature {
            key_ids: failed_keys,
        });
    }
    Err(RuntimeError::UnknownKey {
        key_ids: unknown_keys,
    })
}

/// Verifies a manifest and the contents of a payload directory.
///
/// Every listed file must exist as a regular non-symlink file with matching
/// size and SHA-256. Any unlisted file, symlink, or directory in the payload
/// is rejected, as are directories at listed file paths and missing files.
pub fn verify_payload(
    dir: &Path,
    manifest: &RuntimeManifest,
    trust: &TrustStore,
    policy: &VerifyPolicy,
) -> Result<VerifiedRuntime, RuntimeError> {
    verify_manifest(manifest, trust, policy)?;

    let metadata = fs::symlink_metadata(dir).map_err(|source| RuntimeError::io(dir, source))?;
    if metadata.file_type().is_symlink() {
        return Err(RuntimeError::SymlinkRejected {
            path: dir.to_path_buf(),
        });
    }
    if !metadata.file_type().is_dir() {
        return Err(RuntimeError::PayloadRootNotDirectory {
            path: dir.to_path_buf(),
        });
    }

    let mut allowed_files: BTreeMap<&str, &RuntimeFile> = BTreeMap::new();
    for file in &manifest.signed.files {
        allowed_files.insert(file.path.as_str(), file);
    }
    let mut allowed_dirs: BTreeSet<String> = BTreeSet::new();
    for file in &manifest.signed.files {
        let parts: Vec<&str> = file.path.split('/').collect();
        for end in 1..parts.len() {
            allowed_dirs.insert(parts[..end].join("/"));
        }
    }

    let mut seen = BTreeSet::new();
    walk_payload(dir, "", &allowed_files, &allowed_dirs, &mut seen)?;

    for file in &manifest.signed.files {
        if !seen.contains(&file.path) {
            return Err(RuntimeError::MissingFile {
                path: file.path.clone(),
            });
        }
    }

    Ok(VerifiedRuntime {
        root: dir.to_path_buf(),
        manifest: manifest.clone(),
    })
}

fn walk_payload(
    root: &Path,
    relative_dir: &str,
    allowed_files: &BTreeMap<&str, &RuntimeFile>,
    allowed_dirs: &BTreeSet<String>,
    seen: &mut BTreeSet<String>,
) -> Result<(), RuntimeError> {
    let current_dir = if relative_dir.is_empty() {
        root.to_path_buf()
    } else {
        manifest_join(root, relative_dir)
    };
    let read_dir =
        fs::read_dir(&current_dir).map_err(|source| RuntimeError::io(&current_dir, source))?;
    let mut names = Vec::new();
    for entry in read_dir {
        let entry = entry.map_err(|source| RuntimeError::io(&current_dir, source))?;
        names.push(entry.file_name());
    }
    names.sort();

    for name in names {
        let name = name
            .into_string()
            .map_err(|name| RuntimeError::InvalidPayloadPath {
                path: current_dir.join(name),
            })?;
        let relative = if relative_dir.is_empty() {
            name
        } else {
            format!("{relative_dir}/{name}")
        };
        let full_path = manifest_join(root, &relative);
        let metadata = fs::symlink_metadata(&full_path)
            .map_err(|source| RuntimeError::io(&full_path, source))?;
        let file_type = metadata.file_type();

        if file_type.is_symlink() {
            return Err(RuntimeError::SymlinkRejected { path: full_path });
        }
        if file_type.is_dir() {
            if allowed_files.contains_key(relative.as_str()) {
                return Err(RuntimeError::DirectoryAtFilePath { path: relative });
            }
            if !allowed_dirs.contains(&relative) {
                return Err(RuntimeError::UnlistedEntry { path: relative });
            }
            walk_payload(root, &relative, allowed_files, allowed_dirs, seen)?;
        } else if file_type.is_file() {
            let Some(expected) = allowed_files.get(relative.as_str()) else {
                return Err(RuntimeError::UnlistedEntry { path: relative });
            };
            if metadata.len() != expected.size_bytes {
                return Err(RuntimeError::SizeMismatch {
                    path: relative,
                    expected: expected.size_bytes,
                    actual: metadata.len(),
                });
            }
            let bytes =
                fs::read(&full_path).map_err(|source| RuntimeError::io(&full_path, source))?;
            let digest = Sha256::digest(&bytes);
            if encode_lower_hex(&digest) != expected.sha256 {
                return Err(RuntimeError::HashMismatch { path: relative });
            }
            seen.insert(relative);
        } else {
            return Err(RuntimeError::UnlistedEntry { path: relative });
        }
    }
    Ok(())
}

pub(crate) fn manifest_join(root: &Path, relative: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for component in relative.split('/') {
        path.push(component);
    }
    path
}
