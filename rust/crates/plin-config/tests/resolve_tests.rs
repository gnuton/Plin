use std::collections::BTreeMap;

use plin_config::{
    resolve_profile, resolve_table, CompatibilityFlags, Config, DisplayMode, DisplayOverride,
    LaunchOverrides, Rect, ResolveError, VolumeOverrides,
};
use plin_core::{DisplayRole, TableId};

const PF: &str = "edid:sha256:eba8cb543fd889225926a1c4bc72c674e259e49f135bce1c106baf3a5586208a";
const BG: &str = "edid:sha256:765ef17b0934b5f93b2706126df59a5332f120def7299b28a1cf2e02fa3820ef";
const DMD: &str = "edid:sha256:1794aa4576dabcdd267fde7041f17355390647212fa80b360ee546992436d07d";
const OTHER: &str = "edid:sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn table_id(value: &str) -> TableId {
    TableId::parse(value).unwrap()
}

fn config_with_alternate_profile() -> Config {
    let mut config = Config::example();
    let mut alternate = config.profiles["cabinet"].clone();
    alternate.match_displays = vec![OTHER.to_string()];
    alternate.displays[0].id = OTHER.to_string();
    config.profiles.insert("alternate".to_string(), alternate);
    config
}

#[test]
fn exact_profile_match_is_order_independent() {
    let config = Config::example();
    let connected = vec![DMD.to_string(), PF.to_string(), BG.to_string()];
    let matched = resolve_profile(&config, &connected, None).unwrap();
    assert_eq!(matched.profile, "cabinet");
    assert!(!matched.fallback);

    // Duplicate connected fingerprints collapse as a set.
    let duplicate = vec![
        PF.to_string(),
        PF.to_string(),
        BG.to_string(),
        DMD.to_string(),
    ];
    assert_eq!(resolve_profile(&config, &duplicate, None).unwrap(), matched);
}

#[test]
fn profile_match_prefers_exact_match_over_override() {
    let config = config_with_alternate_profile();
    let connected = vec![BG.to_string(), DMD.to_string(), PF.to_string()];
    let matched = resolve_profile(&config, &connected, Some("alternate")).unwrap();
    assert_eq!(matched.profile, "cabinet");
    assert!(!matched.fallback);
}

#[test]
fn missing_exact_match_falls_back_to_override_then_default() {
    let config = config_with_alternate_profile();
    let exact_alternate = vec![OTHER.to_string()];
    let matched = resolve_profile(&config, &exact_alternate, None).unwrap();
    assert_eq!(matched.profile, "alternate");
    assert!(!matched.fallback);

    let unknown = vec![
        "edid:sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_string(),
    ];

    let matched = resolve_profile(&config, &unknown, None).unwrap();
    assert_eq!(matched.profile, "cabinet");
    assert!(matched.fallback);

    let matched = resolve_profile(&config, &unknown, Some("alternate")).unwrap();
    assert_eq!(matched.profile, "alternate");
    assert!(matched.fallback);
}

#[test]
fn profile_resolution_errors_are_typed() {
    let config = Config::example();
    let error = resolve_profile(&config, &["bogus".to_string()], None).unwrap_err();
    assert!(matches!(error, ResolveError::InvalidFingerprint { .. }));

    let error = resolve_profile(&config, &[OTHER.to_string()], Some("missing")).unwrap_err();
    assert_eq!(
        error,
        ResolveError::UnknownProfile {
            profile: "missing".to_string()
        }
    );

    let mut config = Config::example();
    config.preferences.default_profile = "missing".to_string();
    let error = resolve_profile(&config, &[OTHER.to_string()], None).unwrap_err();
    assert!(matches!(error, ResolveError::NoMatchingProfile { .. }));

    let mut config = config_with_alternate_profile();
    let duplicate_matches = config.profiles["cabinet"].match_displays.clone();
    config.profiles.get_mut("alternate").unwrap().match_displays = duplicate_matches;
    let error = resolve_profile(
        &config,
        &[PF.to_string(), BG.to_string(), DMD.to_string()],
        None,
    )
    .unwrap_err();
    match error {
        ResolveError::AmbiguousProfileMatch { profiles, .. } => {
            assert_eq!(
                profiles,
                vec!["alternate".to_string(), "cabinet".to_string()]
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn resolve_table_applies_profile_and_sparse_table_overrides() {
    let config = Config::example();
    let effective = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides::default(),
    )
    .unwrap();

    assert_eq!(effective.profile, "cabinet");
    assert_eq!(effective.table_id, table_id("vps:1234"));
    assert_eq!(effective.runtime.id, "vpx-10.9.0-7328-plin.1");
    assert_eq!(effective.preferences, config.preferences);

    // Table override audio delta on top of profile volume.
    assert_eq!(effective.audio.volume.playfield, 100);
    assert_eq!(effective.audio.volume.backglass, 85);
    assert_eq!(effective.audio.volume.haptic, 100);

    // Table view override.
    assert_eq!(effective.view.render_rotation, 90);

    // Table PUP option directory override.
    assert_eq!(
        effective.pup.option_dir.as_deref(),
        Some("PuP-Pack_Options/Option 2 - FullDMD on Backglass")
    );

    // Table DMD rect override applied to the DMD display role.
    let dmd = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    assert_eq!(
        dmd.rect,
        Some(Rect {
            x: 200,
            y: 100,
            width: 624,
            height: 480
        })
    );
    assert_eq!(dmd.render_rotation, 0);

    // Compatibility flags remain sparse.
    assert_eq!(effective.compatibility.disable_b2s, Some(true));
    assert_eq!(effective.compatibility.disable_pup, None);

    // Profile sections inherited intact.
    assert_eq!(effective.input.controller_profile, "standard-gamepad");
    assert!(!effective.input.use_steam_input);
    assert!(!effective.dof.enabled);
    assert_eq!(
        effective.dof.config_dir.as_deref(),
        Some("$XDG_DATA_HOME/VPinballX/10.9/directoutputconfig")
    );
}

#[test]
fn resolve_table_without_table_entry_uses_profile_defaults() {
    let config = Config::example();
    let effective = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:9999"),
        &LaunchOverrides::default(),
    )
    .unwrap();

    assert_eq!(effective.audio.volume.backglass, 100);
    // The profile playfield render rotation is the effective view default.
    assert_eq!(effective.profile_view_render_rotation, 90);
    assert_eq!(effective.view.render_rotation, 90);
    assert!(effective.pup.option_dir.is_none());
    assert_eq!(effective.compatibility, CompatibilityFlags::default());

    let dmd = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    assert_eq!(
        dmd.rect,
        Some(Rect {
            x: 148,
            y: 64,
            width: 728,
            height: 640
        })
    );
    assert_eq!(dmd.render_rotation, 0);
}

#[test]
fn playfield_render_rotation_precedence_profile_table_launch() {
    let mut config = Config::example();
    config
        .profiles
        .get_mut("cabinet")
        .unwrap()
        .tables
        .get_mut("vps:1234")
        .unwrap()
        .view
        .as_mut()
        .unwrap()
        .render_rotation = Some(270);

    let playfield_rotation = |effective: &plin_config::EffectiveConfig| {
        effective
            .displays
            .iter()
            .find(|display| display.role == DisplayRole::Playfield)
            .unwrap()
            .render_rotation
    };

    // Profile layer.
    let profile_only = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:9999"),
        &LaunchOverrides::default(),
    )
    .unwrap();
    assert_eq!(profile_only.profile_view_render_rotation, 90);
    assert_eq!(profile_only.view.render_rotation, 90);
    assert_eq!(playfield_rotation(&profile_only), 90);

    // Table override layer.
    let table_only = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides::default(),
    )
    .unwrap();
    assert_eq!(table_only.profile_view_render_rotation, 90);
    assert_eq!(table_only.view.render_rotation, 270);
    assert_eq!(playfield_rotation(&table_only), 270);

    // Launch override with no table view override.
    let launch_only = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:9999"),
        &LaunchOverrides {
            render_rotation: Some(180),
            ..LaunchOverrides::default()
        },
    )
    .unwrap();
    assert_eq!(launch_only.profile_view_render_rotation, 90);
    assert_eq!(launch_only.view.render_rotation, 180);
    assert_eq!(playfield_rotation(&launch_only), 180);

    // Both set: launch wins over table override.
    let both = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            render_rotation: Some(180),
            ..LaunchOverrides::default()
        },
    )
    .unwrap();
    assert_eq!(both.profile_view_render_rotation, 90);
    assert_eq!(both.view.render_rotation, 180);
    assert_eq!(playfield_rotation(&both), 180);

    // A display-specific playfield launch override updates the canonical
    // view rotation when no top-level view override is given.
    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Playfield,
        DisplayOverride {
            render_rotation: Some(270),
            ..DisplayOverride::default()
        },
    );
    let display_override = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:9999"),
        &LaunchOverrides {
            displays,
            ..LaunchOverrides::default()
        },
    )
    .unwrap();
    assert_eq!(display_override.view.render_rotation, 270);
    assert_eq!(playfield_rotation(&display_override), 270);
}

#[test]
fn defaults_fill_missing_profile_sections() {
    let fp = format!("edid:sha256:{}", "d".repeat(64));
    let toml = format!(
        r#"
schema = 1
[runtime]
id = "vpx"
adapter = "vpx109"
[preferences]
default_profile = "handheld"
[profiles.handheld]
match_displays = ["{fp}"]
[[profiles.handheld.displays]]
id = "{fp}"
role = "playfield"
mode = {{ width = 1280, height = 800, refresh = 60, depth = 32 }}
"#
    );
    let config = Config::from_toml_str(&toml).unwrap();
    let effective = resolve_table(
        &config,
        "handheld",
        &table_id("vps:1"),
        &LaunchOverrides::default(),
    )
    .unwrap();

    assert_eq!(effective.audio.volume.playfield, 100);
    assert_eq!(effective.audio.volume.backglass, 100);
    assert_eq!(effective.audio.volume.haptic, 100);
    assert_eq!(effective.audio.playfield_mode, "stereo");
    assert_eq!(effective.input.controller_profile, "standard-gamepad");
    assert!(!effective.input.use_steam_input);
    assert!(effective.input.nudge.is_none());
    assert!(!effective.dof.enabled);
    assert!(effective.dof.safety_all_off_on_exit);
    assert_eq!(effective.view.render_rotation, 0);
    assert!(effective.pup.option_dir.is_none());
    assert_eq!(effective.compatibility, CompatibilityFlags::default());
}

#[test]
fn launch_overrides_win_over_table_profile_and_defaults() {
    let config = Config::example();
    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Playfield,
        DisplayOverride {
            connector_hint: Some("DP-9".to_string()),
            mode: Some(DisplayMode {
                width: 1440,
                height: 2560,
                refresh: 144,
                depth: 32,
            }),
            fullscreen: Some("windowed".to_string()),
            output_mode: Some("embedded".to_string()),
            rect: Some(Rect {
                x: 1,
                y: 2,
                width: 640,
                height: 480,
            }),
            scale: None,
            os_rotation: Some("left".to_string()),
            render_rotation: Some(180),
        },
    );
    displays.insert(
        DisplayRole::Dmd,
        DisplayOverride {
            rect: Some(Rect {
                x: 10,
                y: 20,
                width: 320,
                height: 240,
            }),
            render_rotation: Some(180),
            ..DisplayOverride::default()
        },
    );

    let overrides = LaunchOverrides {
        render_rotation: Some(270),
        volume: VolumeOverrides {
            playfield: Some(70),
            backglass: Some(60),
            haptic: Some(55),
        },
        displays,
        compatibility: CompatibilityFlags {
            disable_b2s: Some(false),
            disable_pup: Some(true),
            ..CompatibilityFlags::default()
        },
    };

    let effective = resolve_table(&config, "cabinet", &table_id("vps:1234"), &overrides).unwrap();

    assert_eq!(effective.audio.volume.playfield, 70);
    assert_eq!(effective.audio.volume.backglass, 60);
    assert_eq!(effective.audio.volume.haptic, 55);
    assert_eq!(effective.view.render_rotation, 270);
    assert_eq!(effective.preferences, config.preferences);

    let playfield = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    assert_eq!(playfield.connector_hint.as_deref(), Some("DP-9"));
    assert_eq!(
        playfield.mode,
        DisplayMode {
            width: 1440,
            height: 2560,
            refresh: 144,
            depth: 32
        }
    );
    assert_eq!(playfield.fullscreen, "windowed");
    assert_eq!(playfield.output_mode.as_deref(), Some("embedded"));
    assert_eq!(
        playfield.rect,
        Some(Rect {
            x: 1,
            y: 2,
            width: 640,
            height: 480
        })
    );
    assert_eq!(playfield.os_rotation, "left");
    assert_eq!(playfield.render_rotation, 180);
    assert_eq!(playfield.scale, 1.0);

    let dmd = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    assert_eq!(
        dmd.rect,
        Some(Rect {
            x: 10,
            y: 20,
            width: 320,
            height: 240
        })
    );
    assert_eq!(dmd.render_rotation, 180);

    assert_eq!(effective.compatibility.disable_b2s, Some(false));
    assert_eq!(effective.compatibility.disable_pup, Some(true));
    assert_eq!(effective.compatibility.disable_dof, None);
}

#[test]
fn table_dmd_rotation_is_applied_to_dmd_display() {
    let mut config = Config::example();
    let overrides = config
        .profiles
        .get_mut("cabinet")
        .unwrap()
        .tables
        .get_mut("vps:1234")
        .unwrap();
    overrides.dmd.as_mut().unwrap().rotation = Some(270);

    let effective = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides::default(),
    )
    .unwrap();
    let dmd = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    assert_eq!(dmd.render_rotation, 270);
}

#[test]
fn require_scale_1_preference_governs_launch_scale_overrides() {
    let config = Config::example();
    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Playfield,
        DisplayOverride {
            scale: Some(0.5),
            ..DisplayOverride::default()
        },
    );
    let overrides = LaunchOverrides {
        displays,
        ..LaunchOverrides::default()
    };
    let error = resolve_table(&config, "cabinet", &table_id("vps:1234"), &overrides).unwrap_err();
    match error {
        ResolveError::InvalidOverride { field, message } => {
            assert!(field.ends_with(".scale"), "{field}");
            assert!(message.contains("require_scale_1"), "{message}");
        }
        other => panic!("unexpected error: {other:?}"),
    }

    let mut relaxed = Config::example();
    relaxed.preferences.require_scale_1 = false;
    let effective = resolve_table(&relaxed, "cabinet", &table_id("vps:1234"), &overrides).unwrap();
    let playfield = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    assert_eq!(playfield.scale, 0.5);
}

#[test]
fn launch_scale_require_one_rejects_near_one_values() {
    let config = Config::example();
    for scale in [1.0000000000000002_f64, 0.9999999999999999_f64] {
        let mut displays = BTreeMap::new();
        displays.insert(
            DisplayRole::Playfield,
            DisplayOverride {
                scale: Some(scale),
                ..DisplayOverride::default()
            },
        );
        let overrides = LaunchOverrides {
            displays,
            ..LaunchOverrides::default()
        };
        let error =
            resolve_table(&config, "cabinet", &table_id("vps:1234"), &overrides).unwrap_err();
        match error {
            ResolveError::InvalidOverride { field, message } => {
                assert!(field.ends_with(".scale"), "{field}");
                assert!(message.contains("require_scale_1"), "{message}");
            }
            other => panic!("unexpected error for {scale}: {other:?}"),
        }
    }

    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Playfield,
        DisplayOverride {
            scale: Some(1.0),
            ..DisplayOverride::default()
        },
    );
    let overrides = LaunchOverrides {
        displays,
        ..LaunchOverrides::default()
    };
    let effective = resolve_table(&config, "cabinet", &table_id("vps:1234"), &overrides).unwrap();
    let playfield = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    assert_eq!(playfield.scale, 1.0);
}

#[test]
fn invalid_launch_overrides_are_rejected_with_field_paths() {
    let config = Config::example();

    let error = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            render_rotation: Some(45),
            ..LaunchOverrides::default()
        },
    )
    .unwrap_err();
    match error {
        ResolveError::InvalidOverride { field, .. } => {
            assert_eq!(field, "launch_overrides.render_rotation");
        }
        other => panic!("unexpected error: {other:?}"),
    }

    let error = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            volume: VolumeOverrides {
                backglass: Some(101),
                ..VolumeOverrides::default()
            },
            ..LaunchOverrides::default()
        },
    )
    .unwrap_err();
    match error {
        ResolveError::InvalidOverride { field, .. } => {
            assert_eq!(field, "launch_overrides.volume.backglass");
        }
        other => panic!("unexpected error: {other:?}"),
    }

    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Playfield,
        DisplayOverride {
            mode: Some(DisplayMode::default()),
            ..DisplayOverride::default()
        },
    );
    let error = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            displays,
            ..LaunchOverrides::default()
        },
    )
    .unwrap_err();
    match error {
        ResolveError::InvalidOverride { field, .. } => {
            assert_eq!(field, "launch_overrides.displays.playfield.mode.width");
        }
        other => panic!("unexpected error: {other:?}"),
    }

    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Unused,
        DisplayOverride {
            fullscreen: Some("windowed".to_string()),
            ..DisplayOverride::default()
        },
    );
    let error = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            displays,
            ..LaunchOverrides::default()
        },
    )
    .unwrap_err();
    assert!(matches!(error, ResolveError::InvalidOverride { .. }));

    let mut displays = BTreeMap::new();
    displays.insert(
        DisplayRole::Topper,
        DisplayOverride {
            fullscreen: Some("windowed".to_string()),
            ..DisplayOverride::default()
        },
    );
    let error = resolve_table(
        &config,
        "cabinet",
        &table_id("vps:1234"),
        &LaunchOverrides {
            displays,
            ..LaunchOverrides::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        error,
        ResolveError::MissingDisplayForRole {
            profile: "cabinet".to_string(),
            role: DisplayRole::Topper
        }
    );

    for (override_value, expected_suffix) in [
        (
            DisplayOverride {
                fullscreen: Some("bogus".to_string()),
                ..DisplayOverride::default()
            },
            ".fullscreen",
        ),
        (
            DisplayOverride {
                output_mode: Some("mirror".to_string()),
                ..DisplayOverride::default()
            },
            ".output_mode",
        ),
        (
            DisplayOverride {
                rect: Some(Rect {
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 1,
                }),
                ..DisplayOverride::default()
            },
            ".rect",
        ),
        (
            DisplayOverride {
                os_rotation: Some("up".to_string()),
                ..DisplayOverride::default()
            },
            ".os_rotation",
        ),
        (
            DisplayOverride {
                render_rotation: Some(30),
                ..DisplayOverride::default()
            },
            ".render_rotation",
        ),
    ] {
        let mut displays = BTreeMap::new();
        displays.insert(DisplayRole::Playfield, override_value);
        let error = resolve_table(
            &config,
            "cabinet",
            &table_id("vps:1234"),
            &LaunchOverrides {
                displays,
                ..LaunchOverrides::default()
            },
        )
        .unwrap_err();
        match error {
            ResolveError::InvalidOverride { field, .. } => {
                assert!(
                    field.ends_with(expected_suffix),
                    "{field} vs {expected_suffix}"
                );
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }
}

#[test]
fn resolve_table_rejects_unknown_profile() {
    let config = Config::example();
    let error = resolve_table(
        &config,
        "missing",
        &table_id("vps:1234"),
        &LaunchOverrides::default(),
    )
    .unwrap_err();
    assert_eq!(
        error,
        ResolveError::UnknownProfile {
            profile: "missing".to_string()
        }
    );
}
