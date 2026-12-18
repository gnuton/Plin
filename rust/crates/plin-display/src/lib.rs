#![forbid(unsafe_code)]
//! Deterministic session detection and display/compositor artifact generation.
//!
//! Plin owns machine display placement artifacts:
//!
//! * [`detect_session`] classifies X11, KWin Wayland, Hyprland, Sway, or
//!   Gamescope/Gaming Mode from an injected environment lookup without
//!   shelling out or mutating process environment.
//! * [`generate_x11_layout_script`] emits a `/bin/sh` single-screen RandR
//!   layout script (playfield primary, deterministic left-to-right placement,
//!   OS rotation) plus EWMH placement notes for windowed overlays.
//! * [`generate_kwin_rules`] emits an experimental KWin `kwinrulesrc` fragment
//!   that requires VG-2 hardware validation before claiming Wayland
//!   multi-display support.
//! * [`generate_hyprland_rules`] and [`generate_sway_rules`] emit Tier 2
//!   best-effort compositor rules.
//! * [`generate_display_artifacts`] selects the artifact for a detected
//!   session and returns actionable errors for unsupported sessions or
//!   multi-display Gamescope.
//!
//! Connector identifiers are validated before interpolation and shell-quoted
//! where needed; window titles are fixed engine constants from [`titles`],
//! never raw config strings. KWin rule key values and compositor syntax must
//! be validated on the reference sessions under VG-2.

pub mod artifacts;
pub mod error;
pub mod hyprland;
pub mod kwin;
mod layout;
pub mod session;
pub mod sway;
pub mod titles;
mod validate;
pub mod x11;

pub use artifacts::{generate_display_artifacts, DisplayArtifacts};
pub use error::DisplayError;
pub use hyprland::generate_hyprland_rules;
pub use kwin::generate_kwin_rules;
pub use session::{detect_session, detect_session_from_env, SessionKind};
pub use sway::generate_sway_rules;
pub use titles::{
    window_title, WINDOW_TITLE_BACKGLASS, WINDOW_TITLE_PLAYFIELD, WINDOW_TITLE_SCOREVIEW,
    WINDOW_TITLE_TOPPER,
};
pub use x11::{generate_x11_layout_script, generate_x11_placement_notes};
