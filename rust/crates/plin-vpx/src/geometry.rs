//! Geometry helpers for semantic display rectangles.
//!
//! `plin-config` stores output-local rectangles in physical pixels. VPX
//! 10.9's `PlayfieldWndX/Y`, `BackglassWndX/Y`, `ScoreViewWndX/Y`, and
//! `TopperWndX/Y` properties are documented as positions on the selected
//! display, so the INI generator emits the output-local rectangle unchanged.
//! Global X11 coordinates are only computed when the caller supplies an
//! explicit [`OutputOrigin`] for that output; the adapter never guesses a
//! monitor arrangement.

use plin_config::{DisplayConfig, Rect};

use crate::error::VpxError;

/// Explicit global origin of one output in the X11 virtual screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OutputOrigin {
    pub x: i32,
    pub y: i32,
}

impl OutputOrigin {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Returns the output-local window rectangle for a display.
///
/// When `rect` is absent, the full configured display mode at `(0, 0)` is
/// used so generated INI windows always have explicit dimensions.
pub fn output_local_rect(display: &DisplayConfig) -> Rect {
    display.rect.unwrap_or(Rect {
        x: 0,
        y: 0,
        width: display.mode.width,
        height: display.mode.height,
    })
}

/// Translates an output-local rectangle into global X11 coordinates using an
/// explicitly supplied output origin. Returns an error on overflow rather than
/// wrapping.
pub fn global_rect(rect: Rect, origin: OutputOrigin) -> Result<Rect, VpxError> {
    let Some(x) = rect.x.checked_add(origin.x) else {
        return Err(VpxError::GeometryOverflow {
            x: rect.x,
            y: rect.y,
            origin_x: origin.x,
            origin_y: origin.y,
        });
    };
    let Some(y) = rect.y.checked_add(origin.y) else {
        return Err(VpxError::GeometryOverflow {
            x: rect.x,
            y: rect.y,
            origin_x: origin.x,
            origin_y: origin.y,
        });
    };
    Ok(Rect {
        x,
        y,
        width: rect.width,
        height: rect.height,
    })
}

/// Convenience helper combining [`output_local_rect`] and [`global_rect`].
pub fn output_global_rect(display: &DisplayConfig, origin: OutputOrigin) -> Result<Rect, VpxError> {
    global_rect(output_local_rect(display), origin)
}
