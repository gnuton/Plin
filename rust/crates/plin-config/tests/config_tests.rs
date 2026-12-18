use std::fs;

use plin_config::{
    AudioConfig, CompatibilityFlags, Config, ConfigError, NudgeConfig, Rect, TableOverrides,
};
use plin_core::DisplayRole;

const EXAMPLE_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../config/examples/cabinet.toml"
);

fn issue_paths(config: &Config) -> Vec<String> {
    let mut paths: Vec<String> = config
        .validate()
        .into_iter()
        .map(|issue| issue.path)
        .collect();
    paths.sort();
    paths
}

fn assert_issue(config: &Config, expected_path: &str) {
    let issues = config.validate();
    assert!(
        issues.iter().any(|issue| issue.path == expected_path),
        "expected issue at `{expected_path}`, got: {issues:?}"
    );
}

#[test]
fn example_fixture_loads_strictly_and_validates() {
    let config = Config::load_strict(std::path::Path::new(EXAMPLE_PATH)).unwrap();
    assert_eq!(config, Config::example());
    assert_eq!(config.schema, 1);
    assert_eq!(config.runtime.id, "vpx-10.9.0-7328-plin.1");
    assert_eq!(config.runtime.adapter, "vpx109");
    assert_eq!(config.preferences.default_profile, "cabinet");
    assert!(config.preferences.require_scale_1);
    assert!(!config.preferences.telemetry);
    assert_eq!(config.profiles.len(), 1);

    let profile = &config.profiles["cabinet"];
    assert_eq!(profile.match_displays.len(), 3);
    assert_eq!(profile.displays.len(), 3);
    assert_eq!(profile.displays[0].role, DisplayRole::Playfield);
    assert_eq!(profile.displays[1].role, DisplayRole::Backglass);
    assert_eq!(profile.displays[2].role, DisplayRole::Dmd);
    assert_eq!(profile.displays[0].render_rotation, 90);
    // Omitted display fields receive defaults.
    assert_eq!(profile.displays[1].scale, 1.0);
    assert_eq!(profile.displays[1].os_rotation, "normal");
    assert_eq!(profile.displays[1].render_rotation, 0);
    assert_eq!(profile.displays[2].fullscreen, "windowed");
    assert!(profile.displays[2].rect.is_some());

    assert_eq!(profile.audio.playfield_mode, "ssf");
    assert_eq!(profile.input.controller_profile, "standard-gamepad");
    assert!(profile.dof.safety_all_off_on_exit);
    assert!(!profile.dof.enabled);

    let table = &profile.tables["vps:1234"];
    assert_eq!(table.audio.unwrap().backglass_volume, Some(85));
    assert_eq!(table.view.as_ref().unwrap().render_rotation, Some(90));
    assert_eq!(
        table.compatibility.as_ref().unwrap().disable_b2s,
        Some(true)
    );
    assert!(config.validate().is_empty());
}

#[test]
fn serialization_round_trips_and_preserves_sparse_table_overrides() {
    let config = Config::example();
    let text = config.to_toml_string().unwrap();
    assert!(text.contains("schema = 1"));
    assert!(text.contains("[profiles.cabinet]"));
    assert!(text.contains("vps:1234"));
    assert!(text.contains("option_dir"));
    assert!(text.contains("disable_b2s"));

    let reparsed = Config::from_toml_str(&text).unwrap();
    assert_eq!(reparsed, config);
}

#[test]
fn defaulted_sections_are_omitted_from_serialized_output() {
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.audio = AudioConfig::default();
    profile.input = plin_config::InputConfig::default();
    profile.dof = plin_config::DofConfig::default();
    let text = config.to_toml_string().unwrap();
    assert!(!text.contains("[profiles.cabinet.audio]"), "{text}");
    assert!(!text.contains("[profiles.cabinet.input]"), "{text}");
    assert!(!text.contains("[profiles.cabinet.dof]"), "{text}");
    assert_eq!(Config::from_toml_str(&text).unwrap(), config);
}

#[test]
fn missing_file_is_io_error() {
    let error =
        Config::load_strict(std::path::Path::new("/nonexistent/plin/config.toml")).unwrap_err();
    assert_eq!(error.kind(), "io");
    assert!(matches!(error, ConfigError::Io { .. }));
}

#[test]
fn malformed_toml_is_parse_error() {
    let error = Config::from_toml_str("schema = 1\n[profiles.cabinet\n").unwrap_err();
    assert_eq!(error.kind(), "toml");
    assert!(matches!(error, ConfigError::Toml { .. }));
    assert!(error.to_string().contains("TOML parse error"));
}

#[test]
fn unknown_fields_are_rejected() {
    let mut text = fs::read_to_string(EXAMPLE_PATH).unwrap();
    text.push_str("\nunknown_field = true\n");
    let error = Config::from_toml_str(&text).unwrap_err();
    assert_eq!(error.kind(), "toml");
    assert!(error.to_string().contains("unknown field"), "{error}");

    let error = Config::from_toml_str(&format!(
        r#"
schema = 1
[runtime]
id = "vpx"
adapter = "vpx109"
[preferences]
default_profile = "cabinet"
[profiles.cabinet]
match_displays = ["{}"]
[[profiles.cabinet.displays]]
id = "{}"
role = "playfield"
mode = {{ width = 1280, height = 800, refresh = 60, depth = 32 }}
[profiles.cabinet.tables."vps:1"]
compatibility = {{ not_a_real_flag = true }}
"#,
        "a".repeat(64),
        "a".repeat(64)
    ))
    .unwrap_err();
    assert_eq!(error.kind(), "toml");
}

#[test]
fn schema_must_equal_one() {
    let mut config = Config::example();
    config.schema = 2;
    assert_issue(&config, "schema");
}

#[test]
fn profiles_must_be_non_empty() {
    let mut config = Config::example();
    config.profiles.clear();
    let issues = config.validate();
    assert!(issues
        .iter()
        .any(|issue| issue.path == "profiles" && issue.message.contains("at least one")));
    // The configured default profile no longer exists.
    assert!(issues
        .iter()
        .any(|issue| issue.path == "preferences.default_profile"));
}

#[test]
fn default_profile_must_exist() {
    let mut config = Config::example();
    config.preferences.default_profile = "missing".to_string();
    assert_issue(&config, "preferences.default_profile");
}

#[test]
fn runtime_id_and_adapter_must_be_non_empty() {
    let mut config = Config::example();
    config.runtime.id = "   ".to_string();
    config.runtime.adapter = String::new();
    assert_issue(&config, "runtime.id");
    assert_issue(&config, "runtime.adapter");
}

#[test]
fn match_displays_must_be_non_empty_and_valid_fingerprints() {
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.match_displays.clear();
    assert_issue(&config, "profiles.cabinet.match_displays");

    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.match_displays[0] = "not-an-edid".to_string();
    assert_issue(&config, "profiles.cabinet.match_displays[0]");
    let issues = config.validate();
    assert!(issues
        .iter()
        .any(|issue| issue.path == "profiles.cabinet.displays[0].id"));

    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    let duplicate = profile.match_displays[0].clone();
    profile.match_displays.push(duplicate);
    assert_issue(&config, "profiles.cabinet.match_displays[3]");
}

#[test]
fn display_ids_must_be_valid_unique_and_listed_in_match_displays() {
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.displays[0].id = "bad".to_string();
    assert_issue(&config, "profiles.cabinet.displays[0].id");

    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.displays[1].id = profile.displays[0].id.clone();
    assert_issue(&config, "profiles.cabinet.displays[1].id");

    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.displays[0].id = format!("edid:sha256:{}", "f".repeat(64));
    assert_issue(&config, "profiles.cabinet.displays[0].id");
}

#[test]
fn active_display_roles_must_be_unique_but_unused_may_repeat() {
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.displays[1].role = DisplayRole::Playfield;
    assert_issue(&config, "profiles.cabinet.displays[1].role");

    let mut config = Config::example();
    let fp2 = format!("edid:sha256:{}", "b".repeat(64));
    let fp3 = format!("edid:sha256:{}", "c".repeat(64));
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.match_displays.push(fp2.clone());
    profile.match_displays.push(fp3.clone());
    let template = profile.displays[0].clone();
    let mut first = template.clone();
    first.id = fp2;
    first.role = DisplayRole::Unused;
    first.connector_hint = None;
    let mut second = template;
    second.id = fp3;
    second.role = DisplayRole::Unused;
    second.connector_hint = None;
    profile.displays.push(first);
    profile.displays.push(second);
    assert!(config.validate().is_empty(), "{:?}", config.validate());
}

#[test]
fn display_fields_are_validated_with_paths() {
    let mut config = Config::example();
    {
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.displays[0].mode.width = 0;
        profile.displays[0].mode.height = 0;
        profile.displays[0].mode.refresh = 0;
        profile.displays[0].mode.depth = 0;
    }
    for field in ["width", "height", "refresh", "depth"] {
        assert_issue(
            &config,
            &format!("profiles.cabinet.displays[0].mode.{field}"),
        );
    }

    let mut config = Config::example();
    {
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.displays[0].fullscreen = "maximized".to_string();
        profile.displays[0].output_mode = Some("mirror".to_string());
        profile.displays[0].os_rotation = "sideways".to_string();
        profile.displays[0].render_rotation = 45;
        profile.displays[0].connector_hint = Some("  ".to_string());
        profile.displays[0].rect = Some(Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 10,
        });
    }
    for field in [
        "fullscreen",
        "output_mode",
        "os_rotation",
        "render_rotation",
        "connector_hint",
        "rect.width",
    ] {
        assert_issue(&config, &format!("profiles.cabinet.displays[0].{field}"));
    }

    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.displays[0].scale = f64::NAN;
    assert_issue(&config, "profiles.cabinet.displays[0].scale");
}

#[test]
fn scale_must_be_one_when_preference_requires_it() {
    let mut config = Config::example();
    config.preferences.require_scale_1 = true;
    config.profiles.get_mut("cabinet").unwrap().displays[1].scale = 1.25;
    let issues = config.validate();
    let issue = issues
        .iter()
        .find(|issue| issue.path == "profiles.cabinet.displays[1].scale")
        .unwrap();
    assert!(issue.message.contains("require_scale_1"), "{issue:?}");

    config.preferences.require_scale_1 = false;
    assert!(config.validate().is_empty());
}

#[test]
fn scale_require_one_rejects_near_one_values() {
    let mut config = Config::example();
    config.preferences.require_scale_1 = true;
    for scale in [1.0000000000000002_f64, 0.9999999999999999_f64] {
        config.profiles.get_mut("cabinet").unwrap().displays[1].scale = scale;
        let issues = config.validate();
        let issue = issues
            .iter()
            .find(|issue| issue.path == "profiles.cabinet.displays[1].scale")
            .unwrap_or_else(|| panic!("expected scale issue for {scale}, got {issues:?}"));
        assert!(issue.message.contains("require_scale_1"), "{issue:?}");
    }

    config.profiles.get_mut("cabinet").unwrap().displays[1].scale = 1.0;
    assert!(config.validate().is_empty());
}

#[test]
fn profile_requires_a_playfield_display() {
    // Backglass only: fails even though the profile has a display.
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    let backglass = profile.displays[1].clone();
    profile.displays = vec![backglass];
    let issues = config.validate();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].path, "profiles.cabinet.displays");
    assert!(issues[0].message.contains("playfield"), "{issues:?}");

    // Backglass plus unused: still no playfield, still fails.
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    let backglass = profile.displays[1].clone();
    let mut unused = profile.displays[2].clone();
    unused.role = DisplayRole::Unused;
    profile.displays = vec![backglass, unused];
    let issues = config.validate();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(issues[0].path, "profiles.cabinet.displays");
    assert!(issues[0].message.contains("playfield"), "{issues:?}");

    // The checked-in example still passes with its playfield display.
    assert!(Config::example().validate().is_empty());
}

#[test]
fn audio_input_dof_sections_are_validated() {
    let mut config = Config::example();
    {
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.audio.playfield_mode = "quad".to_string();
        profile.audio.volume.playfield = 101;
        profile.audio.volume.backglass = 101;
        profile.audio.volume.haptic = 101;
        profile.input.controller_profile = " ".to_string();
        profile.input.nudge = Some(NudgeConfig {
            sensor: String::new(),
            cabinet_weight_kg: Some(0),
        });
        profile.dof.config_dir = Some("   ".to_string());
    }
    for path in [
        "profiles.cabinet.audio.playfield_mode",
        "profiles.cabinet.audio.volume.playfield",
        "profiles.cabinet.audio.volume.backglass",
        "profiles.cabinet.audio.volume.haptic",
        "profiles.cabinet.input.controller_profile",
        "profiles.cabinet.input.nudge.sensor",
        "profiles.cabinet.input.nudge.cabinet_weight_kg",
        "profiles.cabinet.dof.config_dir",
    ] {
        assert_issue(&config, path);
    }
}

#[test]
fn table_overrides_are_validated() {
    let mut config = Config::example();
    {
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.tables.insert(
            "bad/key".to_string(),
            TableOverrides {
                dmd: Some(plin_config::DmdOverride {
                    rect: Some(Rect {
                        x: 0,
                        y: 0,
                        width: 0,
                        height: 480,
                    }),
                    rotation: Some(45),
                }),
                audio: Some(plin_config::TableAudioOverride {
                    playfield_volume: Some(101),
                    backglass_volume: None,
                    haptic_volume: Some(255),
                }),
                pup: Some(plin_config::PupOverride {
                    option_dir: Some("../escape".to_string()),
                }),
                view: Some(plin_config::ViewOverride {
                    render_rotation: Some(123),
                }),
                compatibility: Some(CompatibilityFlags {
                    disable_b2s: Some(true),
                    ..CompatibilityFlags::default()
                }),
            },
        );
    }
    let issues = config.validate();
    let paths: Vec<&str> = issues.iter().map(|issue| issue.path.as_str()).collect();
    let table_base = "profiles.cabinet.tables[\"bad/key\"]";
    for suffix in [
        ".dmd.rect.width",
        ".dmd.rotation",
        ".audio.playfield_volume",
        ".audio.haptic_volume",
        ".pup.option_dir",
        ".view.render_rotation",
    ] {
        let expected = format!("{table_base}{suffix}");
        assert!(
            paths.contains(&expected.as_str()),
            "missing {expected} in {paths:?}"
        );
    }
    assert!(issues
        .iter()
        .any(|issue| { issue.path == table_base && issue.message.contains("invalid table id") }));

    // Absolute and backslash PUP paths are refused too.
    let mut config = Config::example();
    let table = config
        .profiles
        .get_mut("cabinet")
        .unwrap()
        .tables
        .get_mut("vps:1234")
        .unwrap();
    table.pup = Some(plin_config::PupOverride {
        option_dir: Some("/absolute/path".to_string()),
    });
    assert_issue(
        &config,
        "profiles.cabinet.tables[\"vps:1234\"].pup.option_dir",
    );
}

#[test]
fn duplicate_profile_match_sets_are_rejected() {
    let mut config = Config::example();
    let duplicate = config.profiles["cabinet"].clone();
    config.profiles.insert("copy".to_string(), duplicate);
    let issues = config.validate();
    assert!(
        issues.iter().any(|issue| {
            issue.path == "profiles.copy.match_displays" && issue.message.contains("cabinet")
        }),
        "{issues:?}"
    );
}

#[test]
fn minimal_profile_receives_section_defaults() {
    let fp = format!("edid:sha256:{}", "a".repeat(64));
    let toml = format!(
        r#"
schema = 1
[runtime]
id = "vpx-10.9.0-7328-plin.1"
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
    let profile = &config.profiles["handheld"];
    assert_eq!(profile.audio, AudioConfig::default());
    assert_eq!(profile.input.controller_profile, "standard-gamepad");
    assert!(!profile.input.use_steam_input);
    assert!(profile.input.nudge.is_none());
    assert!(!profile.dof.enabled);
    assert!(profile.dof.safety_all_off_on_exit);
    assert!(profile.dof.config_dir.is_none());

    let display = &profile.displays[0];
    assert_eq!(display.fullscreen, "borderless");
    assert_eq!(display.scale, 1.0);
    assert_eq!(display.os_rotation, "normal");
    assert_eq!(display.render_rotation, 0);
}

#[test]
fn optional_input_nudge_and_dof_parse_from_toml() {
    let fp = format!("edid:sha256:{}", "a".repeat(64));
    let toml = format!(
        r#"
schema = 1
[runtime]
id = "vpx"
adapter = "vpx109"
[preferences]
default_profile = "cabinet"
[profiles.cabinet]
match_displays = ["{fp}"]
[[profiles.cabinet.displays]]
id = "{fp}"
role = "playfield"
mode = {{ width = 1080, height = 1920, refresh = 120, depth = 32 }}
[profiles.cabinet.input]
controller_profile = "pinscape-pico-opd"
nudge = {{ sensor = "opd", cabinet_weight_kg = 90 }}
[profiles.cabinet.dof]
enabled = true
safety_all_off_on_exit = true
[profiles.cabinet.tables."vps:1234"]
dmd = {{ rect = {{ x = 200, y = 100, width = 624, height = 480 }}, rotation = 90 }}
"#
    );
    let config = Config::from_toml_str(&toml).unwrap();
    let profile = &config.profiles["cabinet"];
    let nudge = profile.input.nudge.as_ref().unwrap();
    assert_eq!(nudge.sensor, "opd");
    assert_eq!(nudge.cabinet_weight_kg, Some(90));
    assert!(profile.dof.enabled);
    let dmd = profile.tables["vps:1234"].dmd.as_ref().unwrap();
    assert_eq!(dmd.rotation, Some(90));
    assert_eq!(
        dmd.rect.unwrap(),
        Rect {
            x: 200,
            y: 100,
            width: 624,
            height: 480
        }
    );
}

#[test]
fn mutation_style_helper_paths_sort_deterministically() {
    let mut config = Config::example();
    config.schema = 2;
    let before = issue_paths(&config);
    let after = issue_paths(&config);
    assert_eq!(before, after);
    assert_eq!(before, vec!["schema"]);
}
