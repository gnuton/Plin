//! Runtime manifest schema v1 and canonical signing payload.
//!
//! # Canonical signing contract
//!
//! A manifest is JSON with top-level `schema`, `signed`, and `signatures`.
//! Ed25519 signatures are computed over the compact UTF-8 JSON serialization
//! of the `signed` object with:
//!
//! * struct fields serialized in the declaration order below;
//! * `files` sorted ascending by `path` (bytewise Rust `str` ordering);
//! * no insignificant whitespace, no BOM, and no `signatures` field;
//! * standard `serde_json` string escaping.
//!
//! Parsing uses strict serde structs with `deny_unknown_fields`, so unknown
//! fields and duplicate JSON fields (duplicate struct fields) are rejected.
//! Duplicate file paths are rejected explicitly.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::error::RuntimeError;
use crate::glibc::GlibcVersion;

pub const RUNTIME_MANIFEST_SCHEMA: u32 = 1;
pub const ED25519_ALGORITHM: &str = "ed25519";
pub const RUNTIME_ID_MAX_LEN: usize = 128;

/// Top-level schema-v1 runtime manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeManifest {
    pub schema: u32,
    pub signed: SignedRuntime,
    pub signatures: Vec<RuntimeSignature>,
}

/// Signed payload of a runtime manifest. Only these fields are covered by the
/// Ed25519 signature (via [`canonical_payload_bytes`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedRuntime {
    pub runtime_id: String,
    pub version: String,
    pub adapter: String,
    pub target: String,
    pub vpx_commit: String,
    pub glibc_floor: String,
    pub created_at: String,
    pub files: Vec<RuntimeFile>,
}

/// One allowlisted file in a runtime payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeFile {
    pub path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub executable: bool,
}

/// One detached signature entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSignature {
    pub key_id: String,
    pub algorithm: String,
    pub signature: String,
}

/// Returns the deterministic canonical byte string signed by Ed25519.
///
/// Files are sorted by path and the `signed` struct is serialized compactly
/// with `serde_json`; signatures are never part of the signed payload.
pub fn canonical_payload_bytes(signed: &SignedRuntime) -> Result<Vec<u8>, RuntimeError> {
    let mut canonical = signed.clone();
    canonical
        .files
        .sort_by(|left, right| left.path.cmp(&right.path));
    serde_json::to_vec(&canonical).map_err(|error| RuntimeError::MalformedJson {
        message: format!("failed to serialize canonical signed payload: {error}"),
    })
}

impl SignedRuntime {
    /// Convenience wrapper around [`canonical_payload_bytes`].
    pub fn canonical_bytes(&self) -> Result<Vec<u8>, RuntimeError> {
        canonical_payload_bytes(self)
    }
}

impl RuntimeManifest {
    /// Parses a manifest strictly. Duplicate/unknown fields and malformed
    /// JSON are rejected; semantic validation is [`Self::validate_structure`].
    pub fn from_json_str(json: &str) -> Result<Self, RuntimeError> {
        serde_json::from_str(json).map_err(|error| RuntimeError::MalformedJson {
            message: error.to_string(),
        })
    }

    /// Parses and semantically validates a manifest.
    pub fn parse_validated(json: &str) -> Result<Self, RuntimeError> {
        let manifest = Self::from_json_str(json)?;
        manifest.validate_structure()?;
        Ok(manifest)
    }

    /// Serializes the manifest as pretty JSON with a trailing newline.
    pub fn to_json_pretty(&self) -> Result<Vec<u8>, RuntimeError> {
        let mut bytes =
            serde_json::to_vec_pretty(self).map_err(|error| RuntimeError::MalformedJson {
                message: format!("failed to serialize runtime manifest: {error}"),
            })?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    /// Returns the canonical bytes covered by signatures.
    pub fn canonical_payload(&self) -> Result<Vec<u8>, RuntimeError> {
        canonical_payload_bytes(&self.signed)
    }

    /// Validates schema, non-empty fields, runtime id, glibc floor, file
    /// paths/hashes, and signature envelope shape without checking trust.
    pub fn validate_structure(&self) -> Result<(), RuntimeError> {
        if self.schema != RUNTIME_MANIFEST_SCHEMA {
            return Err(RuntimeError::UnsupportedSchema(self.schema));
        }

        let signed = &self.signed;
        validate_runtime_id(&signed.runtime_id)?;
        validate_non_empty_field("signed.version", &signed.version)?;
        validate_non_empty_field("signed.adapter", &signed.adapter)?;
        validate_non_empty_field("signed.target", &signed.target)?;
        validate_non_empty_field("signed.vpx_commit", &signed.vpx_commit)?;
        validate_non_empty_field("signed.created_at", &signed.created_at)?;
        GlibcVersion::parse(&signed.glibc_floor).map_err(|reason| {
            RuntimeError::ManifestInvalid {
                field: "signed.glibc_floor".to_string(),
                message: format!("`{}` is not `major.minor`: {reason}", signed.glibc_floor),
            }
        })?;

        if signed.files.is_empty() {
            return Err(RuntimeError::ManifestInvalid {
                field: "signed.files".to_string(),
                message: "must contain at least one file".to_string(),
            });
        }

        let mut paths = BTreeSet::new();
        for (index, file) in signed.files.iter().enumerate() {
            validate_relative_manifest_path(&file.path)?;
            if !paths.insert(file.path.as_str()) {
                return Err(RuntimeError::DuplicatePath {
                    path: file.path.clone(),
                });
            }
            decode_lower_hex(&file.sha256, 32).map_err(|reason| RuntimeError::ManifestInvalid {
                field: format!("signed.files[{index}].sha256"),
                message: reason,
            })?;
        }

        if self.signatures.is_empty() {
            return Err(RuntimeError::ManifestInvalid {
                field: "signatures".to_string(),
                message: "must contain at least one signature".to_string(),
            });
        }
        let mut key_ids = BTreeSet::new();
        for (index, signature) in self.signatures.iter().enumerate() {
            if signature.key_id.trim().is_empty() {
                return Err(RuntimeError::ManifestInvalid {
                    field: format!("signatures[{index}].key_id"),
                    message: "must not be empty".to_string(),
                });
            }
            if signature
                .key_id
                .chars()
                .any(|character| character.is_control())
            {
                return Err(RuntimeError::ManifestInvalid {
                    field: format!("signatures[{index}].key_id"),
                    message: "must not contain control characters".to_string(),
                });
            }
            if !key_ids.insert(signature.key_id.as_str()) {
                return Err(RuntimeError::ManifestInvalid {
                    field: format!("signatures[{index}].key_id"),
                    message: format!("duplicate signature key_id `{}`", signature.key_id),
                });
            }
            if signature.algorithm != ED25519_ALGORITHM {
                return Err(RuntimeError::UnsupportedAlgorithm {
                    algorithm: signature.algorithm.clone(),
                });
            }
            decode_lower_hex(&signature.signature, 64).map_err(|reason| {
                RuntimeError::InvalidHex {
                    field: format!("signatures[{index}].signature"),
                    reason,
                }
            })?;
        }

        Ok(())
    }
}

/// Validates the runtime id used as a directory name under the runtime store.
///
/// Charset is `[A-Za-z0-9._-]+`, must start with an ASCII alphanumeric
/// character (so no leading dot), must not contain `..` or path separators,
/// and is limited to 128 bytes.
pub fn validate_runtime_id(runtime_id: &str) -> Result<(), RuntimeError> {
    let reason = if runtime_id.is_empty() {
        Some("must not be empty")
    } else if runtime_id.len() > RUNTIME_ID_MAX_LEN {
        Some("must be at most 128 bytes")
    } else if !runtime_id
        .as_bytes()
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        Some("may contain only ASCII letters, digits, `.`, `_`, and `-`")
    } else if !runtime_id
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        Some("must start with an ASCII letter or digit")
    } else if runtime_id.contains("..") {
        Some("must not contain `..`")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(RuntimeError::ManifestInvalid {
            field: "signed.runtime_id".to_string(),
            message: format!("`{runtime_id}` {reason}"),
        }),
        None => Ok(()),
    }
}

/// Validates a relative manifest payload path.
///
/// Paths must use `/` separators, be relative, contain no empty/`.`/`..`
/// components, and contain no backslashes or control characters.
pub fn validate_relative_manifest_path(path: &str) -> Result<(), RuntimeError> {
    let reason = if path.is_empty() {
        Some("must not be empty")
    } else if path.chars().any(char::is_control) {
        Some("must not contain control characters")
    } else if path.contains('\\') {
        Some("must not contain backslashes")
    } else if path.starts_with('/') {
        Some("must be a relative path")
    } else if path
        .split('/')
        .any(|component| component.is_empty() || component == "." || component == "..")
    {
        Some("must not contain empty, `.`, or `..` path components")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(RuntimeError::InvalidFilePath {
            path: path.to_string(),
            reason: reason.to_string(),
        }),
        None => Ok(()),
    }
}

fn validate_non_empty_field(field: &str, value: &str) -> Result<(), RuntimeError> {
    if value.trim().is_empty() {
        return Err(RuntimeError::ManifestInvalid {
            field: field.to_string(),
            message: "must not be empty".to_string(),
        });
    }
    if value.chars().any(char::is_control) {
        return Err(RuntimeError::ManifestInvalid {
            field: field.to_string(),
            message: "must not contain control characters".to_string(),
        });
    }
    Ok(())
}

/// Decodes strict lowercase hexadecimal of exactly `expected_bytes` bytes.
pub(crate) fn decode_lower_hex(input: &str, expected_bytes: usize) -> Result<Vec<u8>, String> {
    let expected_len = expected_bytes
        .checked_mul(2)
        .ok_or_else(|| "hex length overflow".to_string())?;
    if input.len() != expected_len {
        return Err(format!(
            "expected {expected_len} lowercase hex characters ({} bytes), found {}",
            expected_bytes,
            input.len()
        ));
    }
    if !input
        .bytes()
        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("must be lowercase hexadecimal".to_string());
    }
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(expected_bytes);
    for pair in bytes.as_chunks::<2>().0 {
        output.push((hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]));
    }
    Ok(output)
}

/// Encodes bytes as lowercase hexadecimal.
pub(crate) fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => unreachable!("validated lowercase hexadecimal"),
    }
}
