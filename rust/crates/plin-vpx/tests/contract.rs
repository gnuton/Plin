mod support;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::PathBuf;

use plin_config::Rect;
use plin_core::DisplayRole;
use plin_vpx::{
    global_rect, output_global_rect, output_local_rect, select_adapter, OutputOrigin, VpxAdapter,
    VpxCapabilities, VpxError, VpxSessionKind,
};

#[test]
fn adapter_selector_accepts_vpx109_and_explains_unknown() {
    let adapter = select_adapter("vpx109").unwrap();
    assert_eq!(adapter.id(), "vpx109");
    let capabilities = adapter.capabilities();
    assert_eq!(
        capabilities,
        VpxCapabilities {
            b2s: true,
            pup: true,
            dof: true,
            dmdutil: true,
            altsound: true,
            scoreview: true,
            topper: true,
        }
    );
    assert_eq!(VpxAdapter::select("vpx109").unwrap(), adapter);

    let error = select_adapter("vpx108").unwrap_err();
    let message = error.to_string();
    assert!(message.contains("vpx108"), "{message}");
    assert!(message.contains("vpx109"), "{message}");
    assert!(message.contains("runtime.adapter"), "{message}");
}

#[test]
fn geometry_maps_output_local_and_explicit_origins() {
    let config = support::cabinet_config(false);
    let effective = support::resolve(&config, "cabinet", "vps:9999");
    let dmd = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    assert_eq!(
        output_local_rect(dmd),
        Rect {
            x: 148,
            y: 64,
            width: 728,
            height: 640
        }
    );

    let playfield = effective
        .displays
        .iter()
        .find(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    assert_eq!(
        output_local_rect(playfield),
        Rect {
            x: 0,
            y: 0,
            width: 1080,
            height: 1920
        }
    );

    let local = output_local_rect(dmd);
    let global = global_rect(local, OutputOrigin::new(3000, 0)).unwrap();
    assert_eq!(
        global,
        Rect {
            x: 3148,
            y: 64,
            width: 728,
            height: 640
        }
    );
    let global_from_display = output_global_rect(dmd, OutputOrigin::new(1920, 1080)).unwrap();
    assert_eq!(
        global_from_display,
        Rect {
            x: 2068,
            y: 1144,
            width: 728,
            height: 640
        }
    );

    let overflow = global_rect(
        Rect {
            x: i32::MAX,
            y: 0,
            width: 1,
            height: 1,
        },
        OutputOrigin::new(1, 0),
    )
    .unwrap_err();
    assert!(matches!(overflow, VpxError::GeometryOverflow { .. }));
}

#[test]
fn runtime_ini_keeps_output_local_dmd_coordinates() {
    let config = support::cabinet_config(false);
    let effective = support::resolve(&config, "cabinet", "vps:9999");
    let ini = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap();
    assert!(ini.contains("ScoreViewWndX = 148\nScoreViewWndY = 64\n"));
    assert!(!ini.contains("3148"));
}

#[test]
fn launch_argv_preserves_spaces_and_non_ascii_paths() {
    let adapter = VpxAdapter::vpx109();
    let table = PathBuf::from("/home/tester/Tables/Medieval Madness – 日本語.vpx");
    let ini = PathBuf::from("/tmp/plin gen dir/VPinballX.ini");
    let table_ini = PathBuf::from("/tmp/plin gen dir/vps_1234.ini");
    let spec = adapter.build_launch_spec(&table, &ini, &table_ini, VpxSessionKind::X11);

    assert_eq!(spec.program, "VPinballX_BGFX");
    assert_eq!(
        spec.args,
        vec![
            OsString::from("-Play"),
            table.as_os_str().to_os_string(),
            OsString::from("-Ini"),
            ini.as_os_str().to_os_string(),
            OsString::from("-TableIni"),
            table_ini.as_os_str().to_os_string(),
        ]
    );
    assert_eq!(spec.args.len(), 6);
    assert!(spec.args[1].to_string_lossy().contains(' '));
    assert!(spec.args[1].to_string_lossy().contains('日'));
    assert_eq!(spec.ini, ini);
    assert_eq!(spec.table_ini, table_ini);
    assert!(spec.env.is_empty());
}

#[test]
fn frame_pacing_env_is_explicit_and_never_mutates_process_env() {
    let adapter = VpxAdapter::vpx109();
    let table = "/tables/table.vpx";
    let ini = "/gen/VPinballX.ini";
    let table_ini = "/gen/table.ini";

    let before_kwin = std::env::var_os("KWIN_DRM_NO_DIRECT_SCANOUT");
    let before_hypr = std::env::var_os("HYPRLAND_DIRECT_SCANOUT");

    let x11 = adapter.build_launch_spec(table, ini, table_ini, VpxSessionKind::X11);
    assert_eq!(x11.env, BTreeMap::new());

    let kwin = adapter.build_launch_spec(table, ini, table_ini, VpxSessionKind::KWin);
    assert_eq!(
        kwin.env,
        BTreeMap::from([
            ("KWIN_DRM_NO_DIRECT_SCANOUT".to_string(), "1".to_string()),
            (
                "KWIN_WAYLAND_SUPPORT_COMMIT_TIMING_V1".to_string(),
                "0".to_string()
            ),
        ])
    );

    let hyprland = adapter.build_launch_spec(table, ini, table_ini, VpxSessionKind::Hyprland);
    assert_eq!(
        hyprland.env,
        BTreeMap::from([
            ("HYPRLAND_DIRECT_SCANOUT".to_string(), "0".to_string()),
            (
                "HYPRLAND_COMMIT_TIMING_ENABLED".to_string(),
                "0".to_string()
            ),
        ])
    );

    for session in [
        VpxSessionKind::Sway,
        VpxSessionKind::Gamescope,
        VpxSessionKind::Unknown,
    ] {
        let spec = adapter.build_launch_spec(table, ini, table_ini, session);
        assert!(spec.env.is_empty(), "{session:?}");
        assert_eq!(spec.program, "VPinballX_BGFX");
    }

    assert_eq!(std::env::var_os("KWIN_DRM_NO_DIRECT_SCANOUT"), before_kwin);
    assert_eq!(std::env::var_os("HYPRLAND_DIRECT_SCANOUT"), before_hypr);
}

#[test]
fn audio_modes_sinks_and_volumes_map_to_10_9_keys() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    effective.audio.playfield_sink = "playfield-sink".to_string();
    effective.audio.backglass_sink = "backglass-sink".to_string();
    effective.audio.haptic_sink = "haptic-sink".to_string();
    effective.audio.volume.playfield = 91;
    effective.audio.volume.backglass = 82;
    effective.audio.volume.haptic = 73;

    for (mode, expected) in [
        ("stereo", 0),
        ("rear", 1),
        ("surround", 2),
        ("6ch", 4),
        ("ssf", 5),
        ("front_right", 6),
    ] {
        effective.audio.playfield_mode = mode.to_string();
        let ini = VpxAdapter::vpx109()
            .generate_runtime_ini(&effective)
            .unwrap();
        assert!(ini.contains("SoundDevice = playfield-sink\n"));
        assert!(ini.contains("SoundDeviceBG = backglass-sink\n"));
        assert!(ini.contains("SoundDeviceHaptic = haptic-sink\n"));
        assert!(ini.contains(&format!("Sound3D = {expected}\n")));
        assert!(ini.contains("Sound3DBackglass = 0\n"));
        assert!(ini.contains("Sound3DHaptic = 0\n"));
        assert!(ini.contains("MusicVolume = 82\n"));
        assert!(ini.contains("SoundVolume = 91\n"));
        assert!(ini.contains("HapticVolume = 73\n"));
    }
}

#[test]
fn compatibility_flags_and_dof_opt_in_drive_plugin_enables() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    effective.dof.enabled = true;
    effective.compatibility = plin_config::CompatibilityFlags {
        disable_b2s: Some(true),
        disable_pup: Some(true),
        disable_dof: Some(false),
        disable_altsound: Some(false),
        disable_flexdmd: Some(false),
        disable_serum: Some(false),
        disable_dmdutil: Some(false),
        disable_vni: Some(false),
    };
    let ini = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap();
    let plugin_enable = |section: &str| {
        let needle = format!("[{section}]\nEnable = ");
        let start = ini
            .find(&needle)
            .unwrap_or_else(|| panic!("missing {section}"));
        ini[start + needle.len()..]
            .chars()
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(plugin_enable("Plugin.B2S"), "0");
    assert_eq!(plugin_enable("Plugin.PUP"), "0");
    assert_eq!(plugin_enable("Plugin.DOF"), "1");
    assert_eq!(plugin_enable("Plugin.AltSound"), "1");
    assert_eq!(plugin_enable("Plugin.FlexDMD"), "1");
    assert_eq!(plugin_enable("Plugin.Serum"), "1");
    assert_eq!(plugin_enable("Plugin.DMDUtil"), "1");
    assert_eq!(plugin_enable("Plugin.VNI"), "1");

    effective.dof.enabled = false;
    let ini = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap();
    assert!(ini.contains("[Plugin.DOF]\nEnable = 0\n"));
}

#[test]
fn ini_injection_via_control_characters_is_rejected() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    let playfield_index = effective
        .displays
        .iter()
        .position(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    let original = effective.displays[playfield_index].connector_hint.clone();
    effective.displays[playfield_index].connector_hint =
        Some("DP-1\nPlayfieldFullScreen=0".to_string());
    let error = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));
    effective.displays[playfield_index].connector_hint = original;

    effective.audio.playfield_sink = "sink\r\n[Plugin.B2S]\nEnable=0".to_string();
    let error = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));

    let overrides = plin_config::TableOverrides {
        pup: Some(plin_config::PupOverride {
            option_dir: Some("PuP-Pack_Options/Option\n[Plugin.B2S]\nEnable=1".to_string()),
        }),
        ..plin_config::TableOverrides::default()
    };
    let error = VpxAdapter::vpx109()
        .generate_table_delta_ini(&effective, &overrides)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));
}

#[test]
fn flag_mapping_tables_match_documented_contract() {
    let config = support::cabinet_config(false);
    let adapter = VpxAdapter::vpx109();
    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    let playfield_idx = effective
        .displays
        .iter()
        .position(|display| display.role == DisplayRole::Playfield)
        .unwrap();
    let backglass_idx = effective
        .displays
        .iter()
        .position(|display| display.role == DisplayRole::Backglass)
        .unwrap();
    let dmd_idx = effective
        .displays
        .iter()
        .position(|display| display.role == DisplayRole::Dmd)
        .unwrap();

    // Fullscreen enum: windowed=0, borderless=1, exclusive falls back to
    // borderless=1 on the BGFX-only runtime.
    for (mode, expected) in [("windowed", 0), ("borderless", 1), ("exclusive", 1)] {
        effective.displays[playfield_idx].fullscreen = mode.to_string();
        let ini = adapter.generate_runtime_ini(&effective).unwrap();
        assert!(ini.contains(&format!("PlayfieldFullScreen = {expected}\n")));
    }
    effective.displays[playfield_idx].fullscreen = "borderless".to_string();

    // Output mode enum: disabled=0, floating=1, embedded=2; active role with
    // no explicit output_mode defaults to floating (1).
    for (mode, expected) in [
        (None, 1),
        (Some("disabled"), 0),
        (Some("floating"), 1),
        (Some("embedded"), 2),
    ] {
        effective.displays[backglass_idx].output_mode = mode.map(str::to_string);
        effective.displays[dmd_idx].output_mode = mode.map(str::to_string);
        let ini = adapter.generate_runtime_ini(&effective).unwrap();
        assert!(ini.contains(&format!("[Backglass]\nBackglassOutput = {expected}\n")));
        assert!(ini.contains(&format!("[ScoreView]\nScoreViewOutput = {expected}\n")));
    }

    // Ancillary rotation enum indices: 0/90/180/270 -> 0/1/2/3.
    for (degrees, expected) in [(0, 0), (90, 1), (180, 2), (270, 3)] {
        effective.displays[dmd_idx].render_rotation = degrees;
        let ini = adapter.generate_runtime_ini(&effective).unwrap();
        assert!(ini.contains(&format!("ScoreViewRotation = {expected}\n")));
    }
}

#[test]
fn invalid_semantic_values_are_rejected_defensively() {
    let config = support::cabinet_config(false);
    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    let dmd = effective
        .displays
        .iter_mut()
        .find(|display| display.role == DisplayRole::Dmd)
        .unwrap();
    dmd.render_rotation = 45;
    let error = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));

    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    effective.audio.playfield_mode = "quadraphonic".to_string();
    let error = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));

    let mut effective = support::resolve(&config, "cabinet", "vps:9999");
    effective.displays[0].fullscreen = "borderless-ish".to_string();
    let error = VpxAdapter::vpx109()
        .generate_runtime_ini(&effective)
        .unwrap_err();
    assert!(matches!(error, VpxError::InvalidIniValue { .. }));
}
