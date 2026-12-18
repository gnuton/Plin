#![forbid(unsafe_code)]
//! Versioned Visual Pinball X adapter contract for Plin.
//!
//! R1 supports only the pinned VPX 10.9 BGFX line via adapter id `vpx109`.
//! The crate converts semantic `plin-config` values into deterministic VPX INI
//! files, sparse per-table delta INIs, launch argv/env, and explicit geometry
//! helpers.
//!
//! # VG-1 verification notice
//!
//! VPX 10.9 is beta and its INI keys, enum indices, display identifiers, and
//! `-Ini`/`-TableIni` behavior can change between builds. The raw mappings in
//! [`keys`] were checked against the pinned upstream 10.9 line, but every
//! generated key contract must still be verified on the pinned Plin runtime
//! build under validation gate VG-1 before release claims. Raw key names and
//! enum mappings are intentionally isolated in the adapter and never leak to
//! user-facing config.
//!
//! # Geometry model
//!
//! Config rectangles are output-local physical pixels. VPX 10.9 window
//! position keys are documented as positions on the selected display, so the
//! INI generator writes output-local values unchanged. [`global_rect`] and
//! [`output_global_rect`] compute global X11 coordinates only when the caller
//! provides explicit [`OutputOrigin`] values; the adapter never guesses a
//! monitor arrangement.
//!
//! # Mapping summary
//!
//! * `fullscreen`: `windowed -> 0`, `borderless -> 1`, `exclusive -> 1`
//!   (BGFX only exposes windowed/borderless; verify fallback in VG-1/VG-2).
//! * `output_mode`: `disabled -> 0`, `floating -> 1`, `embedded -> 2`; an
//!   active role without an explicit mode defaults to floating (`1`).
//! * ancillary `render_rotation`: degrees `0/90/180/270` map to VPX enum
//!   indices `0/1/2/3` in `BackglassRotation`, `ScoreViewRotation`,
//!   `TopperRotation`.
//! * playfield effective `view.render_rotation` (defaults -> profile -> table
//!   override -> launch override) maps to `[TableOverride] ViewCabRotation`
//!   in degrees and selects cabinet view (`BGSet = 1`) when non-zero.
//! * audio: `Sound3D` maps `stereo/rear/surround/6ch/ssf/front_right` to
//!   VPX indices `0/1/2/4/5/6`; `MusicVolume` is the backglass volume,
//!   `SoundVolume` is the playfield volume, `HapticVolume` is haptic volume.
//! * plugins: `[Plugin.<name>] Enable = 0/1` in fixed alphabetical order,
//!   derived from [`VpxCapabilities`], table compatibility flags, and the
//!   DOF opt-in flag.

mod capabilities;
mod error;
mod geometry;
mod ini;
mod keys;
mod launch;

pub use capabilities::{select_adapter, VpxAdapter, VpxCapabilities, SUPPORTED_ADAPTER};
pub use error::VpxError;
pub use geometry::{global_rect, output_global_rect, output_local_rect, OutputOrigin};
pub use launch::{VpxLaunchSpec, VpxSessionKind};
