use plin_core::DisplayRole;

use crate::error::DisplayError;

/// Validates a connector/output identifier before it is interpolated into
/// generated shell or compositor config.
///
/// Connector names on Linux (xrandr, KWin, Sway, Hyprland) use letters,
/// digits, `.`, `_`, `:`, and `-` (for example `DP-1`, `HDMI-A-1`, `eDP-1`).
/// Control characters, whitespace, shell metacharacters, and leading
/// punctuation are rejected.
pub(crate) fn validate_connector(
    role: DisplayRole,
    target: &'static str,
    connector: Option<&str>,
) -> Result<String, DisplayError> {
    let Some(raw) = connector else {
        return Err(DisplayError::MissingConnector { role, target });
    };
    if raw.trim().is_empty() {
        return Err(DisplayError::MissingConnector { role, target });
    }
    if raw.len() > 64 {
        return Err(DisplayError::InvalidConnector {
            role,
            value: raw.to_string(),
            reason: "must be at most 64 bytes".to_string(),
        });
    }
    let mut bytes = raw.bytes();
    let Some(first) = bytes.next() else {
        return Err(DisplayError::MissingConnector { role, target });
    };
    if !first.is_ascii_alphanumeric() {
        return Err(DisplayError::InvalidConnector {
            role,
            value: raw.to_string(),
            reason: "must start with an ASCII letter or digit".to_string(),
        });
    }
    if !bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b':' | b'-'))
    {
        return Err(DisplayError::InvalidConnector {
            role,
            value: raw.to_string(),
            reason: "may contain only ASCII letters, digits, `.`, `_`, `:`, and `-` (no whitespace, quotes, or control characters)".to_string(),
        });
    }
    Ok(raw.to_string())
}

/// POSIX single-quote escaping for generated shell scripts.
pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
