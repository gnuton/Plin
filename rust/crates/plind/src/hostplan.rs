//! Read-only allowlisted host integration plan generator.

use plin_config::{resolve_table, Config, LaunchOverrides};
use plin_core::{TableId, XdgPaths};
use plin_display::{generate_display_artifacts, SessionKind};
use serde::Serialize;

use crate::error::DaemonError;
use crate::supervisor::resolve_session_with_headless_fallback;

pub const HOST_PLAN_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct HostPlanAction {
    pub id: String,
    pub action: String,
    pub target_path: String,
    pub requires_root: bool,
    pub content: String,
    pub notes: Vec<String>,
    pub applied: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct HostPlanReport {
    pub schema: u32,
    pub read_only: bool,
    pub applied_changes: Vec<String>,
    pub profile: String,
    pub session: String,
    pub session_fallback: bool,
    pub controller_profile: String,
    pub dof_enabled: bool,
    pub actions: Vec<HostPlanAction>,
    pub notes: Vec<String>,
    pub host_helper_status: &'static str,
}

/// Builds an allowlisted host integration plan from the active profile without
/// writing any files or invoking privileged commands.
pub fn build_host_plan(
    config_path: &std::path::Path,
    profile_override: Option<&str>,
    session_override: Option<SessionKind>,
) -> Result<HostPlanReport, DaemonError> {
    let config = Config::load_strict(config_path).map_err(|error| DaemonError::InvalidInput {
        code: "invalid_config",
        message: format!(
            "failed to load configuration {}: {error}",
            config_path.display()
        ),
    })?;
    let profile_name = match profile_override {
        Some(name) => {
            if !config.profiles.contains_key(name) {
                let available: Vec<&str> = config.profiles.keys().map(String::as_str).collect();
                return Err(DaemonError::InvalidInput {
                    code: "unknown_profile",
                    message: format!(
                        "profile `{name}` is not defined in {}; available profiles: {}",
                        config_path.display(),
                        available.join(", ")
                    ),
                });
            }
            name.to_string()
        }
        None => config.preferences.default_profile.clone(),
    };
    if !config.profiles.contains_key(&profile_name) {
        return Err(DaemonError::InvalidInput {
            code: "unknown_profile",
            message: format!(
                "default profile `{profile_name}` is not defined in {}",
                config_path.display()
            ),
        });
    }
    let table_id = TableId::parse("org.plin.host-plan").expect("static table id is valid");
    let effective = resolve_table(
        &config,
        &profile_name,
        &table_id,
        &LaunchOverrides::default(),
    )?;
    let profile = config
        .profiles
        .get(&profile_name)
        .expect("validated profile exists");
    let (session, session_fallback) = resolve_session_with_headless_fallback(session_override)?;
    let display = generate_display_artifacts(&effective, session).map_err(|error| {
        DaemonError::InvalidInput {
            code: "display_plan_failed",
            message: format!("cannot generate display host plan for session `{session}`: {error}"),
        }
    })?;

    let paths = XdgPaths::from_env()?;
    let config_home = paths.config_home.clone();
    let data_home = paths.data_home.clone();
    let mut actions = Vec::new();
    let mut notes = Vec::new();

    // Tier 2 opt-in controller udev rules: specific VID/PID with uaccess only,
    // never blanket chmod/MODE=0666.
    let controller_profile = profile.input.controller_profile.clone();
    if controller_profile == "pinscape-pico-opd" || controller_profile.starts_with("pinscape-") {
        actions.push(HostPlanAction {
            id: "udev-pinscape-pico".to_string(),
            action: "install-udev-rule".to_string(),
            target_path: "/etc/udev/rules.d/70-plin-pinscape-pico.rules".to_string(),
            requires_root: true,
            content: "# Plin Tier 2 opt-in Pinscape Pico controller (VID 1209, PID eaeb)\n\
                      # Least-privilege uaccess rule only (no world-writable permissions).\n\
                      SUBSYSTEM==\"hidraw\", ATTRS{idVendor}==\"1209\", ATTRS{idProduct}==\"eaeb\", TAG+=\"uaccess\", ACTION!=\"remove\"\n\
                      SUBSYSTEM==\"usb\", ATTRS{idVendor}==\"1209\", ATTRS{idProduct}==\"eaeb\", TAG+=\"uaccess\", ACTION!=\"remove\"\n"
                .to_string(),
            notes: vec![
                "Tier 2 device hint; install only when the user explicitly enables this hardware.".to_string(),
                "SteamOS 3.6+ requires adding this path to /etc/atomic-update.conf.d for persistence (manual root step).".to_string(),
            ],
            applied: false,
        });
        notes.push(
            "Pinscape-class controller detected in profile: udev plan uses specific VID/PID and TAG+=\"uaccess\" with ACTION!=\"remove\" (systemd 258 safe)."
                .to_string(),
        );
    } else {
        notes.push(format!(
            "Controller profile `{controller_profile}` needs no custom udev rule in this plan; standard gamepads use existing input/uaccess rules."
        ));
    }
    if profile.dof.enabled {
        notes.push(
            "DOF is enabled in this profile: opt-in Tier 2 safety all-off on exit is configured; verify with hardware before enabling."
                .to_string(),
        );
    }

    // Display/session file(s).
    if let Some(script) = &display.layout_script {
        actions.push(HostPlanAction {
            id: "display-x11-layout".to_string(),
            action: "install-display-layout-script".to_string(),
            target_path: data_home
                .join("plin/host/x11-layout.sh")
                .to_string_lossy()
                .to_string(),
            requires_root: false,
            content: script.clone(),
            notes: vec![
                "X11 Tier 1 single-screen RandR layout script; apply before starting the frontend/VPX."
                    .to_string(),
                "Generated from the active profile; host helper installation is deferred.".to_string(),
            ],
            applied: false,
        });
    }
    if let Some(rules) = &display.compositor_rules {
        let (file_name, extra_note) = match session {
            SessionKind::KWin => (
                "plin/host/kwin-rules.conf",
                "Experimental KWin rules; multi-display support remains gated by VG-2 and requires 100% compositor scaling.",
            ),
            SessionKind::Hyprland => (
                "plin/host/hyprland-rules.conf",
                "Tier 2 best-effort Hyprland window rules include.",
            ),
            SessionKind::Sway => (
                "plin/host/sway-rules.conf",
                "Tier 2 best-effort Sway window rules include.",
            ),
            _ => ("plin/host/compositor-rules.conf", "Compositor rules include."),
        };
        actions.push(HostPlanAction {
            id: "display-compositor-rules".to_string(),
            action: "install-compositor-include".to_string(),
            target_path: data_home
                .join("plin")
                .join(file_name)
                .to_string_lossy()
                .to_string(),
            requires_root: false,
            content: rules.clone(),
            notes: vec![extra_note.to_string()],
            applied: false,
        });
    }
    if let Some(placement) = &display.placement_notes {
        actions.push(HostPlanAction {
            id: "display-placement-notes".to_string(),
            action: "install-display-notes".to_string(),
            target_path: data_home
                .join("plin/host/placement-notes.txt")
                .to_string_lossy()
                .to_string(),
            requires_root: false,
            content: placement.clone(),
            notes: vec!["Window placement notes for the selected session.".to_string()],
            applied: false,
        });
    }

    // User systemd unit (no root).
    let unit = "[Unit]\nDescription=Plin user daemon (plind)\nAfter=graphical-session.target\n\n\
                [Service]\nType=simple\nExecStart=plind --listen-port 0\nRestart=on-failure\n\n\
                [Install]\nWantedBy=default.target\n";
    actions.push(HostPlanAction {
        id: "systemd-user-unit".to_string(),
        action: "install-user-unit".to_string(),
        target_path: config_home
            .join("systemd/user/plind.service")
            .to_string_lossy()
            .to_string(),
        requires_root: false,
        content: unit.to_string(),
        notes: vec![
            "User-scope unit; enables with `systemctl --user daemon-reload && systemctl --user enable --now plind`."
                .to_string(),
            "Adjust ExecStart to the installed plind path in a packaged release.".to_string(),
        ],
        applied: false,
    });

    // Kiosk/autostart desktop file (user scope, draft pending packaging). Until
    // the frontend package exists, autostart uses the implemented loopback
    // daemon command rather than advertising unimplemented frontend flags.
    let session_label = session.as_str();
    let desktop = "[Desktop Entry]\n\
                    Type=Application\n\
                    Name=Plin Local Service (Kiosk Autostart Draft)\n\
                    Comment=Start the Plin loopback daemon for the setup/control UI; frontend launch integration is deferred\n\
                    Exec=plind --listen-port 0\n\
                    Terminal=false\n\
                    X-GNOME-Autostart-enabled=true\n";
    actions.push(HostPlanAction {
        id: "kiosk-autostart".to_string(),
        action: "install-kiosk-autostart".to_string(),
        target_path: config_home
            .join("autostart/plin-daemon.desktop")
            .to_string_lossy()
            .to_string(),
        requires_root: false,
        content: desktop.to_string(),
        notes: vec![
            format!("Kiosk/autostart draft for session `{session_label}` uses the implemented `plind --listen-port 0` command; actual frontend launch integration is deferred to the frontend step."),
            "Choose either the systemd user unit or this autostart entry to avoid starting two daemons; single-instance locking prevents duplicates."
                .to_string(),
            "No root daemon or persistent privileged service is required; host helper is deferred."
                .to_string(),
        ],
        applied: false,
    });

    if session_fallback {
        notes.push(
            "Session detection returned unknown (likely headless); the plan falls back to the Tier 1 X11 layout."
                .to_string(),
        );
    }
    notes.push(
        "Read-only plan: no files were written and no root/privileged commands were executed. The narrow optional host helper is deferred."
            .to_string(),
    );
    notes.push(
        "SteamOS immutable root: udev/system files require documented manual root steps or the optional native host helper; the Flatpak bundle never installs them."
            .to_string(),
    );

    Ok(HostPlanReport {
        schema: HOST_PLAN_SCHEMA,
        read_only: true,
        applied_changes: Vec::new(),
        profile: profile_name,
        session: session.as_str().to_string(),
        session_fallback,
        controller_profile,
        dof_enabled: profile.dof.enabled,
        actions,
        notes,
        host_helper_status: "deferred",
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use plin_config::ConfigStore;

    #[test]
    fn host_plan_is_read_only_and_uses_uaccess_for_tier2() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut config = Config::example();
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.input.controller_profile = "pinscape-pico-opd".to_string();
        ConfigStore::save_atomic(&config_path, &config).unwrap();
        let home_before = dir.path().join("unused");
        assert!(!home_before.exists());
        let report =
            build_host_plan(&config_path, Some("cabinet"), Some(SessionKind::X11)).unwrap();
        assert!(report.read_only);
        assert!(report.applied_changes.is_empty());
        let actions = &report.actions;
        let udev = actions
            .iter()
            .find(|action| action.id == "udev-pinscape-pico")
            .unwrap();
        assert!(udev.requires_root);
        assert!(udev.content.contains("TAG+=\"uaccess\""));
        assert!(udev.content.contains("ACTION!=\"remove\""));
        assert!(!udev.content.contains("0666"));
        assert!(!udev.content.to_lowercase().contains("chmod"));
        assert!(actions
            .iter()
            .any(|action| action.id == "systemd-user-unit"));
        let kiosk = actions
            .iter()
            .find(|action| action.id == "kiosk-autostart")
            .unwrap();
        assert!(kiosk
            .target_path
            .ends_with("/autostart/plin-daemon.desktop"));
        assert!(kiosk.content.contains("Exec=plind --listen-port 0"));
        assert!(!kiosk.content.contains("--interactive"));
        assert!(actions
            .iter()
            .any(|action| action.id == "display-x11-layout"));
        assert!(actions.iter().all(|action| !action.applied));
        assert!(actions
            .iter()
            .all(|action| action.target_path.starts_with('/')));
    }
}
