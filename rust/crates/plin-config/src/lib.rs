#![forbid(unsafe_code)]
//! Schema-1 Plin configuration: types, strict validation, atomic snapshot
//! persistence, and deterministic profile/table resolution.

pub mod config;
pub mod error;
pub mod resolve;
pub mod store;

pub use config::{
    AudioConfig, CompatibilityFlags, Config, DisplayConfig, DisplayMode, DmdOverride, DofConfig,
    InputConfig, NudgeConfig, PreferencesConfig, ProfileConfig, PupOverride, Rect, RuntimeConfig,
    TableAudioOverride, TableOverrides, ViewOverride, VolumeConfig, CONFIG_SCHEMA_VERSION,
    FULLSCREEN_MODES, OS_ROTATIONS, OUTPUT_MODES, PLAYFIELD_AUDIO_MODES, RENDER_ROTATIONS,
};
pub use error::{ConfigError, ConfigStoreError, ResolveError, ValidationIssue};
pub use resolve::{
    resolve_profile, resolve_table, DisplayOverride, EffectiveConfig, LaunchOverrides,
    ProfileMatch, PupConfig, ViewConfig, VolumeOverrides,
};
pub use store::{snapshot_path, ConfigStore, LoadedConfig, SNAPSHOT_SUFFIX};
