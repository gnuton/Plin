//! Trusted Ed25519 public keys, key files, and offline signing keys.
//!
//! Production public keys are embedded from `feed/keys/`. Test keypairs live
//! under `feed/fixtures/keys/` and must be marked `"test_only": true`; private
//! key material is rejected outside those fixture paths when loading a trust
//! store. Private key material is never logged or included in errors.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use crate::encoding::{decode_base64_standard, encode_base64_standard};
use crate::error::FeedError;

pub const ED25519_ALGORITHM: &str = "ed25519";
pub const KEY_ID_MAX_LEN: usize = 128;

/// Production public keys shipped with the CLI. Only public key files from
/// `feed/keys/` are embedded; adding a rotation key means adding its public
/// JSON file here and to `feed/keys/`.
pub const EMBEDDED_PRODUCTION_KEY_FILES: &[(&str, &str)] = &[(
    "feed/keys/plin-feed-2026-01.json",
    include_str!("../../../../feed/keys/plin-feed-2026-01.json"),
)];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KeyInfo {
    pub key_id: String,
    pub test_only: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFileJson {
    key_id: String,
    algorithm: String,
    public_key: String,
    test_only: bool,
    #[serde(default)]
    private_key: Option<String>,
    #[serde(default)]
    seed: Option<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct TrustedKey {
    pub(crate) verifying_key: VerifyingKey,
    pub(crate) test_only: bool,
}

/// A map of trusted `key_id` values to Ed25519 public keys and their
/// production/test classification.
#[derive(Debug, Clone, Default)]
pub struct TrustStore {
    keys: BTreeMap<String, TrustedKey>,
}

impl TrustStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Loads the embedded production public key ring.
    pub fn from_embedded_production() -> Result<Self, FeedError> {
        let mut store = Self::new();
        for (source, content) in EMBEDDED_PRODUCTION_KEY_FILES {
            store.load_key_json(content, Some(Path::new(source)), true)?;
        }
        Ok(store)
    }

    /// Loads all `*.json` public key files from `dir` in deterministic order.
    pub fn from_dir(dir: &Path) -> Result<Self, FeedError> {
        ensure_not_symlink_dir(dir)?;
        let mut paths: Vec<PathBuf> = Vec::new();
        let entries = fs::read_dir(dir).map_err(|source| FeedError::io(dir, source))?;
        for entry in entries {
            let entry = entry.map_err(|source| FeedError::io(dir, source))?;
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            paths.push(path);
        }
        paths.sort();
        let mut store = Self::new();
        for path in paths {
            store.load_key_file(&path)?;
        }
        Ok(store)
    }

    /// Loads a single public key file. Private key material is only accepted
    /// in test fixtures under `feed/fixtures/keys/` marked `test_only: true`.
    pub fn load_key_file(&mut self, path: &Path) -> Result<(), FeedError> {
        let metadata = fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
        if metadata.file_type().is_symlink() {
            return Err(FeedError::SymlinkRejected {
                path: path.to_path_buf(),
            });
        }
        if !metadata.file_type().is_file() {
            return Err(FeedError::UnsafePath {
                path: path.to_path_buf(),
                reason: "key file is not a regular file".to_string(),
            });
        }
        let bytes = plin_core::read_file_no_symlink(path)?;
        let text = std::str::from_utf8(&bytes).map_err(|error| FeedError::InvalidKey {
            key_id: "<unknown>".to_string(),
            reason: format!("key file {} is not UTF-8: {error}", path.display()),
        })?;
        self.load_key_json(text, Some(path), false)
    }

    fn load_key_json(
        &mut self,
        text: &str,
        source_path: Option<&Path>,
        production_embed: bool,
    ) -> Result<(), FeedError> {
        let parsed: KeyFileJson =
            serde_json::from_str(text).map_err(|error| FeedError::InvalidKey {
                key_id: "<unknown>".to_string(),
                reason: format!("malformed key JSON: {error}"),
            })?;
        let has_private = parsed.private_key.is_some() || parsed.seed.is_some();
        let path_for_error = source_path
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("<embedded>"));
        if has_private {
            let fixture_path = source_path.is_some_and(is_under_test_fixture_keys);
            if !fixture_path || !parsed.test_only {
                return Err(FeedError::PrivateKeyMaterialRejected {
                    path: path_for_error,
                });
            }
        }
        if production_embed && parsed.test_only {
            return Err(FeedError::InvalidKey {
                key_id: parsed.key_id,
                reason: "embedded production key must not be marked test_only".to_string(),
            });
        }
        if parsed.algorithm != ED25519_ALGORITHM {
            return Err(FeedError::UnsupportedAlgorithm {
                algorithm: parsed.algorithm,
            });
        }
        validate_key_id(&parsed.key_id)?;
        let public_bytes = decode_base64_standard(&parsed.public_key, "public_key")?;
        if public_bytes.len() != 32 {
            return Err(FeedError::InvalidKey {
                key_id: parsed.key_id,
                reason: format!(
                    "public_key must decode to 32 bytes, found {}",
                    public_bytes.len()
                ),
            });
        }
        let mut array = [0u8; 32];
        array.copy_from_slice(&public_bytes);
        self.add_key(parsed.key_id, array, parsed.test_only)
    }

    /// Adds a trusted 32-byte Ed25519 public key.
    pub fn add_key(
        &mut self,
        key_id: impl Into<String>,
        public_key: [u8; 32],
        test_only: bool,
    ) -> Result<(), FeedError> {
        let key_id = key_id.into();
        validate_key_id(&key_id)?;
        if self.keys.contains_key(&key_id) {
            return Err(FeedError::DuplicateKeyId { key_id });
        }
        let verifying_key =
            VerifyingKey::from_bytes(&public_key).map_err(|error| FeedError::InvalidKey {
                key_id: key_id.clone(),
                reason: error.to_string(),
            })?;
        self.keys.insert(
            key_id,
            TrustedKey {
                verifying_key,
                test_only,
            },
        );
        Ok(())
    }

    /// Adds a key from a standard padded base64 public key.
    pub fn add_base64(
        &mut self,
        key_id: impl Into<String>,
        public_key_base64: &str,
        test_only: bool,
    ) -> Result<(), FeedError> {
        let key_id = key_id.into();
        let bytes = decode_base64_standard(public_key_base64, "public_key")?;
        if bytes.len() != 32 {
            return Err(FeedError::InvalidKey {
                key_id,
                reason: format!("public_key must decode to 32 bytes, found {}", bytes.len()),
            });
        }
        let mut array = [0u8; 32];
        array.copy_from_slice(&bytes);
        self.add_key(key_id, array, test_only)
    }

    pub fn contains_key(&self, key_id: &str) -> bool {
        self.keys.contains_key(key_id)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn key_ids(&self) -> Vec<String> {
        self.keys.keys().cloned().collect()
    }

    pub fn keys_info(&self) -> Vec<KeyInfo> {
        self.keys
            .iter()
            .map(|(key_id, key)| KeyInfo {
                key_id: key_id.clone(),
                test_only: key.test_only,
            })
            .collect()
    }

    pub(crate) fn get(&self, key_id: &str) -> Option<&TrustedKey> {
        self.keys.get(key_id)
    }
}

/// A private Ed25519 key loaded for offline feed signing.
///
/// `Debug` deliberately prints no key material.
pub struct SignerKey {
    key_id: String,
    test_only: bool,
    signing_key: SigningKey,
}

impl fmt::Debug for SignerKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SignerKey")
            .field("key_id", &self.key_id)
            .field("test_only", &self.test_only)
            .finish_non_exhaustive()
    }
}

impl SignerKey {
    /// Loads a key file JSON containing `private_key` or `seed` (base64
    /// 32-byte Ed25519 seed). Never logs or returns key material in errors.
    pub fn from_file(path: &Path) -> Result<Self, FeedError> {
        let metadata = fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
        if metadata.file_type().is_symlink() {
            return Err(FeedError::SymlinkRejected {
                path: path.to_path_buf(),
            });
        }
        let bytes = plin_core::read_file_no_symlink(path)?;
        let text = std::str::from_utf8(&bytes).map_err(|error| FeedError::InvalidKey {
            key_id: "<unknown>".to_string(),
            reason: format!("key file {} is not UTF-8: {error}", path.display()),
        })?;
        let key = Self::from_json_str(text)?;
        // Safety: test-only private keys stay in fixture paths; production
        // private keys must live outside the repository.
        if key.test_only && !is_under_test_fixture_keys(path) {
            return Err(FeedError::PrivateKeyMaterialRejected {
                path: path.to_path_buf(),
            });
        }
        if !key.test_only && is_under_feed_keys(path) {
            return Err(FeedError::PrivateKeyMaterialRejected {
                path: path.to_path_buf(),
            });
        }
        Ok(key)
    }

    /// Parses a key file JSON string without path checks (used for fixtures).
    pub fn from_json_str(text: &str) -> Result<Self, FeedError> {
        let parsed: KeyFileJson =
            serde_json::from_str(text).map_err(|error| FeedError::InvalidKey {
                key_id: "<unknown>".to_string(),
                reason: format!("malformed signing key JSON: {error}"),
            })?;
        if parsed.algorithm != ED25519_ALGORITHM {
            return Err(FeedError::UnsupportedAlgorithm {
                algorithm: parsed.algorithm,
            });
        }
        validate_key_id(&parsed.key_id)?;
        let seed_text = match (parsed.private_key.as_deref(), parsed.seed.as_deref()) {
            (Some(private_key), None) => private_key,
            (None, Some(seed)) => seed,
            (Some(_), Some(_)) => {
                return Err(FeedError::InvalidKey {
                    key_id: parsed.key_id,
                    reason: "specify only one of `private_key` or `seed`".to_string(),
                })
            }
            (None, None) => {
                return Err(FeedError::InvalidKey {
                    key_id: parsed.key_id,
                    reason: "missing `private_key` or `seed`".to_string(),
                })
            }
        };
        let seed_bytes = decode_base64_standard(seed_text, "private_key")?;
        if seed_bytes.len() != 32 {
            return Err(FeedError::InvalidKey {
                key_id: parsed.key_id,
                reason: format!(
                    "private key seed must decode to 32 bytes, found {}",
                    seed_bytes.len()
                ),
            });
        }
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&seed_bytes);
        let signing_key = SigningKey::from_bytes(&seed);
        let derived_public = signing_key.verifying_key().to_bytes();
        let public_bytes = decode_base64_standard(&parsed.public_key, "public_key")?;
        if public_bytes.len() != 32 || public_bytes != derived_public {
            return Err(FeedError::InvalidKey {
                key_id: parsed.key_id,
                reason: "public_key does not match private key".to_string(),
            });
        }
        Ok(Self {
            key_id: parsed.key_id,
            test_only: parsed.test_only,
            signing_key,
        })
    }

    pub fn key_id(&self) -> &str {
        &self.key_id
    }

    pub fn test_only(&self) -> bool {
        self.test_only
    }

    pub fn signing_key(&self) -> &SigningKey {
        &self.signing_key
    }

    pub fn public_key_base64(&self) -> String {
        encode_base64_standard(&self.signing_key.verifying_key().to_bytes())
    }
}

/// Validates a `key_id` as a safe identifier.
pub fn validate_key_id(key_id: &str) -> Result<(), FeedError> {
    let reason = if key_id.is_empty() {
        Some("must not be empty")
    } else if key_id.len() > KEY_ID_MAX_LEN {
        Some("must be at most 128 bytes")
    } else if !key_id
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
    {
        Some("must start with an ASCII letter or digit")
    } else if !key_id
        .as_bytes()
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-'))
    {
        Some("may contain only ASCII letters, digits, `.`, `_`, and `-`")
    } else if key_id.contains("..") {
        Some("must not contain `..`")
    } else {
        None
    };
    match reason {
        Some(reason) => Err(FeedError::ManifestInvalid {
            field: "key_id".to_string(),
            message: format!("`{key_id}` {reason}"),
        }),
        None => Ok(()),
    }
}

fn path_components(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|component| component.as_os_str().to_str())
        .map(ToString::to_string)
        .collect()
}

fn contains_component_sequence(path: &Path, sequence: &[&str]) -> bool {
    let components = path_components(path);
    if sequence.is_empty() || components.len() < sequence.len() {
        return false;
    }
    components
        .windows(sequence.len())
        .any(|window| window.iter().zip(sequence).all(|(a, b)| a == b))
}

pub(crate) fn is_under_test_fixture_keys(path: &Path) -> bool {
    // Require the exact `feed/fixtures/keys/` sequence and a file below it.
    contains_component_sequence(path, &["feed", "fixtures", "keys"])
        && path.file_name().is_some_and(|name| name != "keys")
}

fn is_under_feed_keys(path: &Path) -> bool {
    contains_component_sequence(path, &["feed", "keys"])
}

fn ensure_not_symlink_dir(path: &Path) -> Result<(), FeedError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(FeedError::SymlinkRejected {
            path: path.to_path_buf(),
        });
    }
    if !metadata.file_type().is_dir() {
        return Err(FeedError::UnsafePath {
            path: path.to_path_buf(),
            reason: "keys directory is not a directory".to_string(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn fixture_keys_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../feed/fixtures/keys")
    }

    #[test]
    fn embedded_production_key_loads_as_production_only() {
        let trust = TrustStore::from_embedded_production().unwrap();
        assert_eq!(trust.len(), 1);
        let info = trust.keys_info();
        assert_eq!(info[0].key_id, "plin-feed-2026-01");
        assert!(!info[0].test_only);
        assert!(trust.contains_key("plin-feed-2026-01"));
    }

    #[test]
    fn fixture_keys_load_and_ignore_private_material_after_validation() {
        let trust = TrustStore::from_dir(&fixture_keys_dir()).unwrap();
        assert_eq!(trust.len(), 2);
        let info = trust.keys_info();
        assert_eq!(info[0].key_id, "test-feed-key-2026-01");
        assert_eq!(info[1].key_id, "test-feed-key-2026-02");
        assert!(info.iter().all(|key| key.test_only));
    }

    #[test]
    fn private_key_outside_fixture_keys_is_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test-key.json");
        let fixture = fixture_keys_dir().join("test-key-2026-01.json");
        fs::copy(fixture, &path).unwrap();
        let error = TrustStore::new().load_key_file(&path).unwrap_err();
        assert!(matches!(
            error,
            FeedError::PrivateKeyMaterialRejected { .. }
        ));
        assert!(!error.to_string().contains("private_key"));
        // Signer also refuses test-only private material outside fixtures.
        assert!(SignerKey::from_file(&path).is_err());
    }

    #[test]
    fn fixture_private_keys_allow_one_of_private_key_or_seed() {
        let path = fixture_keys_dir().join("test-key-2026-01.json");
        let key = SignerKey::from_file(&path).unwrap();
        assert_eq!(key.key_id(), "test-feed-key-2026-01");
        assert!(key.test_only());
        assert_eq!(key.public_key_base64().len(), 44);

        let text = fs::read_to_string(&path).unwrap();
        let replaced = text.replace("\"private_key\"", "\"seed\"");
        let key2 = SignerKey::from_json_str(&replaced).unwrap();
        assert_eq!(key2.key_id(), key.key_id());
        let mut both: serde_json::Value = serde_json::from_str(&text).unwrap();
        both["seed"] = both["private_key"].clone();
        assert!(SignerKey::from_json_str(&both.to_string()).is_err());
    }

    #[test]
    fn rejects_bad_key_id_algorithm_and_base64() {
        let signing = SigningKey::from_bytes(&[7u8; 32]);
        let pub_b64 = encode_base64_standard(&signing.verifying_key().to_bytes());
        let mut store = TrustStore::new();
        assert!(matches!(
            store.add_base64("../bad", &pub_b64, false),
            Err(FeedError::ManifestInvalid { .. })
        ));
        store.add_base64("ok-key", &pub_b64, false).unwrap();
        assert!(matches!(
            store.add_base64("ok-key", &pub_b64, false),
            Err(FeedError::DuplicateKeyId { .. })
        ));
        assert!(store.add_base64("bad-b64", "not-base64!!", false).is_err());
        assert!(store.add_base64("short", "AAAA", false).is_err());
        let bad_alg = format!(
            "{{\"key_id\":\"k\",\"algorithm\":\"rsa\",\"public_key\":\"{pub_b64}\",\"test_only\":false}}"
        );
        let mut other = TrustStore::new();
        assert!(matches!(
            other.load_key_json(&bad_alg, None, false),
            Err(FeedError::UnsupportedAlgorithm { .. })
        ));
    }

    #[test]
    fn production_embed_rejects_test_only_key() {
        let signing = SigningKey::from_bytes(&[9u8; 32]);
        let text = format!(
            "{{\"key_id\":\"prod\",\"algorithm\":\"ed25519\",\"public_key\":\"{}\",\"test_only\":true}}",
            encode_base64_standard(&signing.verifying_key().to_bytes())
        );
        let mut store = TrustStore::new();
        let error = store
            .load_key_json(&text, Some(Path::new("feed/keys/test.json")), true)
            .unwrap_err();
        assert!(matches!(error, FeedError::InvalidKey { .. }));
    }

    #[test]
    fn signer_key_rejects_mismatched_public_key() {
        let path = fixture_keys_dir().join("test-key-2026-01.json");
        let text = fs::read_to_string(&path).unwrap();
        let other_path = fixture_keys_dir().join("test-key-2026-02.json");
        let other: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&other_path).unwrap()).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&text).unwrap();
        value["public_key"] = other["public_key"].clone();
        let error = SignerKey::from_json_str(&value.to_string()).unwrap_err();
        assert!(matches!(error, FeedError::InvalidKey { .. }));
    }
}
