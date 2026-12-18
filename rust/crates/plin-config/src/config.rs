use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use plin_core::{is_valid_edid_fingerprint, DisplayRole, TableId};

use crate::error::{ConfigError, ValidationIssue};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

pub const OS_ROTATIONS: [&str; 4] = ["normal", "left", "right", "inverted"];
pub const FULLSCREEN_MODES: [&str; 3] = ["windowed", "borderless", "exclusive"];
pub const OUTPUT_MODES: [&str; 3] = ["disabled", "floating", "embedded"];
pub const PLAYFIELD_AUDIO_MODES: [&str; 6] =
    ["stereo", "rear", "surround", "6ch", "ssf", "front_right"];
pub const RENDER_ROTATIONS: [u16; 4] = [0, 90, 180, 270];

fn default_scale() -> f64 {
    1.0
}

fn default_fullscreen() -> String {
    "borderless".to_string()
}

fn default_os_rotation() -> String {
    "normal".to_string()
}

fn default_stereo() -> String {
    "stereo".to_string()
}

fn default_controller_profile() -> String {
    "standard-gamepad".to_string()
}

fn is_default_audio(value: &AudioConfig) -> bool {
    *value == AudioConfig::default()
}

fn is_default_input(value: &InputConfig) -> bool {
    *value == InputConfig::default()
}

fn is_default_dof(value: &DofConfig) -> bool {
    *value == DofConfig::default()
}

/// Root schema-1 configuration document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default)]
    pub schema: u32,
    #[serde(default)]
    pub runtime: RuntimeConfig,
    #[serde(default)]
    pub preferences: PreferencesConfig,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileConfig>,
}

impl Config {
    /// Parses and strictly validates a configuration from TOML text.
    ///
    /// Parse and validation errors are returned as typed [`ConfigError`]
    /// values; semantic validation issues carry configuration field paths.
    pub fn from_toml_str(text: &str) -> Result<Self, ConfigError> {
        Self::from_toml_str_with_path(text, Path::new("<memory>"))
    }

    /// Parses and validates TOML text, reporting `path` in parse errors.
    pub fn from_toml_str_with_path(text: &str, path: &Path) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|source| ConfigError::Toml {
            path: path.to_path_buf(),
            source,
        })?;
        let issues = config.validate();
        if !issues.is_empty() {
            return Err(ConfigError::Validation(issues));
        }
        Ok(config)
    }

    /// Loads a configuration from disk strictly, refusing symlink paths and
    /// rejecting invalid TOML, schema violations, and validation failures.
    pub fn load_strict(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let bytes = plin_core::read_file_no_symlink(path).map_err(ConfigError::from)?;
        let text = String::from_utf8(bytes).map_err(|error| ConfigError::InvalidUtf8 {
            path: path.to_path_buf(),
            message: error.to_string(),
        })?;
        Self::from_toml_str_with_path(&text, path)
    }

    /// Validates the configuration and returns every issue found, with
    /// deterministic field paths.
    pub fn validate(&self) -> Vec<ValidationIssue> {
        let mut issues = Vec::new();

        if self.schema != CONFIG_SCHEMA_VERSION {
            issues.push(ValidationIssue::new(
                "schema",
                format!(
                    "unsupported schema {} (expected {CONFIG_SCHEMA_VERSION})",
                    self.schema
                ),
            ));
        }

        if self.runtime.id.trim().is_empty() {
            issues.push(ValidationIssue::new("runtime.id", "must not be empty"));
        }
        if self.runtime.adapter.trim().is_empty() {
            issues.push(ValidationIssue::new("runtime.adapter", "must not be empty"));
        }

        if self.preferences.default_profile.trim().is_empty() {
            issues.push(ValidationIssue::new(
                "preferences.default_profile",
                "must not be empty",
            ));
        } else if !self
            .profiles
            .contains_key(&self.preferences.default_profile)
        {
            issues.push(ValidationIssue::new(
                "preferences.default_profile",
                format!(
                    "references unknown profile `{}`",
                    self.preferences.default_profile
                ),
            ));
        }

        if self.profiles.is_empty() {
            issues.push(ValidationIssue::new(
                "profiles",
                "must define at least one profile",
            ));
        }

        let mut match_sets: BTreeMap<Vec<String>, String> = BTreeMap::new();

        for (profile_name, profile) in &self.profiles {
            let base = profile_path(profile_name);
            if profile_name.is_empty() || profile_name.chars().any(char::is_control) {
                issues.push(ValidationIssue::new(
                    "profiles",
                    "profile names must be non-empty and must not contain control characters",
                ));
            }

            let mut valid_match_displays: Vec<String> = Vec::new();
            if profile.match_displays.is_empty() {
                issues.push(ValidationIssue::new(
                    format!("{base}.match_displays"),
                    "must not be empty",
                ));
            }
            let mut seen_match = BTreeSet::new();
            for (index, fingerprint) in profile.match_displays.iter().enumerate() {
                let path = format!("{base}.match_displays[{index}]");
                if !is_valid_edid_fingerprint(fingerprint) {
                    issues.push(ValidationIssue::new(
                        path.clone(),
                        format!(
                            "invalid EDID fingerprint `{fingerprint}`; expected `edid:sha256:<64 lowercase hex>`"
                        ),
                    ));
                } else {
                    valid_match_displays.push(fingerprint.clone());
                }
                if !seen_match.insert(fingerprint) {
                    issues.push(ValidationIssue::new(
                        path,
                        format!("duplicate display fingerprint `{fingerprint}`"),
                    ));
                }
            }
            let mut sorted_match_set = valid_match_displays.clone();
            sorted_match_set.sort();
            sorted_match_set.dedup();
            if !sorted_match_set.is_empty() {
                if let Some(other) = match_sets.get(&sorted_match_set) {
                    issues.push(ValidationIssue::new(
                        format!("{base}.match_displays"),
                        format!("matches the same display fingerprint set as profile `{other}`"),
                    ));
                } else {
                    match_sets.insert(sorted_match_set, profile_name.clone());
                }
            }

            validate_profile(
                &base,
                profile,
                &valid_match_displays,
                self.preferences.require_scale_1,
                &mut issues,
            );
        }

        issues
    }

    /// Returns `Ok(())` when validation finds no issues.
    pub fn validate_strict(&self) -> Result<(), ConfigError> {
        let issues = self.validate();
        if issues.is_empty() {
            Ok(())
        } else {
            Err(ConfigError::Validation(issues))
        }
    }

    /// Serializes the configuration to human-editable TOML after validation.
    pub fn to_toml_string(&self) -> Result<String, ConfigError> {
        self.validate_strict()?;
        let mut output = toml::to_string_pretty(self).map_err(|error| ConfigError::Serialize {
            message: error.to_string(),
        })?;
        if !output.ends_with('\n') {
            output.push('\n');
        }
        Ok(output)
    }

    /// Returns the checked-in example cabinet configuration.
    pub fn example() -> Self {
        Self::from_toml_str(include_str!("../../../../config/examples/cabinet.toml"))
            .expect("bundled example configuration must be valid")
    }
}

/// Runtime selection for this machine.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RuntimeConfig {
    pub id: String,
    pub adapter: String,
}

/// Machine-level preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PreferencesConfig {
    pub default_profile: String,
    pub require_scale_1: bool,
    pub telemetry: bool,
}

impl Default for PreferencesConfig {
    fn default() -> Self {
        Self {
            default_profile: String::new(),
            require_scale_1: true,
            telemetry: false,
        }
    }
}

/// Machine profile matched by the connected EDID fingerprint set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileConfig {
    #[serde(default)]
    pub match_displays: Vec<String>,
    #[serde(default)]
    pub displays: Vec<DisplayConfig>,
    #[serde(default, skip_serializing_if = "is_default_audio")]
    pub audio: AudioConfig,
    #[serde(default, skip_serializing_if = "is_default_input")]
    pub input: InputConfig,
    #[serde(default, skip_serializing_if = "is_default_dof")]
    pub dof: DofConfig,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, TableOverrides>,
}

/// A display assigned to a profile role.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector_hint: Option<String>,
    pub role: DisplayRole,
    #[serde(default)]
    pub mode: DisplayMode,
    #[serde(default = "default_fullscreen")]
    pub fullscreen: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
    #[serde(default = "default_scale")]
    pub scale: f64,
    #[serde(default = "default_os_rotation")]
    pub os_rotation: String,
    #[serde(default)]
    pub render_rotation: u16,
}

/// Display mode in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DisplayMode {
    pub width: u32,
    pub height: u32,
    pub refresh: u32,
    pub depth: u32,
}

/// Output-local rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioConfig {
    pub playfield_sink: String,
    pub backglass_sink: String,
    pub playfield_mode: String,
    pub haptic_sink: String,
    pub volume: VolumeConfig,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            playfield_sink: String::new(),
            backglass_sink: String::new(),
            playfield_mode: default_stereo(),
            haptic_sink: String::new(),
            volume: VolumeConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VolumeConfig {
    pub playfield: u8,
    pub backglass: u8,
    pub haptic: u8,
}

impl Default for VolumeConfig {
    fn default() -> Self {
        Self {
            playfield: 100,
            backglass: 100,
            haptic: 100,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InputConfig {
    pub controller_profile: String,
    pub use_steam_input: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nudge: Option<NudgeConfig>,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            controller_profile: default_controller_profile(),
            use_steam_input: false,
            nudge: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NudgeConfig {
    pub sensor: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cabinet_weight_kg: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DofConfig {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    pub safety_all_off_on_exit: bool,
}

impl Default for DofConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            config_dir: None,
            safety_all_off_on_exit: true,
        }
    }
}

/// Sparse per-table deltas keyed by stable table ID.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TableOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dmd: Option<DmdOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio: Option<TableAudioOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pup: Option<PupOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewOverride>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<CompatibilityFlags>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DmdOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rect: Option<Rect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TableAudioOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playfield_volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backglass_volume: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub haptic_volume: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PupOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_dir: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ViewOverride {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub render_rotation: Option<u16>,
}

/// Per-table compatibility/plugin disable flags.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CompatibilityFlags {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_b2s: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_pup: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_dof: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_altsound: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_flexdmd: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_serum: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_dmdutil: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disable_vni: Option<bool>,
}

impl CompatibilityFlags {
    /// Merges `other` on top of `self`; set fields in `other` win.
    pub fn merge_over(&mut self, other: &Self) {
        if other.disable_b2s.is_some() {
            self.disable_b2s = other.disable_b2s;
        }
        if other.disable_pup.is_some() {
            self.disable_pup = other.disable_pup;
        }
        if other.disable_dof.is_some() {
            self.disable_dof = other.disable_dof;
        }
        if other.disable_altsound.is_some() {
            self.disable_altsound = other.disable_altsound;
        }
        if other.disable_flexdmd.is_some() {
            self.disable_flexdmd = other.disable_flexdmd;
        }
        if other.disable_serum.is_some() {
            self.disable_serum = other.disable_serum;
        }
        if other.disable_dmdutil.is_some() {
            self.disable_dmdutil = other.disable_dmdutil;
        }
        if other.disable_vni.is_some() {
            self.disable_vni = other.disable_vni;
        }
    }
}

fn profile_path(name: &str) -> String {
    if !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        format!("profiles.{name}")
    } else {
        format!("profiles[\"{}\"]", name.escape_default())
    }
}

fn table_path(profile_base: &str, table_id: &str) -> String {
    format!("{profile_base}.tables[\"{}\"]", table_id.escape_default())
}

fn validate_profile(
    base: &str,
    profile: &ProfileConfig,
    valid_match_displays: &[String],
    require_scale_1: bool,
    issues: &mut Vec<ValidationIssue>,
) {
    if profile.displays.is_empty() {
        issues.push(ValidationIssue::new(
            format!("{base}.displays"),
            "must contain at least one display",
        ));
    } else if !profile
        .displays
        .iter()
        .any(|display| display.role == DisplayRole::Playfield)
    {
        issues.push(ValidationIssue::new(
            format!("{base}.displays"),
            "must contain at least one display with role `playfield`",
        ));
    }

    let match_set: BTreeSet<&str> = valid_match_displays.iter().map(String::as_str).collect();
    let mut seen_ids: BTreeMap<&str, usize> = BTreeMap::new();
    let mut seen_roles: BTreeMap<DisplayRole, usize> = BTreeMap::new();

    for (index, display) in profile.displays.iter().enumerate() {
        let display_base = format!("{base}.displays[{index}]");

        if !is_valid_edid_fingerprint(&display.id) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.id"),
                format!(
                    "invalid EDID fingerprint `{}`; expected `edid:sha256:<64 lowercase hex>`",
                    display.id
                ),
            ));
        } else if !match_set.contains(display.id.as_str()) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.id"),
                format!(
                    "fingerprint `{}` is not listed in {base}.match_displays",
                    display.id
                ),
            ));
        }

        if let Some(previous) = seen_ids.insert(display.id.as_str(), index) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.id"),
                format!(
                    "duplicate display id `{}` (also at display index {previous})",
                    display.id
                ),
            ));
        }

        if let Some(connector_hint) = &display.connector_hint {
            if connector_hint.trim().is_empty() {
                issues.push(ValidationIssue::new(
                    format!("{display_base}.connector_hint"),
                    "must not be empty when present",
                ));
            }
        }

        validate_mode(&format!("{display_base}.mode"), display.mode, issues);

        if !FULLSCREEN_MODES.contains(&display.fullscreen.as_str()) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.fullscreen"),
                format!(
                    "invalid fullscreen mode `{}`; expected one of {}",
                    display.fullscreen,
                    FULLSCREEN_MODES.join(", ")
                ),
            ));
        }

        if let Some(output_mode) = &display.output_mode {
            if !OUTPUT_MODES.contains(&output_mode.as_str()) {
                issues.push(ValidationIssue::new(
                    format!("{display_base}.output_mode"),
                    format!(
                        "invalid output mode `{output_mode}`; expected one of {}",
                        OUTPUT_MODES.join(", ")
                    ),
                ));
            }
        }

        if let Some(rect) = display.rect {
            validate_rect(&format!("{display_base}.rect"), rect, issues);
        }

        if !display.scale.is_finite() || display.scale <= 0.0 {
            issues.push(ValidationIssue::new(
                format!("{display_base}.scale"),
                "must be a positive finite number",
            ));
        } else if require_scale_1 && display.scale != 1.0 {
            issues.push(ValidationIssue::new(
                format!("{display_base}.scale"),
                "must be 1.0 when preferences.require_scale_1 is true",
            ));
        }

        if !OS_ROTATIONS.contains(&display.os_rotation.as_str()) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.os_rotation"),
                format!(
                    "invalid OS rotation `{}`; expected one of {}",
                    display.os_rotation,
                    OS_ROTATIONS.join(", ")
                ),
            ));
        }

        if !RENDER_ROTATIONS.contains(&display.render_rotation) {
            issues.push(ValidationIssue::new(
                format!("{display_base}.render_rotation"),
                format!(
                    "invalid render rotation {}; expected one of 0, 90, 180, 270",
                    display.render_rotation
                ),
            ));
        }

        if display.role.is_active() {
            if let Some(previous) = seen_roles.insert(display.role, index) {
                issues.push(ValidationIssue::new(
                    format!("{display_base}.role"),
                    format!(
                        "duplicate role `{}` (also at display index {previous}); at most one display may use each active role",
                        display.role
                    ),
                ));
            }
        }
    }

    validate_audio(&format!("{base}.audio"), &profile.audio, issues);

    if profile.input.controller_profile.trim().is_empty() {
        issues.push(ValidationIssue::new(
            format!("{base}.input.controller_profile"),
            "must not be empty",
        ));
    }
    if let Some(nudge) = &profile.input.nudge {
        if nudge.sensor.trim().is_empty() {
            issues.push(ValidationIssue::new(
                format!("{base}.input.nudge.sensor"),
                "must not be empty",
            ));
        }
        if nudge.cabinet_weight_kg == Some(0) {
            issues.push(ValidationIssue::new(
                format!("{base}.input.nudge.cabinet_weight_kg"),
                "must be greater than zero",
            ));
        }
    }

    if let Some(config_dir) = &profile.dof.config_dir {
        if config_dir.trim().is_empty() {
            issues.push(ValidationIssue::new(
                format!("{base}.dof.config_dir"),
                "must not be empty when present",
            ));
        }
    }

    for (table_id, overrides) in &profile.tables {
        validate_table_overrides(&table_path(base, table_id), table_id, overrides, issues);
    }
}

fn validate_mode(path: &str, mode: DisplayMode, issues: &mut Vec<ValidationIssue>) {
    if mode.width == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.width"),
            "must be greater than zero",
        ));
    }
    if mode.height == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.height"),
            "must be greater than zero",
        ));
    }
    if mode.refresh == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.refresh"),
            "must be greater than zero",
        ));
    }
    if mode.depth == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.depth"),
            "must be greater than zero",
        ));
    }
}

fn validate_rect(path: &str, rect: Rect, issues: &mut Vec<ValidationIssue>) {
    if rect.width == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.width"),
            "must be greater than zero",
        ));
    }
    if rect.height == 0 {
        issues.push(ValidationIssue::new(
            format!("{path}.height"),
            "must be greater than zero",
        ));
    }
}

fn validate_audio(path: &str, audio: &AudioConfig, issues: &mut Vec<ValidationIssue>) {
    if !PLAYFIELD_AUDIO_MODES.contains(&audio.playfield_mode.as_str()) {
        issues.push(ValidationIssue::new(
            format!("{path}.playfield_mode"),
            format!(
                "invalid playfield audio mode `{}`; expected one of {}",
                audio.playfield_mode,
                PLAYFIELD_AUDIO_MODES.join(", ")
            ),
        ));
    }
    validate_volume(&format!("{path}.volume"), audio.volume, issues);
}

fn validate_volume(path: &str, volume: VolumeConfig, issues: &mut Vec<ValidationIssue>) {
    for (field, value) in [
        ("playfield", volume.playfield),
        ("backglass", volume.backglass),
        ("haptic", volume.haptic),
    ] {
        if value > 100 {
            issues.push(ValidationIssue::new(
                format!("{path}.{field}"),
                "must be between 0 and 100",
            ));
        }
    }
}

fn validate_table_overrides(
    base: &str,
    table_id: &str,
    overrides: &TableOverrides,
    issues: &mut Vec<ValidationIssue>,
) {
    if let Err(error) = TableId::parse(table_id) {
        issues.push(ValidationIssue::new(base, error.to_string()));
    }

    if let Some(dmd) = &overrides.dmd {
        if let Some(rect) = dmd.rect {
            validate_rect(&format!("{base}.dmd.rect"), rect, issues);
        }
        if let Some(rotation) = dmd.rotation {
            if !RENDER_ROTATIONS.contains(&rotation) {
                issues.push(ValidationIssue::new(
                    format!("{base}.dmd.rotation"),
                    format!("invalid rotation {rotation}; expected one of 0, 90, 180, 270"),
                ));
            }
        }
    }

    if let Some(audio) = &overrides.audio {
        for (field, value) in [
            ("playfield_volume", audio.playfield_volume),
            ("backglass_volume", audio.backglass_volume),
            ("haptic_volume", audio.haptic_volume),
        ] {
            if let Some(value) = value {
                if value > 100 {
                    issues.push(ValidationIssue::new(
                        format!("{base}.audio.{field}"),
                        "must be between 0 and 100",
                    ));
                }
            }
        }
    }

    if let Some(pup) = &overrides.pup {
        if let Some(option_dir) = &pup.option_dir {
            if let Err(reason) = validate_relative_path(option_dir) {
                issues.push(ValidationIssue::new(
                    format!("{base}.pup.option_dir"),
                    reason,
                ));
            }
        }
    }

    if let Some(view) = &overrides.view {
        if let Some(rotation) = view.render_rotation {
            if !RENDER_ROTATIONS.contains(&rotation) {
                issues.push(ValidationIssue::new(
                    format!("{base}.view.render_rotation"),
                    format!("invalid render rotation {rotation}; expected one of 0, 90, 180, 270"),
                ));
            }
        }
    }
}

fn validate_relative_path(value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err("must not be empty".to_string());
    }
    if value.contains('\0') || value.contains('\\') {
        return Err("must be a relative path without backslashes or NUL bytes".to_string());
    }
    if value.starts_with('/') {
        return Err("must be a relative path".to_string());
    }
    for component in Path::new(value).components() {
        if !matches!(component, Component::Normal(_)) {
            return Err("must be a relative path without `.` or `..` components".to_string());
        }
    }
    Ok(())
}
