use std::borrow::Borrow;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};

use crate::error::{PlinError, Result};

pub const EDID_FINGERPRINT_PREFIX: &str = "edid:sha256:";
pub const EDID_SHA256_HEX_LEN: usize = 64;

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

/// Computes the canonical fingerprint for raw EDID bytes (base block or
/// fallback blob): `edid:sha256:<64 lowercase hex>`.
pub fn edid_fingerprint(edid_bytes: &[u8]) -> String {
    let digest = Sha256::digest(edid_bytes);
    format!("{EDID_FINGERPRINT_PREFIX}{}", hex_lower(&digest))
}

/// Returns true when `value` is exactly `edid:sha256:` followed by 64
/// lowercase hexadecimal digits.
pub fn is_valid_edid_fingerprint(value: &str) -> bool {
    validate_edid_fingerprint(value).is_ok()
}

/// Validates the canonical EDID fingerprint format.
pub fn validate_edid_fingerprint(value: &str) -> Result<()> {
    let Some(hash) = value.strip_prefix(EDID_FINGERPRINT_PREFIX) else {
        return Err(PlinError::InvalidEdid(value.to_string()));
    };
    if hash.len() != EDID_SHA256_HEX_LEN
        || !hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(PlinError::InvalidEdid(value.to_string()));
    }
    Ok(())
}

/// Validated EDID fingerprint in canonical `edid:sha256:<hex>` form.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EdidFingerprint(String);

impl EdidFingerprint {
    pub fn from_edid_bytes(edid_bytes: &[u8]) -> Self {
        Self(edid_fingerprint(edid_bytes))
    }

    pub fn parse(value: &str) -> Result<Self> {
        validate_edid_fingerprint(value)?;
        Ok(Self(value.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the 64 lowercase hexadecimal digest without the prefix.
    pub fn digest_hex(&self) -> &str {
        &self.0[EDID_FINGERPRINT_PREFIX.len()..]
    }
}

impl fmt::Display for EdidFingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for EdidFingerprint {
    type Err = PlinError;

    fn from_str(value: &str) -> Result<Self> {
        Self::parse(value)
    }
}

impl TryFrom<&str> for EdidFingerprint {
    type Error = PlinError;

    fn try_from(value: &str) -> Result<Self> {
        Self::parse(value)
    }
}

impl TryFrom<String> for EdidFingerprint {
    type Error = PlinError;

    fn try_from(value: String) -> Result<Self> {
        Self::parse(&value)
    }
}

impl AsRef<str> for EdidFingerprint {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for EdidFingerprint {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl Serialize for EdidFingerprint {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for EdidFingerprint {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC_SHA256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn hashes_bytes_with_canonical_prefix_and_lowercase_hex() {
        let fingerprint = edid_fingerprint(b"abc");
        assert_eq!(fingerprint, format!("edid:sha256:{ABC_SHA256}"));
        assert!(is_valid_edid_fingerprint(&fingerprint));

        let typed = EdidFingerprint::from_edid_bytes(b"abc");
        assert_eq!(typed.as_str(), fingerprint);
        assert_eq!(typed.digest_hex(), ABC_SHA256);
        assert_eq!(typed.to_string(), fingerprint);
    }

    #[test]
    fn rejects_wrong_prefix_length_and_uppercase() {
        let valid = format!("edid:sha256:{ABC_SHA256}");
        assert!(EdidFingerprint::parse(&valid).is_ok());

        let uppercase = format!("edid:sha256:{}", ABC_SHA256.to_uppercase());
        let short = format!("edid:sha256:{}", &ABC_SHA256[..63]);
        let long = format!("edid:sha256:{ABC_SHA256}0");
        for value in [
            uppercase.as_str(),
            short.as_str(),
            long.as_str(),
            "sha256:abc",
            "edid:sha256:",
            "edid:sha256:gggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggggg",
        ] {
            assert!(!is_valid_edid_fingerprint(value), "{value:?} should fail");
            assert!(validate_edid_fingerprint(value).is_err());
        }
    }
}
