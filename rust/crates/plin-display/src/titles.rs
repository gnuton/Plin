//! VPX window titles that compositor rules target.
//!
//! These titles are fixed by the engine and are never built from config
//! strings, which prevents rule injection through profile data.

use plin_core::DisplayRole;

pub const WINDOW_TITLE_PLAYFIELD: &str = "Visual Pinball Player";
pub const WINDOW_TITLE_BACKGLASS: &str = "Visual Pinball Backglass";
pub const WINDOW_TITLE_SCOREVIEW: &str = "Visual Pinball Score View";
pub const WINDOW_TITLE_TOPPER: &str = "Visual Pinball Topper";

/// Returns the fixed VPX window title for an active display role.
pub const fn window_title(role: DisplayRole) -> Option<&'static str> {
    match role {
        DisplayRole::Playfield => Some(WINDOW_TITLE_PLAYFIELD),
        DisplayRole::Backglass => Some(WINDOW_TITLE_BACKGLASS),
        DisplayRole::Dmd => Some(WINDOW_TITLE_SCOREVIEW),
        DisplayRole::Topper => Some(WINDOW_TITLE_TOPPER),
        DisplayRole::Unused => None,
    }
}
