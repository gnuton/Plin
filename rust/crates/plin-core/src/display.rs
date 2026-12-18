use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::{PlinError, Result};

/// Display roles modeled by Plin's machine configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayRole {
    Playfield,
    Backglass,
    Dmd,
    Topper,
    Unused,
}

impl DisplayRole {
    pub const ALL: [DisplayRole; 5] = [
        DisplayRole::Playfield,
        DisplayRole::Backglass,
        DisplayRole::Dmd,
        DisplayRole::Topper,
        DisplayRole::Unused,
    ];

    pub const ACTIVE: [DisplayRole; 4] = [
        DisplayRole::Playfield,
        DisplayRole::Backglass,
        DisplayRole::Dmd,
        DisplayRole::Topper,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Playfield => "playfield",
            Self::Backglass => "backglass",
            Self::Dmd => "dmd",
            Self::Topper => "topper",
            Self::Unused => "unused",
        }
    }

    /// Returns true for roles that are assigned to an active rendering role.
    /// Multiple displays may carry the `unused` role.
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::Unused)
    }

    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "playfield" => Ok(Self::Playfield),
            "backglass" => Ok(Self::Backglass),
            "dmd" => Ok(Self::Dmd),
            "topper" => Ok(Self::Topper),
            "unused" => Ok(Self::Unused),
            other => Err(PlinError::InvalidDisplayRole(other.to_string())),
        }
    }
}

impl fmt::Display for DisplayRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DisplayRole {
    type Err = PlinError;

    fn from_str(value: &str) -> Result<Self> {
        Self::parse(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_canonical_names() {
        for role in DisplayRole::ALL {
            assert_eq!(DisplayRole::parse(role.as_str()).unwrap(), role);
            assert_eq!(role.to_string(), role.as_str());
        }
    }

    #[test]
    fn rejects_unknown_or_noncanonical_values() {
        for value in ["", "Playfield", "scoreview", "topper ", "dmd\n"] {
            assert!(DisplayRole::parse(value).is_err(), "{value:?} should fail");
        }
    }

    #[test]
    fn active_roles_exclude_unused() {
        assert!(DisplayRole::Playfield.is_active());
        assert!(DisplayRole::Backglass.is_active());
        assert!(DisplayRole::Dmd.is_active());
        assert!(DisplayRole::Topper.is_active());
        assert!(!DisplayRole::Unused.is_active());
        assert_eq!(DisplayRole::ALL.len(), 5);
        assert_eq!(DisplayRole::ACTIVE.len(), 4);
    }
}
