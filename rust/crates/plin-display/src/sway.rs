//! Sway `assign`/`for_window` rule generation (Tier 2 best effort).

use plin_config::EffectiveConfig;
use plin_core::DisplayRole;

use crate::error::DisplayError;
use crate::layout::{plan_displays, PlacedDisplay};
use crate::titles::window_title;

fn is_windowed(item: &PlacedDisplay<'_>) -> Result<bool, DisplayError> {
    match item.display.fullscreen.as_str() {
        "windowed" => Ok(true),
        "borderless" | "exclusive" => Ok(false),
        other => Err(DisplayError::InvalidValue {
            field: format!("displays.{}.fullscreen", item.role),
            reason: format!("unsupported fullscreen mode `{other}`"),
        }),
    }
}

/// Generates deterministic Sway rules: one workspace per active role bound
/// to its output connector, title `assign` rules, focus rules (playfield
/// focused, auxiliaries `no_focus`), and floating/size/move rules for
/// windowed overlays such as the DMD/ScoreView.
pub fn generate_sway_rules(effective: &EffectiveConfig) -> Result<String, DisplayError> {
    let placed = plan_displays(effective, "Sway rules")?;
    let mut output = String::from(
        "# Plin generated Sway window rules for Visual Pinball (Wayland).\n\
         # Validate on the reference Sway setup (VG-2); Plin does not claim untested compositor support.\n",
    );

    output.push_str("\n# Outputs and workspaces\n");
    for item in &placed {
        output.push_str(&format!(
            "output {} position {} {}\n",
            item.connector, item.origin_x, item.origin_y
        ));
    }
    for (index, item) in placed.iter().enumerate() {
        output.push_str(&format!(
            "workspace {} output {}\n",
            index + 1,
            item.connector
        ));
    }

    output.push_str("\n# Window to workspace/output assignment\n");
    for (index, item) in placed.iter().enumerate() {
        let title = window_title(item.role).ok_or(DisplayError::MissingPlayfield)?;
        output.push_str(&format!("assign [title=\"^{title}$\"] {}\n", index + 1));
    }

    output.push_str("\n# Focus and windowed geometry\n");
    for item in &placed {
        let title = window_title(item.role).ok_or(DisplayError::MissingPlayfield)?;
        if item.role == DisplayRole::Playfield {
            output.push_str(&format!("for_window [title=\"^{title}$\"] focus\n"));
        } else {
            output.push_str(&format!("no_focus [title=\"^{title}$\"]\n"));
        }
        if is_windowed(item)? {
            let rect = item.window_rect();
            let (global_x, global_y) = item.global_window_origin()?;
            output.push_str(&format!(
                "for_window [title=\"^{title}$\"] floating enable, resize set {} px {} px, move position {} px {} px\n",
                rect.width, rect.height, global_x, global_y
            ));
        }
    }

    Ok(output)
}
