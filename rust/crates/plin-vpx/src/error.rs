use plin_core::DisplayRole;
use thiserror::Error;

/// Errors produced by the VPX adapter contract.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VpxError {
    #[error(
        "unknown VPX adapter `{adapter}`; supported adapters: {supported} (set runtime.adapter to `{supported}`)"
    )]
    UnknownAdapter {
        adapter: String,
        supported: &'static str,
    },
    #[error("resolved profile is missing required display role `{role}`")]
    MissingRole { role: DisplayRole },
    #[error("resolved profile contains duplicate display role `{role}`")]
    DuplicateRole { role: DisplayRole },
    #[error("invalid INI value for `{field}`: {reason}")]
    InvalidIniValue { field: String, reason: String },
    #[error(
        "geometry overflow adding origin ({origin_x}, {origin_y}) to rect position ({x}, {y})"
    )]
    GeometryOverflow {
        x: i32,
        y: i32,
        origin_x: i32,
        origin_y: i32,
    },
}
