//! High-level display artifact selection by session kind.

use plin_config::EffectiveConfig;

use crate::error::DisplayError;
use crate::hyprland::generate_hyprland_rules;
use crate::kwin::generate_kwin_rules;
use crate::layout::active_role_displays;
use crate::session::SessionKind;
use crate::sway::generate_sway_rules;
use crate::x11::{generate_x11_layout_script, generate_x11_placement_notes};

/// Generated display/session artifacts for one resolved profile and session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayArtifacts {
    pub session: SessionKind,
    pub layout_script: Option<String>,
    pub compositor_rules: Option<String>,
    pub placement_notes: Option<String>,
}

/// Selects and generates artifacts appropriate for `session`.
///
/// * X11: RandR layout script plus EWMH/window placement notes.
/// * KWin: experimental `kwinrulesrc` include fragment (VG-2 gated).
/// * Hyprland: `windowrulev2` rules.
/// * Sway: `assign`/`for_window`/workspace rules.
/// * Gamescope/Gaming Mode: single display only; multi-display returns an
///   actionable error.
/// * Unknown/Normal GNOME Wayland: unsupported; returns an actionable error.
pub fn generate_display_artifacts(
    effective: &EffectiveConfig,
    session: SessionKind,
) -> Result<DisplayArtifacts, DisplayError> {
    match session {
        SessionKind::X11 => {
            let layout_script = generate_x11_layout_script(effective)?;
            let placement_notes = generate_x11_placement_notes(effective)?;
            Ok(DisplayArtifacts {
                session,
                layout_script: Some(layout_script),
                compositor_rules: None,
                placement_notes: Some(placement_notes),
            })
        }
        SessionKind::KWin => Ok(DisplayArtifacts {
            session,
            layout_script: None,
            compositor_rules: Some(generate_kwin_rules(effective)?),
            placement_notes: None,
        }),
        SessionKind::Hyprland => Ok(DisplayArtifacts {
            session,
            layout_script: None,
            compositor_rules: Some(generate_hyprland_rules(effective)?),
            placement_notes: None,
        }),
        SessionKind::Sway => Ok(DisplayArtifacts {
            session,
            layout_script: None,
            compositor_rules: Some(generate_sway_rules(effective)?),
            placement_notes: None,
        }),
        SessionKind::Gamescope => {
            let active = active_role_displays(effective)?;
            if active.len() > 1 {
                let roles = active
                    .iter()
                    .map(|(role, _)| role.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(DisplayError::GamescopeMultiDisplay {
                    active_roles: active.len(),
                    roles,
                });
            }
            Ok(DisplayArtifacts {
                session,
                layout_script: None,
                compositor_rules: None,
                placement_notes: Some(
                    "# Plin Gamescope/Gaming Mode single-display session\n\
                     # Single display supported: playfield only; no compositor placement rules generated.\n\
                     # Use Desktop Mode or X11 for multi-display cabinets.\n"
                        .to_string(),
                ),
            })
        }
        SessionKind::Unknown => Err(DisplayError::UnsupportedSession {
            session,
            hint: "unrecognized or unsupported compositor; supported sessions are X11, KWin Wayland, Hyprland, Sway, and single-display Gamescope (use X11 or Desktop Mode for GNOME/multi-display)",
        }),
    }
}
