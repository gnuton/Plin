mod support;

use plin_config::Config;
use plin_core::DisplayRole;
use plin_display::{
    detect_session, generate_display_artifacts, generate_hyprland_rules, generate_kwin_rules,
    generate_sway_rules, generate_x11_layout_script, generate_x11_placement_notes, window_title,
    DisplayError, SessionKind, WINDOW_TITLE_BACKGLASS, WINDOW_TITLE_PLAYFIELD,
    WINDOW_TITLE_SCOREVIEW, WINDOW_TITLE_TOPPER,
};
use std::collections::HashMap;
use std::ffi::OsString;

fn cabinet() -> plin_config::EffectiveConfig {
    let config = support::cabinet_config(false);
    support::resolve(&config, "cabinet", "vps:1")
}

fn deck() -> plin_config::EffectiveConfig {
    let config = support::deck_config();
    support::resolve(&config, "deck", "vps:deck")
}

#[test]
fn window_title_constants_match_engine_titles() {
    assert_eq!(WINDOW_TITLE_PLAYFIELD, "Visual Pinball Player");
    assert_eq!(WINDOW_TITLE_BACKGLASS, "Visual Pinball Backglass");
    assert_eq!(WINDOW_TITLE_SCOREVIEW, "Visual Pinball Score View");
    assert_eq!(WINDOW_TITLE_TOPPER, "Visual Pinball Topper");
    assert_eq!(
        window_title(DisplayRole::Playfield),
        Some("Visual Pinball Player")
    );
    assert_eq!(
        window_title(DisplayRole::Backglass),
        Some("Visual Pinball Backglass")
    );
    assert_eq!(
        window_title(DisplayRole::Dmd),
        Some("Visual Pinball Score View")
    );
    assert_eq!(
        window_title(DisplayRole::Topper),
        Some("Visual Pinball Topper")
    );
    assert_eq!(window_title(DisplayRole::Unused), None);
}

#[test]
fn golden_x11_cabinet_artifacts() {
    let effective = cabinet();
    let artifacts = generate_display_artifacts(&effective, SessionKind::X11).unwrap();
    assert_eq!(artifacts.session, SessionKind::X11);
    assert_eq!(
        artifacts.layout_script.as_deref(),
        Some(include_str!("fixtures/x11_cabinet_3display.sh"))
    );
    assert_eq!(
        artifacts.placement_notes.as_deref(),
        Some(include_str!("fixtures/x11_cabinet_placement_notes.txt"))
    );
    assert!(artifacts.compositor_rules.is_none());
    assert!(artifacts
        .placement_notes
        .as_deref()
        .unwrap()
        .contains("window=148,64,728x640"));
}

#[test]
fn golden_kwin_cabinet_artifacts() {
    let effective = cabinet();
    let artifacts = generate_display_artifacts(&effective, SessionKind::KWin).unwrap();
    let rules = artifacts.compositor_rules.as_deref().unwrap();
    assert_eq!(rules, include_str!("fixtures/kwin_cabinet_3display.conf"));
    assert!(artifacts.layout_script.is_none());
    assert!(artifacts.placement_notes.is_none());
    assert!(rules.starts_with("# Plin generated KWin window rules - EXPERIMENTAL."));
    assert!(rules.contains("VG-2"));
    assert!(rules.contains("title=Visual Pinball Player\ntitlematch=1\n"));
    assert!(rules.contains("layer=notification\nlayerrule=2\n"));
    assert!(rules.contains("acceptfocus=false\nacceptfocusrule=2\n"));
    // Parser-friendly: every non-comment, non-empty line is a section header or key=value.
    for line in rules.lines() {
        if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .unwrap_or_else(|| panic!("bad line {line:?}"));
        assert!(!key.is_empty() && !value.is_empty(), "bad line {line:?}");
    }
}

#[test]
fn golden_hyprland_cabinet_artifacts() {
    let effective = cabinet();
    let artifacts = generate_display_artifacts(&effective, SessionKind::Hyprland).unwrap();
    let rules = artifacts.compositor_rules.as_deref().unwrap();
    assert_eq!(
        rules,
        include_str!("fixtures/hyprland_cabinet_3display.conf")
    );
    assert!(artifacts.layout_script.is_none());
    assert!(rules.contains("windowrulev2 = monitor DP-2, title:^(Visual Pinball Score View)$"));
    assert!(rules.contains("windowrulev2 = float, title:^(Visual Pinball Score View)$"));
    assert!(rules.contains("windowrulev2 = stayfocused, title:^(Visual Pinball Player)$"));
    assert!(rules.contains("windowrulev2 = noinitialfocus, title:^(Visual Pinball Backglass)$"));
}

#[test]
fn golden_sway_cabinet_artifacts() {
    let effective = cabinet();
    let artifacts = generate_display_artifacts(&effective, SessionKind::Sway).unwrap();
    let rules = artifacts.compositor_rules.as_deref().unwrap();
    assert_eq!(rules, include_str!("fixtures/sway_cabinet_3display.conf"));
    assert!(artifacts.layout_script.is_none());
    assert!(rules.contains("assign [title=\"^Visual Pinball Player$\"] 1"));
    assert!(rules.contains("no_focus [title=\"^Visual Pinball Backglass$\"]"));
    assert!(rules.contains(
        "for_window [title=\"^Visual Pinball Score View$\"] floating enable, resize set 728 px 640 px, move position 3148 px 64 px"
    ));
}

#[test]
fn golden_x11_deck_single_display() {
    let effective = deck();
    let artifacts = generate_display_artifacts(&effective, SessionKind::X11).unwrap();
    assert_eq!(
        artifacts.layout_script.as_deref(),
        Some(include_str!("fixtures/x11_deck_single.sh"))
    );
    let script = artifacts.layout_script.as_deref().unwrap();
    assert_eq!(script.matches("--output '").count(), 1);
    assert!(script.contains("--primary"));
    let notes = artifacts.placement_notes.as_deref().unwrap();
    assert!(notes.contains("title=\"Visual Pinball Player\""));
    assert!(!notes.contains("Backglass"));
    assert!(!notes.contains("Score View"));
}

#[test]
fn single_display_compositor_rules_only_reference_playfield() {
    let effective = deck();
    let kwin = generate_kwin_rules(&effective).unwrap();
    assert!(kwin.contains("rules=plin-playfield\n"));
    assert!(kwin.contains("title=Visual Pinball Player\n"));
    assert!(!kwin.contains("Backglass"));
    assert!(!kwin.contains("Score View"));
    assert!(kwin.contains("screen=1\n"));

    let hyprland = generate_hyprland_rules(&effective).unwrap();
    assert!(hyprland.contains("monitor eDP-1, title:^(Visual Pinball Player)$"));
    assert!(!hyprland.contains("Backglass"));
    assert!(!hyprland.contains("Score View"));

    let sway = generate_sway_rules(&effective).unwrap();
    assert!(sway.contains("workspace 1 output eDP-1\n"));
    assert!(sway.contains("assign [title=\"^Visual Pinball Player$\"] 1\n"));
    assert!(sway.contains("for_window [title=\"^Visual Pinball Player$\"] focus\n"));
    assert!(!sway.contains("Backglass"));
}

#[test]
fn rotation_mapping_matches_xrandr_and_swaps_layout_width() {
    let config = support::deck_config();
    for (rotation, expected) in [
        ("normal", "normal"),
        ("left", "left"),
        ("right", "right"),
        ("inverted", "inverted"),
    ] {
        let mut effective = support::resolve(&config, "deck", "vps:deck");
        effective.displays[0].os_rotation = rotation.to_string();
        let script = generate_x11_layout_script(&effective).unwrap();
        assert!(
            script.contains(&format!("--rotate {expected} --pos 0x0 --primary\n")),
            "{rotation}: {script}"
        );
    }

    let mut cabinet_config = support::cabinet_config(false);
    cabinet_config.profiles.get_mut("cabinet").unwrap().displays[0].os_rotation =
        "left".to_string();
    let effective = support::resolve(&cabinet_config, "cabinet", "vps:1");
    let script = generate_x11_layout_script(&effective).unwrap();
    // 1080x1920 rotated left occupies 1920x1080, so backglass starts at x=1920.
    assert!(script
        .contains("--output 'DP-1' --mode 1080x1920 --rate 120 --rotate left --pos 0x0 --primary"));
    assert!(script
        .contains("--output 'HDMI-A-1' --mode 1920x1080 --rate 60 --rotate normal --pos 1920x0"));

    let kwin = generate_kwin_rules(&effective).unwrap();
    assert!(kwin.contains("position=0,0\npositionrule=2\nsize=1920,1080\n"));
    assert!(kwin.contains("position=1920,0\npositionrule=2\nsize=1920,1080\n"));

    for (rotation, expected_x) in [("right", 1920), ("inverted", 1080), ("normal", 1080)] {
        let mut cfg = support::cabinet_config(false);
        cfg.profiles.get_mut("cabinet").unwrap().displays[0].os_rotation = rotation.to_string();
        let effective = support::resolve(&cfg, "cabinet", "vps:1");
        let script = generate_x11_layout_script(&effective).unwrap();
        assert!(
            script.contains(&format!("--rotate {rotation} --pos 0x0 --primary")),
            "{script}"
        );
        assert!(
            script.contains(&format!("--pos {expected_x}x0")),
            "{rotation}: {script}"
        );
    }
}

#[test]
fn unsafe_or_missing_connectors_are_rejected() {
    let mut config = support::cabinet_config(false);
    let unsafe_values = [
        "",
        "   ",
        "DP-1\n--output X",
        "DP-1; rm -rf /",
        "DP-1 'quoted'",
        "-DP-1",
        "DP 1",
        "DP-1\"",
        "DP-1\\x",
    ];
    for value in unsafe_values {
        config.profiles.get_mut("cabinet").unwrap().displays[0].connector_hint =
            Some(value.to_string());
        let effective = support::resolve(&config, "cabinet", "vps:1");
        for name in ["x11", "kwin", "hyprland", "sway"] {
            let error = match name {
                "x11" => generate_x11_layout_script(&effective).unwrap_err(),
                "kwin" => generate_kwin_rules(&effective).unwrap_err(),
                "hyprland" => generate_hyprland_rules(&effective).unwrap_err(),
                "sway" => generate_sway_rules(&effective).unwrap_err(),
                _ => unreachable!(),
            };
            assert!(
                matches!(
                    error,
                    DisplayError::MissingConnector { .. } | DisplayError::InvalidConnector { .. }
                ),
                "{name} accepted connector {value:?}: {error:?}"
            );
        }
    }

    config.profiles.get_mut("cabinet").unwrap().displays[0].connector_hint = None;
    let effective = support::resolve(&config, "cabinet", "vps:1");
    let error = generate_x11_layout_script(&effective).unwrap_err();
    match error {
        DisplayError::MissingConnector { role, target } => {
            assert_eq!(role, DisplayRole::Playfield);
            assert_eq!(target, "X11 layout script");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let error = generate_x11_placement_notes(&effective).unwrap_err();
    assert!(matches!(error, DisplayError::MissingConnector { .. }));
    let error = generate_kwin_rules(&effective).unwrap_err();
    assert!(matches!(error, DisplayError::MissingConnector { .. }));
    let error = generate_hyprland_rules(&effective).unwrap_err();
    assert!(matches!(error, DisplayError::MissingConnector { .. }));
    let error = generate_sway_rules(&effective).unwrap_err();
    assert!(matches!(error, DisplayError::MissingConnector { .. }));
}

#[test]
fn invalid_display_values_are_rejected_defensively() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:1");
    effective.displays[0].fullscreen = "windowed\n[evil]".to_string();
    // X11 layout does not consume fullscreen mode; compositor generators must reject it.
    assert!(generate_x11_layout_script(&effective).is_ok());
    for name in ["kwin", "hyprland", "sway"] {
        let error = match name {
            "kwin" => generate_kwin_rules(&effective).unwrap_err(),
            "hyprland" => generate_hyprland_rules(&effective).unwrap_err(),
            "sway" => generate_sway_rules(&effective).unwrap_err(),
            _ => unreachable!(),
        };
        assert!(matches!(error, DisplayError::InvalidValue { .. }), "{name}");
    }

    let mut effective = support::resolve(&config, "cabinet", "vps:1");
    effective.displays[0].os_rotation = "sideways".to_string();
    let error = generate_x11_layout_script(&effective).unwrap_err();
    assert!(matches!(error, DisplayError::InvalidValue { .. }));
}

#[test]
fn topper_is_included_in_every_compositor_rule_set() {
    let config = support::cabinet_config(true);
    let effective = support::resolve(&config, "cabinet", "vps:1");
    let x11 = generate_x11_layout_script(&effective).unwrap();
    assert!(x11.contains("--output 'DP-3' --mode 800x480 --rate 60 --rotate normal --pos 4024x0"));
    let kwin = generate_kwin_rules(&effective).unwrap();
    assert!(kwin.contains("rules=plin-playfield,plin-backglass,plin-dmd,plin-topper\n"));
    assert!(kwin.contains("[plin-topper]"));
    assert!(kwin.contains("title=Visual Pinball Topper\n"));
    assert!(kwin.contains("screen=4\n"));
    assert!(kwin.contains("position=4024,0\n"));
    let hyprland = generate_hyprland_rules(&effective).unwrap();
    assert!(hyprland.contains("monitor DP-3, title:^(Visual Pinball Topper)$"));
    let sway = generate_sway_rules(&effective).unwrap();
    assert!(sway.contains("workspace 4 output DP-3\n"));
    assert!(sway.contains("assign [title=\"^Visual Pinball Topper$\"] 4\n"));
}

#[test]
fn gamescope_single_display_and_multi_display_policy() {
    let deck = deck();
    let artifacts = generate_display_artifacts(&deck, SessionKind::Gamescope).unwrap();
    assert!(artifacts.layout_script.is_none());
    assert!(artifacts.compositor_rules.is_none());
    assert!(artifacts
        .placement_notes
        .as_deref()
        .unwrap()
        .contains("Single display supported"));

    let cabinet = cabinet();
    let error = generate_display_artifacts(&cabinet, SessionKind::Gamescope).unwrap_err();
    match error {
        DisplayError::GamescopeMultiDisplay {
            active_roles,
            roles,
        } => {
            assert_eq!(active_roles, 3);
            assert_eq!(roles, "playfield, backglass, dmd");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(generate_display_artifacts(&cabinet, SessionKind::Unknown).is_err());
    match generate_display_artifacts(&cabinet, SessionKind::Unknown).unwrap_err() {
        DisplayError::UnsupportedSession { session, .. } => {
            assert_eq!(session, SessionKind::Unknown);
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn missing_or_duplicate_playfield_roles_are_actionable() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:1");
    effective
        .displays
        .retain(|display| display.role != DisplayRole::Playfield);
    for session in [
        SessionKind::X11,
        SessionKind::KWin,
        SessionKind::Hyprland,
        SessionKind::Sway,
        SessionKind::Gamescope,
    ] {
        let error = generate_display_artifacts(&effective, session).unwrap_err();
        assert!(
            matches!(error, DisplayError::MissingPlayfield),
            "{session:?}"
        );
    }

    let mut duplicate = support::resolve(&config, "cabinet", "vps:1");
    let playfield = duplicate
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .unwrap()
        .clone();
    duplicate.displays.push(playfield);
    let error = generate_display_artifacts(&duplicate, SessionKind::X11).unwrap_err();
    assert!(matches!(
        error,
        DisplayError::DuplicateRole {
            role: DisplayRole::Playfield
        }
    ));
}

#[test]
fn session_detection_applies_deterministic_precedence() {
    let detect = |pairs: &[(&str, &str)]| {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), OsString::from(value)))
            .collect();
        detect_session(|key| map.get(key).cloned())
    };
    assert_eq!(
        detect(&[("DISPLAY", ":0"), ("XDG_SESSION_TYPE", "x11")]),
        SessionKind::X11
    );
    assert_eq!(
        detect(&[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "KDE"),
        ]),
        SessionKind::KWin
    );
    assert_eq!(
        detect(&[
            ("WAYLAND_DISPLAY", "wayland-0"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_SESSION_DESKTOP", "plasma"),
        ]),
        SessionKind::KWin
    );
    assert_eq!(
        detect(&[
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("XDG_CURRENT_DESKTOP", "Hyprland"),
        ]),
        SessionKind::Hyprland
    );
    assert_eq!(
        detect(&[
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("XDG_CURRENT_DESKTOP", "sway"),
        ]),
        SessionKind::Sway
    );
    assert_eq!(
        detect(&[
            ("XDG_CURRENT_DESKTOP", "gamescope"),
            ("WAYLAND_DISPLAY", "gamescope-0"),
        ]),
        SessionKind::Gamescope
    );
    assert_eq!(
        detect(&[
            ("XDG_CURRENT_DESKTOP", "GNOME"),
            ("WAYLAND_DISPLAY", "wayland-0"),
        ]),
        SessionKind::Unknown
    );
}

#[test]
fn config_validation_fixture_builder_is_valid() {
    let config: Config = support::cabinet_config(false);
    assert!(config.validate().is_empty());
}
