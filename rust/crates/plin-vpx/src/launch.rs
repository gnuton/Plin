//! Launch argv and environment construction for VPX 10.9.
//!
//! Paths are passed as separate `OsString` argv entries; quoting is never
//! baked into arguments. Environment variables are returned in the launch
//! spec only — nothing here mutates the current process environment.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::capabilities::VpxAdapter;
use crate::keys::PROGRAM;

/// Session/compositor kind used to select frame-pacing environment hints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VpxSessionKind {
    X11,
    KWin,
    Hyprland,
    Sway,
    Gamescope,
    Unknown,
}

impl VpxSessionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X11 => "x11",
            Self::KWin => "kwin",
            Self::Hyprland => "hyprland",
            Self::Sway => "sway",
            Self::Gamescope => "gamescope",
            Self::Unknown => "unknown",
        }
    }

    /// Returns frame-pacing environment variables for the session.
    ///
    /// * KWin: `KWIN_DRM_NO_DIRECT_SCANOUT=1` and
    ///   `KWIN_WAYLAND_SUPPORT_COMMIT_TIMING_V1=0` (documented Mesa/KWin
    ///   half-refresh workaround; requires VG-2 validation).
    /// * Hyprland: Hyprland reads `render { direct_scanout = false;
    ///   commit_timing_enabled = false }` from its config rather than
    ///   process env. Plin exports `HYPRLAND_DIRECT_SCANOUT=0` and
    ///   `HYPRLAND_COMMIT_TIMING_ENABLED=0` as launch markers for the helper
    ///   and diagnostics; the generated Hyprland rules include the matching
    ///   warning. Verify in VG-2 before claiming support.
    /// * X11/Sway/Gamescope/Unknown: no frame-pacing env vars.
    pub fn frame_pacing_env(self) -> BTreeMap<String, String> {
        let mut env = BTreeMap::new();
        match self {
            Self::KWin => {
                env.insert("KWIN_DRM_NO_DIRECT_SCANOUT".to_string(), "1".to_string());
                env.insert(
                    "KWIN_WAYLAND_SUPPORT_COMMIT_TIMING_V1".to_string(),
                    "0".to_string(),
                );
            }
            Self::Hyprland => {
                env.insert("HYPRLAND_DIRECT_SCANOUT".to_string(), "0".to_string());
                env.insert(
                    "HYPRLAND_COMMIT_TIMING_ENABLED".to_string(),
                    "0".to_string(),
                );
            }
            Self::X11 | Self::Sway | Self::Gamescope | Self::Unknown => {}
        }
        env
    }
}

/// Fully resolved launch contract for `VPinballX_BGFX`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VpxLaunchSpec {
    pub program: String,
    pub args: Vec<OsString>,
    pub env: BTreeMap<String, String>,
    pub ini: PathBuf,
    pub table_ini: PathBuf,
}

impl VpxAdapter {
    /// Builds the launch argv, env, and generated file paths for a table.
    ///
    /// Args are exactly:
    /// `-Play <table> -Ini <ini> -TableIni <table_ini>`, each as a separate
    /// argv entry so spaces and non-ASCII paths are preserved.
    pub fn build_launch_spec(
        &self,
        table_path: impl AsRef<Path>,
        ini_path: impl AsRef<Path>,
        table_ini_path: impl AsRef<Path>,
        session: VpxSessionKind,
    ) -> VpxLaunchSpec {
        let table_path = table_path.as_ref();
        let ini_path = ini_path.as_ref();
        let table_ini_path = table_ini_path.as_ref();

        let args = vec![
            OsString::from("-Play"),
            table_path.as_os_str().to_os_string(),
            OsString::from("-Ini"),
            ini_path.as_os_str().to_os_string(),
            OsString::from("-TableIni"),
            table_ini_path.as_os_str().to_os_string(),
        ];

        VpxLaunchSpec {
            program: PROGRAM.to_string(),
            args,
            env: session.frame_pacing_env(),
            ini: ini_path.to_path_buf(),
            table_ini: table_ini_path.to_path_buf(),
        }
    }
}
