//! Raw VPX 10.9 INI key mappings.
//!
//! Everything in this module is intentionally private to the adapter: the
//! rest of Plin works with semantic config types from `plin-config`. Key
//! names and enum indices below were checked against the upstream VPX 10.9
//! source (`Settings_properties.inl` and `audio/AudioPlayer.h` on the pinned
//! line) and still require VG-1 confirmation on the pinned build because 10.9
//! is beta and its key/value semantics can churn.

use plin_config::CompatibilityFlags;

use crate::capabilities::VpxCapabilities;
use crate::error::VpxError;

/// Program name launched by the adapter.
pub const PROGRAM: &str = "VPinballX_BGFX";

/// Converts the semantic fullscreen mode to the VPX 10.9 enum value.
///
/// VPX 10.9 BGFX exposes only two persisted display modes: `0 = Windowed`,
/// `1 = Borderless Fullscreen`. The non-BGFX enum adds `2 = Exclusive`, which
/// our BGFX-only runtime does not expose, so the semantic `exclusive` mode is
/// deliberately emitted as borderless fullscreen (`1`). VG-1/VG-2 must verify
/// this fallback on the pinned build.
pub(crate) fn fullscreen_mode(mode: &str) -> Result<u8, VpxError> {
    match mode {
        "windowed" => Ok(0),
        "borderless" => Ok(1),
        "exclusive" => Ok(1),
        other => Err(VpxError::InvalidIniValue {
            field: "fullscreen".to_string(),
            reason: format!("unsupported fullscreen mode `{other}`"),
        }),
    }
}

/// Output mode mapping used by `BackglassOutput`, `ScoreViewOutput`, and
/// `TopperOutput`.
///
/// Mapping table (VPX 10.9 `RenderOutput::OutputMode`):
/// 0 = disabled, 1 = floating window, 2 = embedded in playfield.
/// An active role without an explicit `output_mode` defaults to floating (1)
/// so assigning a display in Plin actually shows the output.
pub(crate) fn output_mode(role: &str, mode: Option<&str>) -> Result<u8, VpxError> {
    match mode {
        None => Ok(1),
        Some("disabled") => Ok(0),
        Some("floating") => Ok(1),
        Some("embedded") => Ok(2),
        Some(other) => Err(VpxError::InvalidIniValue {
            field: format!("{role}.output_mode"),
            reason: format!("unsupported output mode `{other}`"),
        }),
    }
}

/// Rotation mapping for `BackglassRotation`, `ScoreViewRotation`, and
/// `TopperRotation`.
///
/// VPX persists these as enum indices in `0/90/180/270` degree order, not as
/// raw degrees: 0 -> 0 degrees, 1 -> 90, 2 -> 180, 3 -> 270.
pub(crate) fn rotation_index(degrees: u16) -> Result<u8, VpxError> {
    match degrees {
        0 => Ok(0),
        90 => Ok(1),
        180 => Ok(2),
        270 => Ok(3),
        other => Err(VpxError::InvalidIniValue {
            field: "rotation".to_string(),
            reason: format!("unsupported rotation {other}; expected 0, 90, 180, or 270"),
        }),
    }
}

/// Maps the semantic playfield audio mode to `Sound3D`.
///
/// VPX 10.9 `SoundConfigTypes` indices:
/// 0 = 2CH (stereo), 1 = ALLREAR, 2 = FRONTISREAR (surround),
/// 3 = FRONTISFRONT, 4 = 6CH legacy, 5 = SSF, 6 = FRONTRIGHT.
/// Plin's `surround` maps to FRONTISREAR (2) and `6ch` to the legacy 6CH
/// mixing mode (4).
pub(crate) fn playfield_sound_mode(mode: &str) -> Result<u8, VpxError> {
    match mode {
        "stereo" => Ok(0),
        "rear" => Ok(1),
        "surround" => Ok(2),
        "6ch" => Ok(4),
        "ssf" => Ok(5),
        "front_right" => Ok(6),
        other => Err(VpxError::InvalidIniValue {
            field: "audio.playfield_mode".to_string(),
            reason: format!("unsupported playfield audio mode `{other}`"),
        }),
    }
}

/// VPX 10.9 `Sound3DBackglass`: 0 = 2 front channels, 1 = front left only.
/// `plin-config` does not yet expose a separate backglass mode field, so the
/// default 2-channel mode is emitted.
pub(crate) fn backglass_sound_mode() -> u8 {
    0
}

/// VPX 10.9 `Sound3DHaptic`: same enum as `Sound3D`; Plin has no separate
/// haptic mode field yet, so stereo (0) is emitted.
pub(crate) fn haptic_sound_mode() -> u8 {
    0
}

/// Plugin sections and their mapping from capabilities + compatibility flags.
pub(crate) struct PluginSpec {
    pub section: &'static str,
    capability: fn(VpxCapabilities) -> bool,
    disable: fn(&CompatibilityFlags) -> Option<bool>,
    requires_dof_enabled: bool,
}

impl PluginSpec {
    pub(crate) fn enabled(
        &self,
        capabilities: VpxCapabilities,
        flags: &CompatibilityFlags,
        dof_enabled: bool,
    ) -> bool {
        if !(self.capability)(capabilities) {
            return false;
        }
        if self.requires_dof_enabled && !dof_enabled {
            return false;
        }
        !(self.disable)(flags).unwrap_or(false)
    }

    pub(crate) fn disable_flag(&self, flags: &CompatibilityFlags) -> Option<bool> {
        (self.disable)(flags)
    }
}

fn cap_b2s(caps: VpxCapabilities) -> bool {
    caps.b2s
}

fn cap_pup(caps: VpxCapabilities) -> bool {
    caps.pup
}

fn cap_dof(caps: VpxCapabilities) -> bool {
    caps.dof
}

fn cap_dmdutil(caps: VpxCapabilities) -> bool {
    caps.dmdutil
}

fn cap_altsound(caps: VpxCapabilities) -> bool {
    caps.altsound
}

fn cap_implied(caps: VpxCapabilities) -> bool {
    // FlexDMD, Serum, and VNI ship with the VPX 10.9 bundle; Plin's capability
    // manifest keeps its schema focused on the seven named capability fields,
    // so these plugins are gated by compatibility flags only.
    let _ = caps;
    true
}

fn disable_b2s(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_b2s
}

fn disable_pup(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_pup
}

fn disable_dof(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_dof
}

fn disable_dmdutil(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_dmdutil
}

fn disable_altsound(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_altsound
}

fn disable_flexdmd(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_flexdmd
}

fn disable_serum(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_serum
}

fn disable_vni(flags: &CompatibilityFlags) -> Option<bool> {
    flags.disable_vni
}

/// Fixed plugin order (alphabetical section name) for deterministic INI output.
/// Section names match VPX's `Plugin.<name>` backward-compatible sections.
pub(crate) const PLUGIN_SPECS: [PluginSpec; 8] = [
    PluginSpec {
        section: "Plugin.AltSound",
        capability: cap_altsound,
        disable: disable_altsound,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.B2S",
        capability: cap_b2s,
        disable: disable_b2s,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.DMDUtil",
        capability: cap_dmdutil,
        disable: disable_dmdutil,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.DOF",
        capability: cap_dof,
        disable: disable_dof,
        requires_dof_enabled: true,
    },
    PluginSpec {
        section: "Plugin.FlexDMD",
        capability: cap_implied,
        disable: disable_flexdmd,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.PUP",
        capability: cap_pup,
        disable: disable_pup,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.Serum",
        capability: cap_implied,
        disable: disable_serum,
        requires_dof_enabled: false,
    },
    PluginSpec {
        section: "Plugin.VNI",
        capability: cap_implied,
        disable: disable_vni,
        requires_dof_enabled: false,
    },
];
