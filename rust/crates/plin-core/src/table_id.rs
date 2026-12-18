use std::borrow::Borrow;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::{PlinError, Result};

/// Stable table identifier assigned by the library manager.
///
/// The identifier is opaque but must be safe to use as a TOML key and in
/// diagnostics: 1 to 128 ASCII characters, starting and ending with an ASCII
/// letter or digit, containing only letters, digits, `-`, `_`, `.`, and `:`,
/// and never containing `..`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TableId(String);

impl TableId {
    pub const MAX_LEN: usize = 128;

    pub fn parse(value: &str) -> Result<Self> {
        let reason =
            if value.is_empty() {
                Some("must not be empty")
            } else if value.len() > Self::MAX_LEN {
                Some("must be at most 128 bytes")
            } else if !value
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                || !value
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
            {
                Some("must start and end with an ASCII letter or digit")
            } else if value.contains("..") {
                Some("must not contain `..`")
            } else if !value.as_bytes().iter().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            }) {
                Some("may contain only ASCII letters, digits, `-`, `_`, `.`, and `:`")
            } else {
                None
            };

        match reason {
            Some(reason) => Err(PlinError::InvalidTableId(format!("`{value}` {reason}"))),
            None => Ok(Self(value.to_string())),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for TableId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for TableId {
    type Err = PlinError;

    fn from_str(value: &str) -> Result<Self> {
        Self::parse(value)
    }
}

impl TryFrom<&str> for TableId {
    type Error = PlinError;

    fn try_from(value: &str) -> Result<Self> {
        Self::parse(value)
    }
}

impl TryFrom<String> for TableId {
    type Error = PlinError;

    fn try_from(value: String) -> Result<Self> {
        Self::parse(&value)
    }
}

impl AsRef<str> for TableId {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for TableId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl Serialize for TableId {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for TableId {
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

    #[test]
    fn accepts_examples_and_safe_hash_ids() {
        for value in [
            "vps:1234",
            "org.plin.demo-table",
            "table_01",
            "A",
            "0123456789abcdef0123456789abcdef",
        ] {
            let id = TableId::parse(value).unwrap();
            assert_eq!(id.as_str(), value);
            assert_eq!(id.to_string(), value);
        }
    }

    #[test]
    fn rejects_empty_unsafe_or_overlong_ids() {
        let long = "a".repeat(TableId::MAX_LEN + 1);
        for value in [
            "",
            " table",
            "table ",
            "-table",
            "table/one",
            "../table",
            "a..b",
            "table id",
            "table\n",
            &long,
        ] {
            assert!(TableId::parse(value).is_err(), "{value:?} should fail");
        }
        assert!(TableId::parse(&"a".repeat(TableId::MAX_LEN)).is_ok());
    }
}
