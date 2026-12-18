//! Open Tables feed manifest schema v1, curation policy validation, RFC 8785
//! JCS signing payload, and Ed25519 signature verification.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use ed25519_dalek::{Signature, Signer, SigningKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::encoding::{
    decode_base64_standard, encode_base64_standard, encode_lower_hex, is_lower_hex,
};
use crate::error::FeedError;
use crate::jcs::canonicalize_jcs;
use crate::keys::{validate_key_id, TrustStore, ED25519_ALGORITHM};
use crate::limits::{Limits, MAX_TABLE_PAYLOAD_BYTES};
use crate::policy::{validate_download_url, validate_reference_url, NetworkPolicy};

pub const FEED_SCHEMA: u32 = 1;
pub const PRODUCTION_FEED_ID: &str = "plin-open-tables";
pub const TEST_FEED_ID_PREFIX: &str = "test.";
pub const ENTRY_ID_MAX_LEN: usize = 128;
pub const SUPPORTED_RUNTIME: &str = "vpx109";

/// Explicit SPDX license allowlist for installable entries. Unknown licenses,
/// empty values, and `LicenseRef-*` expressions are rejected.
pub const ALLOWED_LICENSES: &[&str] = &[
    "CC0-1.0",
    "CC-BY-4.0",
    "CC-BY-SA-4.0",
    "MIT",
    "Apache-2.0",
    "GPL-3.0-or-later",
];

/// Top-level Open Tables feed manifest (schema 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feed {
    pub schema: u32,
    pub feed_id: String,
    pub feed_version: u64,
    pub generated_at: String,
    pub entries: Vec<FeedEntry>,
    pub signatures: Vec<FeedSignature>,
}

/// One curated table entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedEntry {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub license: String,
    pub license_url: String,
    pub evidence_url: String,
    pub source_url: String,
    pub download_url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub version: String,
    pub rom_free: bool,
    pub automation_allowed: bool,
    pub redistribution_allowed: bool,
    pub third_party_assets_cleared: bool,
    pub attribution: String,
    pub compatibility: Compatibility,
}

/// Runtime compatibility metadata for an entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Compatibility {
    pub runtime: String,
    pub min_runtime_version: String,
    pub required_plugins: Vec<String>,
}

/// One detached Ed25519 signature over the JCS canonical payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedSignature {
    pub key_id: String,
    pub algorithm: String,
    pub signature: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedUnsignedInput {
    schema: u32,
    feed_id: String,
    feed_version: u64,
    generated_at: String,
    entries: Vec<FeedEntry>,
    #[serde(default)]
    signatures: Vec<FeedSignature>,
}

/// Feed id classification for trust rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedClass {
    Production,
    Test,
}

/// A parsed and verified manifest plus the SHA-256 of its raw bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedFeed {
    pub feed: Feed,
    pub manifest_sha256: String,
}

/// Result of successful signature verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedSignatures {
    pub key_ids: Vec<String>,
}

fn check_manifest_size(actual: u64, limits: &Limits) -> Result<(), FeedError> {
    if actual > limits.manifest_max_bytes {
        return Err(FeedError::ManifestTooLarge {
            limit: limits.manifest_max_bytes,
            actual,
        });
    }
    Ok(())
}

/// Validates a feed id against safe-id syntax and the production/test naming
/// policy: `plin-open-tables` is production; only `test.`-prefixed safe ids are
/// test feeds.
pub fn classify_feed_id(feed_id: &str) -> Result<FeedClass, FeedError> {
    let reason = if feed_id.is_empty() {
        Some("must not be empty")
    } else if feed_id.len() > 128 {
        Some("must be at most 128 bytes")
    } else if !feed_id
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        Some("must start with a lowercase ASCII letter or digit")
    } else if !feed_id.as_bytes().iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
    }) {
        Some("may contain only lowercase ASCII letters, digits, `.`, `_`, and `-`")
    } else if feed_id.contains("..") {
        Some("must not contain `..`")
    } else {
        None
    };
    if let Some(reason) = reason {
        return Err(FeedError::UnsupportedFeedId {
            feed_id: format!("{feed_id}` is invalid: {reason}"),
        });
    }
    if feed_id == PRODUCTION_FEED_ID {
        return Ok(FeedClass::Production);
    }
    if let Some(rest) = feed_id.strip_prefix(TEST_FEED_ID_PREFIX) {
        if !rest.is_empty() {
            return Ok(FeedClass::Test);
        }
    }
    Err(FeedError::UnsupportedFeedId {
        feed_id: feed_id.to_string(),
    })
}

/// Validates an entry id: `[a-z0-9][a-z0-9._-]*`, at most 128 bytes, no `..`,
/// separator, or leading dot.
pub fn validate_entry_id(id: &str) -> Result<(), FeedError> {
    let reason = if id.is_empty() {
        Some("must not be empty")
    } else if id.len() > ENTRY_ID_MAX_LEN {
        Some("must be at most 128 bytes")
    } else if !id
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        Some("must start with a lowercase ASCII letter or digit")
    } else if !id.as_bytes().iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
    }) {
        Some("may contain only lowercase ASCII letters, digits, `.`, `_`, and `-`")
    } else if id.contains("..") {
        Some("must not contain `..`")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(FeedError::ManifestInvalid {
            field: "id".to_string(),
            message: format!("`{id}` {reason}"),
        }),
        None => Ok(()),
    }
}

fn validate_text_field(field: &str, value: &str) -> Result<(), FeedError> {
    if value.trim().is_empty() {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "must not be empty".to_string(),
        });
    }
    if value.chars().any(char::is_control) {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "must not contain control characters".to_string(),
        });
    }
    if value.len() > 4096 {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "must be at most 4096 bytes".to_string(),
        });
    }
    Ok(())
}

fn validate_plugin_name(field: &str, plugin: &str) -> Result<(), FeedError> {
    if plugin.is_empty() || plugin.len() > 128 {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "plugin names must be 1 to 128 bytes".to_string(),
        });
    }
    if !plugin
        .as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        || !plugin
            .as_bytes()
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        return Err(FeedError::ManifestInvalid {
            field: field.to_string(),
            message: "plugin names may contain only ASCII letters, digits, `.`, `_`, and `-`"
                .to_string(),
        });
    }
    Ok(())
}

impl Feed {
    /// Parses a manifest strictly, enforcing the manifest byte limit.
    pub fn from_json_bytes(bytes: &[u8], limits: &Limits) -> Result<Self, FeedError> {
        check_manifest_size(bytes.len() as u64, limits)?;
        serde_json::from_slice(bytes).map_err(|error| FeedError::MalformedJson {
            message: error.to_string(),
        })
    }

    /// Parses a manifest JSON string strictly.
    pub fn from_json_str(json: &str, limits: &Limits) -> Result<Self, FeedError> {
        Self::from_json_bytes(json.as_bytes(), limits)
    }

    /// Parses an unsigned manifest for offline signing; `signatures` may be
    /// omitted or empty.
    pub fn from_unsigned_json_bytes(bytes: &[u8], limits: &Limits) -> Result<Self, FeedError> {
        check_manifest_size(bytes.len() as u64, limits)?;
        let input: FeedUnsignedInput =
            serde_json::from_slice(bytes).map_err(|error| FeedError::MalformedJson {
                message: error.to_string(),
            })?;
        Ok(Self {
            schema: input.schema,
            feed_id: input.feed_id,
            feed_version: input.feed_version,
            generated_at: input.generated_at,
            entries: input.entries,
            signatures: input.signatures,
        })
    }

    /// Serializes as pretty JSON with a trailing newline.
    pub fn to_json_pretty(&self) -> Result<Vec<u8>, FeedError> {
        let mut bytes =
            serde_json::to_vec_pretty(self).map_err(|error| FeedError::MalformedJson {
                message: format!("failed to serialize feed manifest: {error}"),
            })?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Returns the RFC 8785 JCS canonical payload: the top-level object with
    /// the `signatures` field removed, recursively sorted object keys.
    pub fn canonical_payload(&self) -> Result<Vec<u8>, FeedError> {
        let mut value = serde_json::to_value(self).map_err(|error| FeedError::MalformedJson {
            message: format!("failed to encode canonical manifest: {error}"),
        })?;
        if let Some(object) = value.as_object_mut() {
            object.remove("signatures");
        } else {
            return Err(FeedError::ManifestInvalid {
                field: "manifest".to_string(),
                message: "top-level manifest must be a JSON object".to_string(),
            });
        }
        let canonical = canonicalize_jcs(&value)?;
        Ok(canonical.into_bytes())
    }

    /// Validates top-level fields and every entry (structure and curation
    /// policy) without checking signatures.
    pub fn validate_fields(
        &self,
        limits: &Limits,
        policy: &NetworkPolicy,
    ) -> Result<(), FeedError> {
        if self.schema != FEED_SCHEMA {
            return Err(FeedError::UnsupportedSchema(self.schema));
        }
        classify_feed_id(&self.feed_id)?;
        if self.feed_version == 0 {
            return Err(FeedError::ManifestInvalid {
                field: "feed_version".to_string(),
                message: "must be a positive integer".to_string(),
            });
        }
        validate_text_field("generated_at", &self.generated_at)?;
        if self.entries.len() > limits.max_entries {
            return Err(FeedError::TooManyEntries {
                limit: limits.max_entries,
                actual: self.entries.len(),
            });
        }
        let mut seen = HashSet::new();
        for (index, entry) in self.entries.iter().enumerate() {
            validate_entry(entry, index, limits, policy)?;
            if !seen.insert(entry.id.as_str()) {
                return Err(FeedError::DuplicateEntryId {
                    id: entry.id.clone(),
                });
            }
        }
        Ok(())
    }

    /// Validates signature envelope shape and rejects unsupported algorithms,
    /// invalid base64, invalid key ids, duplicate key ids, and empty lists.
    pub fn validate_signature_envelopes(&self) -> Result<(), FeedError> {
        if self.signatures.is_empty() {
            return Err(FeedError::ManifestInvalid {
                field: "signatures".to_string(),
                message: "must contain at least one signature".to_string(),
            });
        }
        let mut key_ids = HashSet::new();
        for (index, signature) in self.signatures.iter().enumerate() {
            validate_key_id(&signature.key_id).map_err(|error| FeedError::ManifestInvalid {
                field: format!("signatures[{index}].key_id"),
                message: error.to_string(),
            })?;
            if !key_ids.insert(signature.key_id.as_str()) {
                return Err(FeedError::ManifestInvalid {
                    field: format!("signatures[{index}].key_id"),
                    message: format!("duplicate signature key_id `{}`", signature.key_id),
                });
            }
            if signature.algorithm != ED25519_ALGORITHM {
                return Err(FeedError::UnsupportedAlgorithm {
                    algorithm: signature.algorithm.clone(),
                });
            }
            let decoded = decode_base64_standard(
                &signature.signature,
                &format!("signatures[{index}].signature"),
            )?;
            if decoded.len() != 64 {
                return Err(FeedError::ManifestInvalid {
                    field: format!("signatures[{index}].signature"),
                    message: format!(
                        "Ed25519 signature must decode to 64 bytes, found {}",
                        decoded.len()
                    ),
                });
            }
        }
        Ok(())
    }

    /// Validates manifest fields and signature envelopes.
    pub fn validate_structure(
        &self,
        limits: &Limits,
        policy: &NetworkPolicy,
    ) -> Result<(), FeedError> {
        self.validate_fields(limits, policy)?;
        self.validate_signature_envelopes()
    }

    /// Verifies at least one signature against a trusted key, enforcing
    /// production/test key separation and ignoring unknown keys when a valid
    /// trusted signature exists.
    pub fn verify_signatures(&self, trust: &TrustStore) -> Result<VerifiedSignatures, FeedError> {
        let class = classify_feed_id(&self.feed_id)?;
        self.validate_signature_envelopes()?;
        let payload = self.canonical_payload()?;
        let mut valid = Vec::new();
        let mut failed = Vec::new();
        let mut unknown = Vec::new();

        for signature in &self.signatures {
            let Some(trusted) = trust.get(&signature.key_id) else {
                unknown.push(signature.key_id.clone());
                continue;
            };
            match class {
                FeedClass::Production if trusted.test_only => {
                    return Err(FeedError::TestKeyNotAllowedForProduction {
                        key_id: signature.key_id.clone(),
                        feed_id: self.feed_id.clone(),
                    });
                }
                FeedClass::Test if !trusted.test_only => {
                    return Err(FeedError::NonTestKeyForTestFeed {
                        key_id: signature.key_id.clone(),
                        feed_id: self.feed_id.clone(),
                    });
                }
                _ => {}
            }
            let decoded = decode_base64_standard(
                &signature.signature,
                &format!("signatures[{}].signature", signature.key_id),
            )?;
            let parsed =
                Signature::from_slice(&decoded).map_err(|_| FeedError::InvalidSignature {
                    key_ids: vec![signature.key_id.clone()],
                })?;
            if trusted
                .verifying_key
                .verify_strict(&payload, &parsed)
                .is_ok()
            {
                valid.push(signature.key_id.clone());
            } else {
                failed.push(signature.key_id.clone());
            }
        }

        if !valid.is_empty() {
            return Ok(VerifiedSignatures { key_ids: valid });
        }
        if !failed.is_empty() {
            return Err(FeedError::InvalidSignature { key_ids: failed });
        }
        Err(FeedError::UnknownKey { key_ids: unknown })
    }

    /// Full validation: fields, curation policy, signature envelopes, and
    /// trusted Ed25519 signature.
    pub fn verify(
        &self,
        trust: &TrustStore,
        policy: &NetworkPolicy,
        limits: &Limits,
    ) -> Result<VerifiedSignatures, FeedError> {
        self.validate_fields(limits, policy)?;
        self.validate_signature_envelopes()?;
        self.verify_signatures(trust)
    }

    /// Returns the entry with the given id.
    pub fn entry(&self, id: &str) -> Option<&FeedEntry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Replaces or inserts a signature for `key_id`.
    pub fn set_signature(&mut self, signature: FeedSignature) {
        if let Some(existing) = self
            .signatures
            .iter_mut()
            .find(|item| item.key_id == signature.key_id)
        {
            *existing = signature;
        } else {
            self.signatures.push(signature);
        }
    }
}

fn validate_entry(
    entry: &FeedEntry,
    index: usize,
    limits: &Limits,
    policy: &NetworkPolicy,
) -> Result<(), FeedError> {
    let prefix = format!("entries[{index}]");
    validate_entry_id(&entry.id).map_err(|error| match error {
        FeedError::ManifestInvalid { message, .. } => FeedError::ManifestInvalid {
            field: format!("{prefix}.id"),
            message,
        },
        other => other,
    })?;
    validate_text_field(&format!("{prefix}.title"), &entry.title)?;
    if entry.authors.is_empty() {
        return Err(FeedError::ManifestInvalid {
            field: format!("{prefix}.authors"),
            message: "must contain at least one author".to_string(),
        });
    }
    for (author_index, author) in entry.authors.iter().enumerate() {
        validate_text_field(&format!("{prefix}.authors[{author_index}]"), author)?;
    }
    if !ALLOWED_LICENSES.contains(&entry.license.as_str()) {
        return Err(FeedError::ManifestInvalid {
            field: format!("{prefix}.license"),
            message: format!(
                "SPDX license `{}` is not in the allowlist: {}",
                entry.license,
                ALLOWED_LICENSES.join(", ")
            ),
        });
    }
    for (field, value) in [
        ("license_url", entry.license_url.as_str()),
        ("evidence_url", entry.evidence_url.as_str()),
        ("source_url", entry.source_url.as_str()),
    ] {
        validate_reference_url(value, policy).map_err(|error| match error {
            FeedError::InvalidUrl { .. } => error,
            other => FeedError::InvalidUrl {
                field: format!("{prefix}.{field}"),
                value: value.to_string(),
                reason: other.to_string(),
            },
        })?;
    }
    // Download URL is validated with the filename allowlist and fragment strip.
    validate_download_url(&entry.download_url, policy).map_err(|error| match error {
        FeedError::InvalidUrl { .. }
        | FeedError::PayloadFilenameRejected { .. }
        | FeedError::HostDenied { .. }
        | FeedError::NonHttpsUrl { .. }
        | FeedError::UnsupportedScheme { .. }
        | FeedError::NonPublicAddress { .. } => match error {
            FeedError::HostDenied { host, reason } => FeedError::HostDenied { host, reason },
            other => FeedError::InvalidUrl {
                field: format!("{prefix}.download_url"),
                value: entry.download_url.clone(),
                reason: other.to_string(),
            },
        },
        other => other,
    })?;
    if !is_lower_hex(&entry.sha256, 32) {
        return Err(FeedError::ManifestInvalid {
            field: format!("{prefix}.sha256"),
            message: "must be 64 lowercase hexadecimal characters".to_string(),
        });
    }
    let max_size = limits.payload_max_bytes.min(MAX_TABLE_PAYLOAD_BYTES);
    if entry.size_bytes == 0 || entry.size_bytes > max_size {
        return Err(FeedError::ManifestInvalid {
            field: format!("{prefix}.size_bytes"),
            message: format!("must be between 1 and {max_size} bytes"),
        });
    }
    semver::Version::parse(&entry.version).map_err(|error| FeedError::ManifestInvalid {
        field: format!("{prefix}.version"),
        message: format!("`{}` is not strict semver: {error}", entry.version),
    })?;
    for (field, value) in [
        ("rom_free", entry.rom_free),
        ("automation_allowed", entry.automation_allowed),
        ("redistribution_allowed", entry.redistribution_allowed),
        (
            "third_party_assets_cleared",
            entry.third_party_assets_cleared,
        ),
    ] {
        if !value {
            return Err(FeedError::ManifestInvalid {
                field: format!("{prefix}.{field}"),
                message: "must be true for installable entries".to_string(),
            });
        }
    }
    validate_text_field(&format!("{prefix}.attribution"), &entry.attribution)?;
    if entry.compatibility.runtime != SUPPORTED_RUNTIME {
        return Err(FeedError::ManifestInvalid {
            field: format!("{prefix}.compatibility.runtime"),
            message: format!(
                "unsupported runtime `{}` (expected `{SUPPORTED_RUNTIME}`)",
                entry.compatibility.runtime
            ),
        });
    }
    validate_text_field(
        &format!("{prefix}.compatibility.min_runtime_version"),
        &entry.compatibility.min_runtime_version,
    )?;
    semver::Version::parse(&entry.compatibility.min_runtime_version).map_err(|error| {
        FeedError::ManifestInvalid {
            field: format!("{prefix}.compatibility.min_runtime_version"),
            message: format!("not strict semver: {error}"),
        }
    })?;
    let mut plugins = HashSet::new();
    for (plugin_index, plugin) in entry.compatibility.required_plugins.iter().enumerate() {
        let field = format!("{prefix}.compatibility.required_plugins[{plugin_index}]");
        validate_plugin_name(&field, plugin)?;
        if !plugins.insert(plugin.as_str()) {
            return Err(FeedError::ManifestInvalid {
                field,
                message: format!("duplicate required plugin `{plugin}`"),
            });
        }
    }
    Ok(())
}

/// Signs `feed` with Ed25519 over its JCS canonical payload (signatures
/// excluded) and inserts or replaces the signature for `key_id`. Never logs
/// key material.
pub fn sign_feed(
    feed: &mut Feed,
    signing_key: &SigningKey,
    key_id: impl AsRef<str>,
) -> Result<(), FeedError> {
    let key_id = key_id.as_ref();
    validate_key_id(key_id)?;
    let payload = feed.canonical_payload()?;
    let signature = signing_key.sign(&payload);
    feed.set_signature(FeedSignature {
        key_id: key_id.to_string(),
        algorithm: ED25519_ALGORITHM.to_string(),
        signature: encode_base64_standard(&signature.to_bytes()),
    });
    Ok(())
}

/// Reads a manifest file with size and symlink guards.
pub fn read_manifest_bytes(path: &Path, limits: &Limits) -> Result<Vec<u8>, FeedError> {
    let metadata = std::fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(FeedError::SymlinkRejected {
            path: path.to_path_buf(),
        });
    }
    if !metadata.file_type().is_file() {
        return Err(FeedError::UnsafePath {
            path: path.to_path_buf(),
            reason: "manifest path is not a regular file".to_string(),
        });
    }
    check_manifest_size(metadata.len(), limits)?;
    let file = File::open(path).map_err(|source| FeedError::io(path, source))?;
    let mut bytes = Vec::new();
    file.take(limits.manifest_max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|source| FeedError::io(path, source))?;
    check_manifest_size(bytes.len() as u64, limits)?;
    Ok(bytes)
}

/// Parses and fully verifies manifest bytes against trust, network policy, and
/// limits. Returns the verified feed and SHA-256 of the manifest bytes.
pub fn verify_manifest_bytes(
    bytes: &[u8],
    trust: &TrustStore,
    policy: &NetworkPolicy,
    limits: &Limits,
) -> Result<VerifiedFeed, FeedError> {
    let feed = Feed::from_json_bytes(bytes, limits)?;
    feed.verify(trust, policy, limits)?;
    let manifest_sha256 = encode_lower_hex(&Sha256::digest(bytes));
    Ok(VerifiedFeed {
        feed,
        manifest_sha256,
    })
}

/// Reads and fully verifies a manifest file (read-only; no network).
pub fn load_verified_manifest(
    path: &Path,
    trust: &TrustStore,
    policy: &NetworkPolicy,
    limits: &Limits,
) -> Result<VerifiedFeed, FeedError> {
    let bytes = read_manifest_bytes(path, limits)?;
    verify_manifest_bytes(&bytes, trust, policy, limits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::TrustStore;
    use ed25519_dalek::SigningKey;
    use serde_json::Value;

    fn signing_key(seed: u8) -> SigningKey {
        SigningKey::from_bytes(&[seed; 32])
    }

    fn entry() -> FeedEntry {
        FeedEntry {
            id: "org.plin.demo-table".to_string(),
            title: "Plin Demo Table".to_string(),
            authors: vec!["Plin contributors".to_string()],
            license: "CC-BY-4.0".to_string(),
            license_url: "https://example.org/plin-demo/license".to_string(),
            evidence_url: "https://example.org/plin-demo/redistribution-evidence".to_string(),
            source_url: "https://example.org/plin-demo/source".to_string(),
            download_url: "https://example.org/plin-demo/demo-table-1.2.0.vpx".to_string(),
            sha256: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_string(),
            size_bytes: 1843200,
            version: "1.2.0".to_string(),
            rom_free: true,
            automation_allowed: true,
            redistribution_allowed: true,
            third_party_assets_cleared: true,
            attribution: "Plin Demo Table by Plin contributors, CC-BY-4.0".to_string(),
            compatibility: Compatibility {
                runtime: "vpx109".to_string(),
                min_runtime_version: "10.9.0".to_string(),
                required_plugins: Vec::new(),
            },
        }
    }

    fn feed() -> Feed {
        Feed {
            schema: 1,
            feed_id: "test.open-tables".to_string(),
            feed_version: 7,
            generated_at: "2026-12-18T12:00:00Z".to_string(),
            entries: vec![entry()],
            signatures: Vec::new(),
        }
    }

    fn signed_feed(seed: u8, key_id: &str) -> Feed {
        let key = signing_key(seed);
        let mut feed = feed();
        sign_feed(&mut feed, &key, key_id).unwrap();
        feed
    }

    fn trust_for(seed: u8, key_id: &str, test_only: bool) -> TrustStore {
        let key = signing_key(seed);
        let mut trust = TrustStore::new();
        trust
            .add_key(key_id, key.verifying_key().to_bytes(), test_only)
            .unwrap();
        trust
    }

    #[test]
    fn canonical_payload_is_jcs_without_signatures() {
        let mut feed = feed();
        let before = feed.canonical_payload().unwrap();
        sign_feed(&mut feed, &signing_key(1), "test-key").unwrap();
        let after = feed.canonical_payload().unwrap();
        assert_eq!(before, after);
        let text = String::from_utf8(after).unwrap();
        assert!(!text.contains("signatures"));
        assert!(text.starts_with("{\"entries\":["));
        // Keys sorted: compatibility < ... and runtime/min_runtime_version/required_plugins sorted.
        let value: Value = serde_json::from_str(&text).unwrap();
        let reserialized = canonicalize_jcs(&value).unwrap();
        assert_eq!(text, reserialized);
        assert!(text.contains("\"compatibility\":{\"min_runtime_version\":\"10.9.0\",\"required_plugins\":[],\"runtime\":\"vpx109\"}"));
    }

    #[test]
    fn sign_and_verify_round_trip_and_tamper_detection() {
        let limits = Limits::default();
        let policy = NetworkPolicy::production();
        let trust = trust_for(1, "test-key", true);
        let feed = signed_feed(1, "test-key");
        feed.verify(&trust, &policy, &limits).unwrap();

        let mut tampered = feed.clone();
        tampered.entries[0].title = "Tampered".to_string();
        let error = tampered.verify(&trust, &policy, &limits).unwrap_err();
        assert!(matches!(error, FeedError::InvalidSignature { .. }));

        let mut tampered_sig = feed.clone();
        let mut sig_bytes =
            decode_base64_standard(&tampered_sig.signatures[0].signature, "signature").unwrap();
        sig_bytes[0] ^= 0x01;
        tampered_sig.signatures[0].signature = encode_base64_standard(&sig_bytes);
        assert!(matches!(
            tampered_sig.verify(&trust, &policy, &limits),
            Err(FeedError::InvalidSignature { .. })
        ));
    }

    #[test]
    fn rejects_unknown_key_wrong_algorithm_and_invalid_base64() {
        let limits = Limits::default();
        let policy = NetworkPolicy::production();
        let feed = signed_feed(1, "test-key");
        let other_trust = trust_for(2, "test-key", true);
        assert!(matches!(
            feed.verify(&other_trust, &policy, &limits),
            Err(FeedError::InvalidSignature { .. })
        ));
        let empty_trust = TrustStore::new();
        assert!(matches!(
            feed.verify(&empty_trust, &policy, &limits),
            Err(FeedError::UnknownKey { .. })
        ));

        let mut wrong_alg = feed.clone();
        wrong_alg.signatures[0].algorithm = "rsa".to_string();
        assert!(matches!(
            wrong_alg.verify(&trust_for(1, "test-key", true), &policy, &limits),
            Err(FeedError::UnsupportedAlgorithm { .. })
        ));

        let mut bad_b64 = feed.clone();
        bad_b64.signatures[0].signature = "!!!not-base64!!!".to_string();
        let error = bad_b64
            .verify(&trust_for(1, "test-key", true), &policy, &limits)
            .unwrap_err();
        assert!(matches!(
            error,
            FeedError::InvalidBase64 { .. } | FeedError::MalformedJson { .. }
        ));
        let mut unpadded = feed;
        unpadded.signatures[0].signature = unpadded.signatures[0]
            .signature
            .trim_end_matches('=')
            .to_string();
        assert!(unpadded
            .verify(&trust_for(1, "test-key", true), &policy, &limits)
            .is_err());
    }

    #[test]
    fn key_rotation_accepts_old_or_new_and_ignores_unknown_keys() {
        let limits = Limits::default();
        let policy = NetworkPolicy::production();
        let old = signed_feed(1, "old-key");
        let mut new = signed_feed(2, "new-key");
        // Keep both signatures for overlap.
        new.set_signature(old.signatures[0].clone());
        let mut trust = TrustStore::new();
        trust
            .add_key("old-key", signing_key(1).verifying_key().to_bytes(), true)
            .unwrap();
        trust
            .add_key("new-key", signing_key(2).verifying_key().to_bytes(), true)
            .unwrap();
        new.verify(&trust, &policy, &limits).unwrap();

        let mut rotated_only = signed_feed(2, "new-key");
        rotated_only.set_signature(FeedSignature {
            key_id: "retired-key".to_string(),
            algorithm: "ed25519".to_string(),
            signature: old.signatures[0].signature.clone(),
        });
        let verified = rotated_only.verify(&trust, &policy, &limits).unwrap();
        assert_eq!(verified.key_ids, vec!["new-key"]);

        let mut old_only = old.clone();
        old_only.set_signature(FeedSignature {
            key_id: "unknown-key".to_string(),
            algorithm: "ed25519".to_string(),
            signature: old.signatures[0].signature.clone(),
        });
        old_only.verify(&trust, &policy, &limits).unwrap();
    }

    #[test]
    fn enforces_production_and_test_key_separation() {
        let limits = Limits::default();
        let policy = NetworkPolicy::production();
        let mut production_feed = feed();
        production_feed.feed_id = PRODUCTION_FEED_ID.to_string();
        sign_feed(&mut production_feed, &signing_key(1), "test-key").unwrap();
        let test_trust = trust_for(1, "test-key", true);
        let error = production_feed
            .verify(&test_trust, &policy, &limits)
            .unwrap_err();
        assert!(matches!(
            error,
            FeedError::TestKeyNotAllowedForProduction { .. }
        ));

        let mut test_feed = signed_feed(2, "prod-key");
        let prod_trust = trust_for(2, "prod-key", false);
        let error = test_feed.verify(&prod_trust, &policy, &limits).unwrap_err();
        assert!(matches!(error, FeedError::NonTestKeyForTestFeed { .. }));

        // Valid production feed signed with production key.
        let mut good = feed();
        good.feed_id = PRODUCTION_FEED_ID.to_string();
        sign_feed(&mut good, &signing_key(3), "prod-key").unwrap();
        good.verify(&trust_for(3, "prod-key", false), &policy, &limits)
            .unwrap();

        // Unsupported feed ids are rejected.
        test_feed.feed_id = "someone-elses-feed".to_string();
        assert!(matches!(
            classify_feed_id(&test_feed.feed_id),
            Err(FeedError::UnsupportedFeedId { .. })
        ));
    }

    #[test]
    fn strict_json_rejects_unknown_duplicate_and_float_fields() {
        let limits = Limits::default();
        let mut feed = feed();
        sign_feed(&mut feed, &signing_key(1), "test-key").unwrap();
        let text = String::from_utf8(feed.to_json_pretty().unwrap()).unwrap();
        assert!(Feed::from_json_str(&text, &limits).is_ok());

        let unknown_top = text.replacen("\"schema\": 1,", "\"schema\": 1,\n  \"extra\": true,", 1);
        assert!(matches!(
            Feed::from_json_str(&unknown_top, &limits),
            Err(FeedError::MalformedJson { .. })
        ));

        let duplicate_top = text.replacen("\"schema\": 1,", "\"schema\": 1,\n  \"schema\": 1,", 1);
        assert!(matches!(
            Feed::from_json_str(&duplicate_top, &limits),
            Err(FeedError::MalformedJson { .. })
        ));

        let unknown_entry = text.replacen(
            "\"title\": \"Plin Demo Table\",",
            "\"title\": \"Plin Demo Table\",\n      \"unknown\": 1,",
            1,
        );
        assert!(Feed::from_json_str(&unknown_entry, &limits).is_err());

        let duplicate_entry = text.replacen(
            "\"title\": \"Plin Demo Table\",",
            "\"title\": \"Plin Demo Table\",\n      \"title\": \"Dup\",",
            1,
        );
        assert!(Feed::from_json_str(&duplicate_entry, &limits).is_err());

        let float_version = text.replacen("\"feed_version\": 7,", "\"feed_version\": 7.5,", 1);
        assert!(Feed::from_json_str(&float_version, &limits).is_err());
        let nonfinite = text.replacen("\"feed_version\": 7,", "\"feed_version\": NaN,", 1);
        assert!(Feed::from_json_str(&nonfinite, &limits).is_err());
    }

    #[test]
    fn unsigned_parse_allows_missing_or_empty_signatures() {
        let limits = Limits::default();
        let mut feed = feed();
        sign_feed(&mut feed, &signing_key(1), "test-key").unwrap();
        let mut value: Value =
            serde_json::from_str(&String::from_utf8(feed.to_json_pretty().unwrap()).unwrap())
                .unwrap();
        value.as_object_mut().unwrap().remove("signatures");
        let parsed = Feed::from_unsigned_json_bytes(value.to_string().as_bytes(), &limits).unwrap();
        assert!(parsed.signatures.is_empty());
        assert_eq!(parsed.entries.len(), 1);
    }

    fn assert_invalid(mut mutate: impl FnMut(&mut Feed), expected_field_fragment: &str) {
        let limits = Limits::default();
        let policy = NetworkPolicy::production();
        let mut feed = feed();
        mutate(&mut feed);
        let error = feed.validate_fields(&limits, &policy).unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains(expected_field_fragment) || text.contains("rejected"),
            "expected `{expected_field_fragment}` in error `{text}` for mutation"
        );
    }

    #[test]
    fn rejects_invalid_entry_metadata_and_licenses() {
        assert_invalid(
            |feed| feed.entries[0].license = "LicenseRef-Proprietary".into(),
            "license",
        );
        assert_invalid(|feed| feed.entries[0].license = "".into(), "license");
        assert_invalid(
            |feed| feed.entries[0].license = "GPL-3.0-or-later-extra".into(),
            "license",
        );
        assert_invalid(|feed| feed.entries[0].license_url.clear(), "license_url");
        assert_invalid(|feed| feed.entries[0].evidence_url.clear(), "evidence_url");
        assert_invalid(|feed| feed.entries[0].source_url.clear(), "source_url");
        assert_invalid(
            |feed| feed.entries[0].license_url = "http://example.org/l".into(),
            "license_url",
        );
        assert_invalid(
            |feed| feed.entries[0].evidence_url = "https://vpuniverse.com/x".into(),
            "evidence_url",
        );
        assert_invalid(|feed| feed.entries[0].authors.clear(), "authors");
        assert_invalid(|feed| feed.entries[0].authors[0] = "".into(), "authors");
        assert_invalid(|feed| feed.entries[0].title = "".into(), "title");
        assert_invalid(
            |feed| feed.entries[0].attribution = "  ".into(),
            "attribution",
        );
        assert_invalid(|feed| feed.entries[0].rom_free = false, "rom_free");
        assert_invalid(
            |feed| feed.entries[0].automation_allowed = false,
            "automation_allowed",
        );
        assert_invalid(
            |feed| feed.entries[0].redistribution_allowed = false,
            "redistribution_allowed",
        );
        assert_invalid(
            |feed| feed.entries[0].third_party_assets_cleared = false,
            "third_party_assets_cleared",
        );
        assert_invalid(|feed| feed.entries[0].version = "v1.2.0".into(), "version");
        assert_invalid(|feed| feed.entries[0].sha256 = "ABC".into(), "sha256");
        assert_invalid(|feed| feed.entries[0].sha256 = "A".repeat(64), "sha256");
        assert_invalid(|feed| feed.entries[0].size_bytes = 0, "size_bytes");
        assert_invalid(
            |feed| feed.entries[0].size_bytes = MAX_TABLE_PAYLOAD_BYTES + 1,
            "size_bytes",
        );
        assert_invalid(
            |feed| feed.entries[0].compatibility.runtime = "vpx108".into(),
            "runtime",
        );
        assert_invalid(
            |feed| feed.entries[0].compatibility.min_runtime_version = "".into(),
            "min_runtime_version",
        );
        assert_invalid(
            |feed| feed.entries[0].compatibility.required_plugins = vec!["".into()],
            "required_plugins",
        );
        assert_invalid(
            |feed| feed.entries[0].compatibility.required_plugins = vec!["a".into(), "a".into()],
            "required_plugins",
        );
        assert_invalid(|feed| feed.entries[0].id = "Bad/Id".into(), "id");
        assert_invalid(|feed| feed.entries[0].id = ".hidden".into(), "id");
        assert_invalid(|feed| feed.entries[0].id = "../escape".into(), "id");
        assert_invalid(
            |feed| feed.entries[0].download_url = "https://example.org/demo.exe".into(),
            "download_url",
        );
        assert_invalid(
            |feed| {
                let duplicate = feed.entries[0].clone();
                feed.entries.push(duplicate);
            },
            "duplicate",
        );
    }

    #[test]
    fn enforces_feed_schema_version_limits_and_duplicate_ids() {
        let policy = NetworkPolicy::production();
        let mut schema_feed = feed();
        schema_feed.schema = 2;
        assert!(matches!(
            schema_feed.validate_fields(&Limits::default(), &policy),
            Err(FeedError::UnsupportedSchema(2))
        ));
        let mut zero_version = feed();
        zero_version.feed_version = 0;
        assert!(zero_version
            .validate_fields(&Limits::default(), &policy)
            .is_err());
        let mut multi = feed();
        multi.entries.push(FeedEntry {
            id: "second".to_string(),
            ..multi.entries[0].clone()
        });
        let limits = Limits::default().with_max_entries(1);
        assert!(matches!(
            multi.validate_fields(&limits, &policy),
            Err(FeedError::TooManyEntries { .. })
        ));
        assert!(multi.validate_fields(&Limits::default(), &policy).is_ok());

        let mut duplicate = multi;
        duplicate.entries[1].id = duplicate.entries[0].id.clone();
        assert!(matches!(
            duplicate.validate_fields(&Limits::default(), &policy),
            Err(FeedError::DuplicateEntryId { .. })
        ));
    }

    #[test]
    fn manifest_payload_limits_are_injectable_and_enforced() {
        let policy = NetworkPolicy::production();
        let small = Limits::default().with_payload_max_bytes(1024);
        let error = feed().validate_fields(&small, &policy).unwrap_err();
        assert!(error.to_string().contains("size_bytes"));

        let mut signed = feed();
        sign_feed(&mut signed, &signing_key(1), "test-key").unwrap();
        let bytes = signed.to_json_pretty().unwrap();
        let limits = Limits::default().with_manifest_max_bytes((bytes.len() - 1) as u64);
        assert!(matches!(
            Feed::from_json_bytes(&bytes, &limits),
            Err(FeedError::ManifestTooLarge { .. })
        ));
    }

    #[test]
    fn accepts_all_allowlisted_licenses_and_sorted_compatibility_fields() {
        let policy = NetworkPolicy::production();
        for license in ALLOWED_LICENSES {
            let mut candidate = feed();
            candidate.entries[0].license = (*license).to_string();
            candidate
                .validate_fields(&Limits::default(), &policy)
                .unwrap();
        }
    }
}
