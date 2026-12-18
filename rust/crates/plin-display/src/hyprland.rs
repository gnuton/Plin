//! Hyprland `windowrulev2` rule generation (Tier 2 best effort).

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

/// Generates deterministic Hyprland `windowrulev2` rules assigning each VPX
/// role window to its configured output connector.
///
/// The DMD/ScoreView windowed overlay is floated and sized/moved using the
/// configured output-local rect; Hyprland's monitor-relative move semantics
/// must be validated under VG-2. Titles are fixed engine constants and
/// connectors are validated before interpolation.
pub fn generate_hyprland_rules(effective: &EffectiveConfig) -> Result<String, DisplayError> {
    let placed = plan_displays(effective, "Hyprland rules")?;
    let mut output = String::from(
        "# Plin generated Hyprland window rules for Visual Pinball (Wayland).\n\
         # Validate on the reference Hyprland setup (VG-2); Plin does not claim untested compositor support.\n\
         # Frame pacing: Hyprland requires `render { direct_scanout = false; commit_timing_enabled = false }`.\n",
    );

    for item in &placed {
        let role = item.role;
        let title = window_title(role).ok_or(DisplayError::MissingPlayfield)?;
        let matcher = format!("title:^({title})$");
        output.push_str(&format!(
            "windowrulev2 = monitor {}, {matcher}\n",
            item.connector
        ));
        if is_windowed(item)? {
            let rect = item.window_rect();
            output.push_str(&format!("windowrulev2 = float, {matcher}\n"));
            output.push_str(&format!(
                "windowrulev2 = move {} {}, {matcher}\n",
                rect.x, rect.y
            ));
            output.push_str(&format!(
                "windowrulev2 = size {} {}, {matcher}\n",
                rect.width, rect.height
            ));
        } else {
            output.push_str(&format!("windowrulev2 = fullscreen, {matcher}\n"));
        }
        if role == DisplayRole::Playfield {
            output.push_str(&format!("windowrulev2 = stayfocused, {matcher}\n"));
        } else {
            output.push_str(&format!("windowrulev2 = noinitialfocus, {matcher}\n"));
        }
    }

    Ok(output)
}
