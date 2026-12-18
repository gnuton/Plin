//! Deterministic left-to-right display layout shared by artifact generators.

use plin_config::{DisplayConfig, EffectiveConfig, Rect};
use plin_core::DisplayRole;

use crate::error::DisplayError;
use crate::validate::validate_connector;

pub(crate) const ROLE_ORDER: [DisplayRole; 4] = [
    DisplayRole::Playfield,
    DisplayRole::Backglass,
    DisplayRole::Dmd,
    DisplayRole::Topper,
];

#[derive(Debug, Clone)]
pub(crate) struct PlacedDisplay<'a> {
    pub role: DisplayRole,
    pub display: &'a DisplayConfig,
    pub connector: String,
    pub origin_x: i32,
    pub origin_y: i32,
    pub rotated_width: u32,
    pub rotated_height: u32,
}

impl PlacedDisplay<'_> {
    pub(crate) fn window_rect(&self) -> Rect {
        self.display.rect.unwrap_or(Rect {
            x: 0,
            y: 0,
            width: self.display.mode.width,
            height: self.display.mode.height,
        })
    }

    pub(crate) fn global_window_origin(&self) -> Result<(i32, i32), DisplayError> {
        let rect = self.window_rect();
        let x = rect
            .x
            .checked_add(self.origin_x)
            .ok_or(DisplayError::GeometryOverflow { role: self.role })?;
        let y = rect
            .y
            .checked_add(self.origin_y)
            .ok_or(DisplayError::GeometryOverflow { role: self.role })?;
        Ok((x, y))
    }
}

/// Returns active role displays in canonical playfield/backglass/dmd/topper
/// order, rejecting duplicate active roles and missing playfield.
pub(crate) fn active_role_displays(
    effective: &EffectiveConfig,
) -> Result<Vec<(DisplayRole, &DisplayConfig)>, DisplayError> {
    let mut slots: [Option<&DisplayConfig>; 4] = [None; 4];
    for display in &effective.displays {
        let Some(index) = ROLE_ORDER.iter().position(|role| *role == display.role) else {
            continue;
        };
        if slots[index].is_some() {
            return Err(DisplayError::DuplicateRole { role: display.role });
        }
        slots[index] = Some(display);
    }

    if slots[0].is_none() {
        return Err(DisplayError::MissingPlayfield);
    }

    let mut result = Vec::new();
    for (index, slot) in slots.into_iter().enumerate() {
        if let Some(display) = slot {
            result.push((ROLE_ORDER[index], display));
        }
    }
    Ok(result)
}

/// Plans deterministic left-to-right output placement and validates required
/// connector hints for compositor/window-placement artifacts.
///
/// Outputs are ordered playfield, backglass, dmd, topper. Each output
/// occupies its OS-rotated bounding box (`left`/`right` swap width/height)
/// starting at x=0 on a single horizontal row.
pub(crate) fn plan_displays<'a>(
    effective: &'a EffectiveConfig,
    target: &'static str,
) -> Result<Vec<PlacedDisplay<'a>>, DisplayError> {
    let active = active_role_displays(effective)?;
    let mut placed = Vec::with_capacity(active.len());
    let mut cursor_x: i64 = 0;

    for (role, display) in active {
        let connector = validate_connector(role, target, display.connector_hint.as_deref())?;
        let rotated_width = if matches!(display.os_rotation.as_str(), "left" | "right") {
            display.mode.height
        } else {
            display.mode.width
        };
        let rotated_height = if matches!(display.os_rotation.as_str(), "left" | "right") {
            display.mode.width
        } else {
            display.mode.height
        };

        match display.os_rotation.as_str() {
            "normal" | "left" | "right" | "inverted" => {}
            other => {
                return Err(DisplayError::InvalidValue {
                    field: format!("displays.{role}.os_rotation"),
                    reason: format!(
                        "unsupported OS rotation `{other}`; expected normal, left, right, or inverted"
                    ),
                });
            }
        }

        let origin_x =
            i32::try_from(cursor_x).map_err(|_| DisplayError::GeometryOverflow { role })?;
        cursor_x = cursor_x
            .checked_add(i64::from(rotated_width))
            .ok_or(DisplayError::GeometryOverflow { role })?;

        placed.push(PlacedDisplay {
            role,
            display,
            connector,
            origin_x,
            origin_y: 0,
            rotated_width,
            rotated_height,
        });
    }

    Ok(placed)
}
