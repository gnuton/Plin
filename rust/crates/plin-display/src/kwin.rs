//! KWin `kwinrulesrc` include fragment generation (experimental, VG-2 gated).

use plin_config::EffectiveConfig;
use plin_core::DisplayRole;

use crate::error::DisplayError;
use crate::layout::{plan_displays, PlacedDisplay};
use crate::titles::window_title;

// Documented KWin rule key values (src/rules.h on KDE KWin):
// StringMatch: 0 Unimportant, 1 ExactMatch, 2 SubstringMatch, 3 RegExpMatch.
const TITLE_MATCH_EXACT: u8 = 1;
// SetRule/ForceRule: 0 Unused/Unset, 2 Force.
const RULE_FORCE: u8 = 2;

fn fullscreen_enabled(item: &PlacedDisplay<'_>) -> Result<bool, DisplayError> {
    match item.display.fullscreen.as_str() {
        "windowed" => Ok(false),
        "borderless" | "exclusive" => Ok(true),
        other => Err(DisplayError::InvalidValue {
            field: format!("displays.{}.fullscreen", item.role),
            reason: format!("unsupported fullscreen mode `{other}`"),
        }),
    }
}

fn layer_for(role: DisplayRole) -> &'static str {
    match role {
        DisplayRole::Dmd => "notification",
        DisplayRole::Playfield | DisplayRole::Backglass | DisplayRole::Topper => "above",
        DisplayRole::Unused => "normal",
    }
}

/// Generates KWin window rules for the configured VPX role windows.
///
/// The output is a KConfig-style `kwinrulesrc` fragment with a `[General]`
/// `rules=` list and one group per active role. Window titles use exact
/// matching (`titlematch=1`), geometry/layer/focus use Force rule values
/// (`*rule=2`). The `screen` rule is emitted for completeness, but KWin's
/// Force Screen rule is unreliable on Wayland; the header documents that VG-2
/// hardware validation is required before claiming KWin multi-display support.
pub fn generate_kwin_rules(effective: &EffectiveConfig) -> Result<String, DisplayError> {
    let placed = plan_displays(effective, "KWin window rules")?;
    let mut output = String::from(
        "# Plin generated KWin window rules - EXPERIMENTAL.\n\
         # Requires hardware validation under gate VG-2 on KWin Wayland before treating\n\
         # multi-display placement as supported. The Force Screen rule is unreliable on\n\
         # Wayland; validate these rules on the reference setup.\n",
    );

    let group_names: Vec<String> = placed
        .iter()
        .map(|item| format!("plin-{}", item.role.as_str()))
        .collect();
    output.push_str("\n[General]\nrules=");
    output.push_str(&group_names.join(","));
    output.push('\n');

    for (index, item) in placed.iter().enumerate() {
        let role = item.role;
        let title = window_title(role).ok_or(DisplayError::MissingPlayfield)?;
        let fullscreen = fullscreen_enabled(item)?;
        let (position_x, position_y, width, height) = if fullscreen {
            (
                item.origin_x,
                item.origin_y,
                item.rotated_width,
                item.rotated_height,
            )
        } else {
            let (x, y) = item.global_window_origin()?;
            let rect = item.window_rect();
            (x, y, rect.width, rect.height)
        };
        let accept_focus = role == DisplayRole::Playfield;

        output.push_str(&format!(
            "\n[plin-{role}]\n\
             Description=Plin: {title} ({role} on {connector})\n\
             title={title}\n\
             titlematch={TITLE_MATCH_EXACT}\n\
             screen={screen}\n\
             screenrule={RULE_FORCE}\n\
             position={position_x},{position_y}\n\
             positionrule={RULE_FORCE}\n\
             size={width},{height}\n\
             sizerule={RULE_FORCE}\n\
             fullscreen={fullscreen}\n\
             fullscreenrule={RULE_FORCE}\n\
             layer={layer}\n\
             layerrule={RULE_FORCE}\n\
             acceptfocus={accept_focus}\n\
             acceptfocusrule={RULE_FORCE}\n",
            role = role.as_str(),
            connector = item.connector,
            screen = index + 1,
            layer = layer_for(role),
        ));
    }

    Ok(output)
}
