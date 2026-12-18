use plin_core::DisplayRole;
use thiserror::Error;

use crate::session::SessionKind;

/// Errors produced by display session detection and artifact generation.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DisplayError {
    #[error("resolved profile is missing required `playfield` display role")]
    MissingPlayfield,
    #[error("resolved profile contains duplicate display role `{role}`")]
    DuplicateRole { role: DisplayRole },
    #[error("display role `{role}` requires connector_hint to generate {target}")]
    MissingConnector {
        role: DisplayRole,
        target: &'static str,
    },
    #[error("invalid connector_hint `{value}` for role `{role}`: {reason}")]
    InvalidConnector {
        role: DisplayRole,
        value: String,
        reason: String,
    },
    #[error("invalid display layout value for `{field}`: {reason}")]
    InvalidValue { field: String, reason: String },
    #[error("unsupported display session `{session}`: {hint}")]
    UnsupportedSession {
        session: SessionKind,
        hint: &'static str,
    },
    #[error(
        "gamescope/Gaming Mode supports a single display only; profile has {active_roles} active display roles ({roles}); use Desktop Mode or X11 for multi-display"
    )]
    GamescopeMultiDisplay { active_roles: usize, roles: String },
    #[error("integer overflow while laying out display role `{role}`")]
    GeometryOverflow { role: DisplayRole },
}
