//! Deterministic display-session detection from environment variables.
//!
//! Detection never shells out and never mutates the process environment.
//! Callers that need testability inject a lookup function; the production
//! entry point reads the current process environment once.

use std::ffi::OsString;

/// Detected desktop session/compositor class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionKind {
    X11,
    KWin,
    Hyprland,
    Sway,
    Gamescope,
    Unknown,
}

impl SessionKind {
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
}

impl std::fmt::Display for SessionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Detects the session using the current process environment.
pub fn detect_session_from_env() -> SessionKind {
    detect_session(|key| std::env::var_os(key))
}

fn env_value<F>(lookup: &F, key: &str) -> Option<String>
where
    F: Fn(&str) -> Option<OsString>,
{
    lookup(key).and_then(|value| {
        let text = value.to_string_lossy().trim().to_string();
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    })
}

fn truthy(value: Option<String>) -> bool {
    let Some(value) = value else {
        return false;
    };
    !matches!(
        value.to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off" | "none"
    )
}

fn desktop_has(desktop: &str, token: &str) -> bool {
    desktop
        .split([':', ';', ','])
        .any(|entry| entry.trim().to_ascii_lowercase().contains(token))
}

/// Detects the session/compositor class from an injected environment lookup.
///
/// Rules are deterministic and evaluated in this order:
/// 1. Gamescope/Gaming Mode hints: `GAMESCOPE_WAYLAND_DISPLAY`, truthy
///    `GAMESCOPE`, `XDG_CURRENT_DESKTOP`/`XDG_SESSION_DESKTOP` containing
///    `gamescope`, a `WAYLAND_DISPLAY` starting with `gamescope`, or SteamOS +
///    Steam Deck + Wayland with no KDE/desktop desktop hint.
/// 2. Wayland sessions (`XDG_SESSION_TYPE=wayland`, or `WAYLAND_DISPLAY` when
///    the session type is not explicitly `x11`): Hyprland, Sway, or KDE
///    Plasma (`kde` or `plasma` in either `XDG_CURRENT_DESKTOP` or
///    `XDG_SESSION_DESKTOP`) map to `Hyprland`, `Sway`, or `KWin`; other
///    Wayland desktops (including GNOME) map to `Unknown`.
/// 3. X11 sessions (`XDG_SESSION_TYPE=x11` or `DISPLAY` without Wayland) map
///    to `X11`, including KDE Plasma X11 (which uses the RandR path).
/// 4. Everything else is `Unknown`.
pub fn detect_session<F>(lookup: F) -> SessionKind
where
    F: Fn(&str) -> Option<OsString>,
{
    let session_type =
        env_value(&lookup, "XDG_SESSION_TYPE").map(|value| value.to_ascii_lowercase());
    let current_desktop = env_value(&lookup, "XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let session_desktop = env_value(&lookup, "XDG_SESSION_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let wayland_display = env_value(&lookup, "WAYLAND_DISPLAY");
    let display = env_value(&lookup, "DISPLAY");
    let steam_os = truthy(env_value(&lookup, "STEAMOS")) || truthy(env_value(&lookup, "SteamOS"));
    let steam_deck = truthy(env_value(&lookup, "SteamDeck"));
    let gamescope = truthy(env_value(&lookup, "GAMESCOPE"));
    let gamescope_wayland = env_value(&lookup, "GAMESCOPE_WAYLAND_DISPLAY").is_some();

    let wayland_is_gamescope = wayland_display
        .as_deref()
        .is_some_and(|value| value.to_ascii_lowercase().starts_with("gamescope"));
    let desktop_is_gamescope =
        desktop_has(&current_desktop, "gamescope") || desktop_has(&session_desktop, "gamescope");
    let steam_deck_gaming_hint = steam_os
        && steam_deck
        && wayland_display.is_some()
        && current_desktop.is_empty()
        && session_desktop.is_empty();

    if gamescope_wayland
        || gamescope
        || wayland_is_gamescope
        || desktop_is_gamescope
        || steam_deck_gaming_hint
    {
        return SessionKind::Gamescope;
    }

    let session_is_x11 = session_type.as_deref() == Some("x11");
    let wayland_session = session_type.as_deref() == Some("wayland")
        || (!session_is_x11 && wayland_display.is_some());

    if wayland_session {
        let desktop_matches = |token: &str| {
            desktop_has(&current_desktop, token) || desktop_has(&session_desktop, token)
        };
        if desktop_matches("hyprland") {
            return SessionKind::Hyprland;
        }
        if desktop_matches("sway") {
            return SessionKind::Sway;
        }
        if desktop_matches("kde") || desktop_matches("plasma") {
            return SessionKind::KWin;
        }
        return SessionKind::Unknown;
    }

    if session_is_x11 || display.is_some() {
        return SessionKind::X11;
    }

    SessionKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn detect(pairs: &[(&str, &str)]) -> SessionKind {
        let map: HashMap<String, OsString> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), OsString::from(value)))
            .collect();
        detect_session(|key| map.get(key).cloned())
    }

    type EnvCase<'a> = (&'a str, Vec<(&'a str, &'a str)>, SessionKind);

    #[test]
    fn session_detection_table() {
        let cases: Vec<EnvCase<'_>> = vec![
            (
                "x11 display",
                vec![("XDG_SESSION_TYPE", "x11"), ("DISPLAY", ":0")],
                SessionKind::X11,
            ),
            (
                "plasma x11 stays x11",
                vec![
                    ("XDG_SESSION_TYPE", "x11"),
                    ("DISPLAY", ":0"),
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                ],
                SessionKind::X11,
            ),
            (
                "kwin wayland",
                vec![
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                ],
                SessionKind::KWin,
            ),
            (
                "kwin wayland session desktop plasma",
                vec![
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                    ("XDG_SESSION_DESKTOP", "plasma"),
                ],
                SessionKind::KWin,
            ),
            (
                "steamos desktop mode kde wayland",
                vec![
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                    ("STEAMOS", "1"),
                    ("SteamDeck", "1"),
                ],
                SessionKind::KWin,
            ),
            (
                "hyprland",
                vec![
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("WAYLAND_DISPLAY", "wayland-1"),
                    ("XDG_CURRENT_DESKTOP", "Hyprland"),
                ],
                SessionKind::Hyprland,
            ),
            (
                "sway",
                vec![
                    ("WAYLAND_DISPLAY", "wayland-1"),
                    ("XDG_CURRENT_DESKTOP", "sway"),
                ],
                SessionKind::Sway,
            ),
            (
                "gamescope desktop hint",
                vec![
                    ("XDG_CURRENT_DESKTOP", "gamescope"),
                    ("WAYLAND_DISPLAY", "gamescope-0"),
                    ("STEAMOS", "1"),
                ],
                SessionKind::Gamescope,
            ),
            (
                "gamescope env hint wins",
                vec![
                    ("GAMESCOPE_WAYLAND_DISPLAY", "gamescope-0"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                    ("XDG_CURRENT_DESKTOP", "KDE"),
                ],
                SessionKind::Gamescope,
            ),
            (
                "steam deck gaming mode hint",
                vec![
                    ("STEAMOS", "1"),
                    ("SteamDeck", "1"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                ],
                SessionKind::Gamescope,
            ),
            (
                "gnome wayland unknown",
                vec![
                    ("XDG_SESSION_TYPE", "wayland"),
                    ("WAYLAND_DISPLAY", "wayland-0"),
                    ("XDG_CURRENT_DESKTOP", "GNOME"),
                ],
                SessionKind::Unknown,
            ),
            ("empty environment", vec![], SessionKind::Unknown),
        ];

        for (name, vars, expected) in cases {
            assert_eq!(detect(&vars), expected, "{name}");
        }
    }

    #[test]
    fn display_without_session_type_is_x11() {
        assert_eq!(detect(&[("DISPLAY", ":1")]), SessionKind::X11);
    }

    #[test]
    fn non_utf8_and_blank_values_are_ignored() {
        let kind = detect_session(|key| {
            if key == "DISPLAY" {
                Some(OsString::from("   "))
            } else {
                None
            }
        });
        assert_eq!(kind, SessionKind::Unknown);
    }
}
