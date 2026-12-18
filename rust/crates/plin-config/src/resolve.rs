use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use plin_core::{is_valid_edid_fingerprint, DisplayRole, TableId};

use crate::config::{
    AudioConfig, CompatibilityFlags, Config, DisplayConfig, DisplayMode, DofConfig, InputConfig,
    PreferencesConfig, Rect, RuntimeConfig, FULLSCREEN_MODES, OS_ROTATIONS, OUTPUT_MODES,
    RENDER_ROTATIONS,
};
use crate::error::ResolveError;

/// Result of matching connected display fingerprints to a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileMatch {
    pub profile: String,
    /// True when no exact EDID-set match was found and the explicit override
    /// or `preferences.default_profile` fallback was selected.
    pub fallback: bool,
}

/// Matches the connected display fingerprint set against configured profiles.
///
/// Matching is order-independent and treats the connected fingerprints and
/// `match_displays` as sets. An exact match is preferred (`fallback = false`).
/// If no exact match exists, an explicit `profile_override` is used when
/// supplied, otherwise `preferences.default_profile`; both set
/// `fallback = true`. Unknown overrides or unavailable defaults are errors.
pub fn resolve_profile(
    config: &Config,
    connected_fingerprints: &[String],
    profile_override: Option<&str>,
) -> Result<ProfileMatch, ResolveError> {
    let mut connected_sorted: Vec<String> = Vec::new();
    for value in connected_fingerprints {
        if !is_valid_edid_fingerprint(value) {
            return Err(ResolveError::InvalidFingerprint {
                value: value.clone(),
            });
        }
        connected_sorted.push(value.clone());
    }
    connected_sorted.sort();
    connected_sorted.dedup();
    let connected_set: BTreeSet<&str> = connected_sorted.iter().map(String::as_str).collect();

    let mut exact_matches: Vec<String> = Vec::new();
    for (name, profile) in &config.profiles {
        let profile_set: BTreeSet<&str> =
            profile.match_displays.iter().map(String::as_str).collect();
        if !profile.match_displays.is_empty()
            && profile_set.len() == connected_set.len()
            && profile_set
                .iter()
                .all(|value| connected_set.contains(value))
        {
            exact_matches.push(name.clone());
        }
    }

    match exact_matches.as_slice() {
        [] => {}
        [name] => {
            return Ok(ProfileMatch {
                profile: name.clone(),
                fallback: false,
            });
        }
        _ => {
            return Err(ResolveError::AmbiguousProfileMatch {
                connected: connected_sorted,
                profiles: exact_matches,
            });
        }
    }

    if let Some(name) = profile_override {
        if config.profiles.contains_key(name) {
            return Ok(ProfileMatch {
                profile: name.to_string(),
                fallback: true,
            });
        }
        return Err(ResolveError::UnknownProfile {
            profile: name.to_string(),
        });
    }

    let default_profile = &config.preferences.default_profile;
    if config.profiles.contains_key(default_profile) {
        Ok(ProfileMatch {
            profile: default_profile.clone(),
            fallback: true,
        })
    } else {
        Err(ResolveError::NoMatchingProfile {
            connected: connected_sorted,
            default_profile: default_profile.clone(),
        })
    }
}

/// Partial volume overrides applied at launch time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VolumeOverrides {
    pub playfield: Option<u8>,
    pub backglass: Option<u8>,
    pub haptic: Option<u8>,
}

/// Partial display overrides applied at launch time for a specific role.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DisplayOverride {
    pub connector_hint: Option<String>,
    pub mode: Option<DisplayMode>,
    pub fullscreen: Option<String>,
    pub output_mode: Option<String>,
    pub rect: Option<Rect>,
    pub scale: Option<f64>,
    pub os_rotation: Option<String>,
    pub render_rotation: Option<u16>,
}

/// Launch-time arguments layered above defaults, profile, preferences, and
/// sparse table overrides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LaunchOverrides {
    /// Overrides the per-table `view.render_rotation` value.
    pub render_rotation: Option<u16>,
    pub volume: VolumeOverrides,
    /// Per-role display overrides; keys must name an active role present in
    /// the selected profile.
    pub displays: BTreeMap<DisplayRole, DisplayOverride>,
    pub compatibility: CompatibilityFlags,
}

/// Resolved per-table view settings.
///
/// `render_rotation` is the effective playfield render rotation after
/// precedence defaults -> profile playfield default -> table override ->
/// launch override.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewConfig {
    pub render_rotation: u16,
}

/// Resolved per-table PUP settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PupConfig {
    pub option_dir: Option<String>,
}

/// Effective configuration for one table launch, produced by [`resolve_table`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EffectiveConfig {
    pub runtime: RuntimeConfig,
    pub preferences: PreferencesConfig,
    pub profile: String,
    pub table_id: TableId,
    pub displays: Vec<DisplayConfig>,
    pub audio: AudioConfig,
    pub input: InputConfig,
    pub dof: DofConfig,
    pub view: ViewConfig,
    /// Profile-layer playfield render rotation baseline (before table and
    /// launch overrides), used to keep sparse per-table deltas sparse.
    pub profile_view_render_rotation: u16,
    pub pup: PupConfig,
    pub compatibility: CompatibilityFlags,
}

/// Resolves the effective configuration for a table launch using deterministic
/// precedence: defaults -> machine profile -> user preferences -> table
/// override -> launch-time arguments.
///
/// `table_id` selects sparse per-table deltas from the chosen profile; an
/// absent table entry simply contributes no deltas.
pub fn resolve_table(
    config: &Config,
    profile_name: &str,
    table_id: &TableId,
    launch_overrides: &LaunchOverrides,
) -> Result<EffectiveConfig, ResolveError> {
    validate_launch_overrides(launch_overrides, config.preferences.require_scale_1)?;

    let profile =
        config
            .profiles
            .get(profile_name)
            .ok_or_else(|| ResolveError::UnknownProfile {
                profile: profile_name.to_string(),
            })?;

    // Effective playfield render rotation starts from the profile layer
    // (defaults are represented by the defaulted profile sections and
    // effective defaults below); user preferences are carried in
    // `preferences`.
    let profile_render_rotation = profile
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .map(|display| display.render_rotation)
        .unwrap_or(0);
    let mut effective = EffectiveConfig {
        runtime: config.runtime.clone(),
        preferences: config.preferences.clone(),
        profile: profile_name.to_string(),
        table_id: table_id.clone(),
        displays: profile.displays.clone(),
        audio: profile.audio.clone(),
        input: profile.input.clone(),
        dof: profile.dof.clone(),
        view: ViewConfig {
            render_rotation: profile_render_rotation,
        },
        profile_view_render_rotation: profile_render_rotation,
        pup: PupConfig::default(),
        compatibility: CompatibilityFlags::default(),
    };

    // Sparse table override layer.
    if let Some(table_overrides) = profile.tables.get(table_id.as_str()) {
        if let Some(dmd) = &table_overrides.dmd {
            if let Some(display) = effective
                .displays
                .iter_mut()
                .find(|display| display.role == DisplayRole::Dmd)
            {
                if let Some(rect) = dmd.rect {
                    display.rect = Some(rect);
                }
                if let Some(rotation) = dmd.rotation {
                    display.render_rotation = rotation;
                }
            }
        }
        if let Some(audio) = &table_overrides.audio {
            if let Some(value) = audio.playfield_volume {
                effective.audio.volume.playfield = value;
            }
            if let Some(value) = audio.backglass_volume {
                effective.audio.volume.backglass = value;
            }
            if let Some(value) = audio.haptic_volume {
                effective.audio.volume.haptic = value;
            }
        }
        if let Some(pup) = &table_overrides.pup {
            if let Some(option_dir) = &pup.option_dir {
                effective.pup.option_dir = Some(option_dir.clone());
            }
        }
        if let Some(view) = &table_overrides.view {
            if let Some(rotation) = view.render_rotation {
                effective.view.render_rotation = rotation;
                if let Some(playfield) = effective
                    .displays
                    .iter_mut()
                    .find(|display| display.role == DisplayRole::Playfield)
                {
                    playfield.render_rotation = rotation;
                }
            }
        }
        if let Some(compatibility) = &table_overrides.compatibility {
            effective.compatibility.merge_over(compatibility);
        }
    }

    // Launch-time argument layer (highest precedence).
    if let Some(rotation) = launch_overrides.render_rotation {
        effective.view.render_rotation = rotation;
        if let Some(playfield) = effective
            .displays
            .iter_mut()
            .find(|display| display.role == DisplayRole::Playfield)
        {
            playfield.render_rotation = rotation;
        }
    }
    if let Some(value) = launch_overrides.volume.playfield {
        effective.audio.volume.playfield = value;
    }
    if let Some(value) = launch_overrides.volume.backglass {
        effective.audio.volume.backglass = value;
    }
    if let Some(value) = launch_overrides.volume.haptic {
        effective.audio.volume.haptic = value;
    }

    let mut playfield_display_rotation_override = None;
    for (role, overrides) in &launch_overrides.displays {
        let Some(display) = effective
            .displays
            .iter_mut()
            .find(|display| display.role == *role)
        else {
            return Err(ResolveError::MissingDisplayForRole {
                profile: profile_name.to_string(),
                role: *role,
            });
        };

        if let Some(connector_hint) = &overrides.connector_hint {
            display.connector_hint = Some(connector_hint.clone());
        }
        if let Some(mode) = overrides.mode {
            display.mode = mode;
        }
        if let Some(fullscreen) = &overrides.fullscreen {
            display.fullscreen = fullscreen.clone();
        }
        if let Some(output_mode) = &overrides.output_mode {
            display.output_mode = Some(output_mode.clone());
        }
        if let Some(rect) = overrides.rect {
            display.rect = Some(rect);
        }
        if let Some(scale) = overrides.scale {
            display.scale = scale;
        }
        if let Some(os_rotation) = &overrides.os_rotation {
            display.os_rotation = os_rotation.clone();
        }
        if let Some(render_rotation) = overrides.render_rotation {
            display.render_rotation = render_rotation;
            if *role == DisplayRole::Playfield {
                playfield_display_rotation_override = Some(render_rotation);
            }
        }
    }

    // A display-specific playfield launch override also updates the canonical
    // view rotation when no explicit top-level view render_rotation override
    // was supplied. Both are launch-layer arguments.
    if launch_overrides.render_rotation.is_none() {
        if let Some(rotation) = playfield_display_rotation_override {
            effective.view.render_rotation = rotation;
        }
    }

    effective
        .compatibility
        .merge_over(&launch_overrides.compatibility);

    Ok(effective)
}

fn invalid_override(field: impl Into<String>, message: impl Into<String>) -> ResolveError {
    ResolveError::InvalidOverride {
        field: field.into(),
        message: message.into(),
    }
}

fn validate_launch_overrides(
    overrides: &LaunchOverrides,
    require_scale_1: bool,
) -> Result<(), ResolveError> {
    if let Some(rotation) = overrides.render_rotation {
        if !RENDER_ROTATIONS.contains(&rotation) {
            return Err(invalid_override(
                "launch_overrides.render_rotation",
                format!("invalid render rotation {rotation}; expected 0, 90, 180, or 270"),
            ));
        }
    }

    for (field, value) in [
        (
            "launch_overrides.volume.playfield",
            overrides.volume.playfield,
        ),
        (
            "launch_overrides.volume.backglass",
            overrides.volume.backglass,
        ),
        ("launch_overrides.volume.haptic", overrides.volume.haptic),
    ] {
        if let Some(value) = value {
            if value > 100 {
                return Err(invalid_override(field, "must be between 0 and 100"));
            }
        }
    }

    for (role, display) in &overrides.displays {
        let base = format!("launch_overrides.displays.{}", role.as_str());
        if !role.is_active() {
            return Err(invalid_override(
                &base,
                "only active display roles can be overridden",
            ));
        }
        if let Some(connector_hint) = &display.connector_hint {
            if connector_hint.trim().is_empty() {
                return Err(invalid_override(
                    format!("{base}.connector_hint"),
                    "must not be empty",
                ));
            }
        }
        if let Some(mode) = display.mode {
            for (field, value) in [
                ("width", mode.width),
                ("height", mode.height),
                ("refresh", mode.refresh),
                ("depth", mode.depth),
            ] {
                if value == 0 {
                    return Err(invalid_override(
                        format!("{base}.mode.{field}"),
                        "must be greater than zero",
                    ));
                }
            }
        }
        if let Some(fullscreen) = &display.fullscreen {
            if !FULLSCREEN_MODES.contains(&fullscreen.as_str()) {
                return Err(invalid_override(
                    format!("{base}.fullscreen"),
                    "must be one of windowed, borderless, or exclusive",
                ));
            }
        }
        if let Some(output_mode) = &display.output_mode {
            if !OUTPUT_MODES.contains(&output_mode.as_str()) {
                return Err(invalid_override(
                    format!("{base}.output_mode"),
                    "must be one of disabled, floating, or embedded",
                ));
            }
        }
        if let Some(rect) = display.rect {
            if rect.width == 0 || rect.height == 0 {
                return Err(invalid_override(
                    format!("{base}.rect"),
                    "width and height must be greater than zero",
                ));
            }
        }
        if let Some(scale) = display.scale {
            if !scale.is_finite() || scale <= 0.0 {
                return Err(invalid_override(
                    format!("{base}.scale"),
                    "must be a positive finite number",
                ));
            }
            if require_scale_1 && scale != 1.0 {
                return Err(invalid_override(
                    format!("{base}.scale"),
                    "must be 1.0 when preferences.require_scale_1 is true",
                ));
            }
        }
        if let Some(os_rotation) = &display.os_rotation {
            if !OS_ROTATIONS.contains(&os_rotation.as_str()) {
                return Err(invalid_override(
                    format!("{base}.os_rotation"),
                    "must be one of normal, left, right, or inverted",
                ));
            }
        }
        if let Some(rotation) = display.render_rotation {
            if !RENDER_ROTATIONS.contains(&rotation) {
                return Err(invalid_override(
                    format!("{base}.render_rotation"),
                    "must be 0, 90, 180, or 270",
                ));
            }
        }
    }

    Ok(())
}
