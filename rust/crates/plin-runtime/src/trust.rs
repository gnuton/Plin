//! Trusted Ed25519 public keys indexed by `key_id`.

use std::collections::BTreeMap;

use ed25519_dalek::VerifyingKey;

use crate::error::RuntimeError;
use crate::manifest::decode_lower_hex;

/// Map of trusted `key_id` values to Ed25519 public keys.
///
/// No keys are compiled into the library; production public keys are supplied
/// by the feed/runtime registry configuration and tests generate ephemeral
/// keys in-process. Key rotation works by adding a new `key_id` alongside the
/// old one.
#[derive(Debug, Clone, Default)]
pub struct TrustStore {
    keys: BTreeMap<String, VerifyingKey>,
}

impl TrustStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a key from a 64-character lowercase hexadecimal Ed25519 public key.
    pub fn add_hex(
        &mut self,
        key_id: impl Into<String>,
        public_key_hex: &str,
    ) -> Result<(), RuntimeError> {
        let key_id = key_id.into();
        validate_key_id(&key_id)?;
        let bytes =
            decode_lower_hex(public_key_hex, 32).map_err(|reason| RuntimeError::InvalidHex {
                field: format!("public_key[{key_id}]"),
                reason,
            })?;
        let mut array = [0u8; 32];
        array.copy_from_slice(&bytes);
        self.add_key(key_id, array)
    }

    /// Adds a key from raw 32-byte Ed25519 public key material.
    pub fn add_key(
        &mut self,
        key_id: impl Into<String>,
        public_key: [u8; 32],
    ) -> Result<(), RuntimeError> {
        let key_id = key_id.into();
        validate_key_id(&key_id)?;
        if self.keys.contains_key(&key_id) {
            return Err(RuntimeError::DuplicateKeyId { key_id });
        }
        let verifying_key = VerifyingKey::from_bytes(&public_key).map_err(|error| {
            RuntimeError::InvalidPublicKey {
                key_id: key_id.clone(),
                reason: error.to_string(),
            }
        })?;
        self.keys.insert(key_id, verifying_key);
        Ok(())
    }

    /// Builder-style variant of [`Self::add_hex`].
    pub fn with_hex(
        mut self,
        key_id: impl Into<String>,
        public_key_hex: &str,
    ) -> Result<Self, RuntimeError> {
        self.add_hex(key_id, public_key_hex)?;
        Ok(self)
    }

    pub fn contains_key(&self, key_id: &str) -> bool {
        self.keys.contains_key(key_id)
    }

    pub fn key_ids(&self) -> Vec<&str> {
        self.keys.keys().map(String::as_str).collect()
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub(crate) fn verifying_key(&self, key_id: &str) -> Option<VerifyingKey> {
        self.keys.get(key_id).cloned()
    }
}

fn validate_key_id(key_id: &str) -> Result<(), RuntimeError> {
    if key_id.trim().is_empty() {
        return Err(RuntimeError::ManifestInvalid {
            field: "key_id".to_string(),
            message: "must not be empty".to_string(),
        });
    }
    if key_id.chars().any(char::is_control) {
        return Err(RuntimeError::ManifestInvalid {
            field: "key_id".to_string(),
            message: "must not contain control characters".to_string(),
        });
    }
    Ok(())
}
