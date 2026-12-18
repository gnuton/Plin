use std::env;
use std::path::Path;
use std::process::ExitCode;

use serde::Serialize;

use plin_core::version;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DetectReport {
    pub arch: String,
    pub display: Option<String>,
    pub os: String,
    pub plin_version: String,
    pub runtime_dir_present: bool,
    pub runtime_plin_dir_present: bool,
    pub rust_version: String,
    pub session_kind: String,
    pub target: String,
    pub wayland_display: Option<String>,
    pub xdg_runtime_dir: Option<String>,
    pub xdg_session_type: Option<String>,
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

pub fn detect_with<F, G>(lookup: F, path_is_dir: G) -> DetectReport
where
    F: Fn(&str) -> Option<String>,
    G: Fn(&Path) -> bool,
{
    let xdg_session_type = non_empty(lookup("XDG_SESSION_TYPE"));
    let wayland_display = non_empty(lookup("WAYLAND_DISPLAY"));
    let display = non_empty(lookup("DISPLAY"));
    let xdg_runtime_dir = non_empty(lookup("XDG_RUNTIME_DIR"));

    let runtime_path = xdg_runtime_dir
        .as_deref()
        .map(Path::new)
        .filter(|path| path.is_absolute());
    let runtime_dir_present = runtime_path.is_some_and(&path_is_dir);
    let runtime_plin_dir_present = runtime_path
        .map(|path| path.join("plin"))
        .as_deref()
        .is_some_and(&path_is_dir);

    let session_kind = match xdg_session_type.as_deref() {
        Some(session) => session.to_ascii_lowercase(),
        None if wayland_display.is_some() => "wayland".to_string(),
        None if display.is_some() => "x11".to_string(),
        None => "unknown".to_string(),
    };

    DetectReport {
        arch: env::consts::ARCH.to_string(),
        display,
        os: env::consts::OS.to_string(),
        plin_version: version().to_string(),
        runtime_dir_present,
        runtime_plin_dir_present,
        rust_version: env!("PLIN_BUILD_RUSTC_VERSION").to_string(),
        session_kind,
        target: env!("PLIN_BUILD_TARGET").to_string(),
        wayland_display,
        xdg_runtime_dir,
        xdg_session_type,
    }
}

fn format_optional(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("unset")
}

pub fn run(json: bool) -> ExitCode {
    let report = detect_with(|key| env::var(key).ok(), |path| path.is_dir());

    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(output) => println!("{output}"),
            Err(error) => {
                eprintln!("error: failed to encode JSON report: {error}");
                return ExitCode::from(1);
            }
        }
    } else {
        println!("arch: {}", report.arch);
        println!("display: {}", format_optional(&report.display));
        println!("os: {}", report.os);
        println!("plin_version: {}", report.plin_version);
        println!("runtime_dir_present: {}", report.runtime_dir_present);
        println!(
            "runtime_plin_dir_present: {}",
            report.runtime_plin_dir_present
        );
        println!("rust_version: {}", report.rust_version);
        println!("session_kind: {}", report.session_kind);
        println!("target: {}", report.target);
        println!(
            "wayland_display: {}",
            format_optional(&report.wayland_display)
        );
        println!(
            "xdg_runtime_dir: {}",
            format_optional(&report.xdg_runtime_dir)
        );
        println!(
            "xdg_session_type: {}",
            format_optional(&report.xdg_session_type)
        );
    }

    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn report_with(pairs: &[(&str, &str)], dirs: &[&str]) -> DetectReport {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        let dirs: Vec<String> = dirs.iter().map(|dir| (*dir).to_string()).collect();
        detect_with(
            |key| map.get(key).cloned(),
            |path| dirs.iter().any(|dir| Path::new(dir) == path),
        )
    }

    #[test]
    fn reports_x11_and_runtime_dir_presence() {
        let report = report_with(
            &[
                ("XDG_SESSION_TYPE", "X11"),
                ("DISPLAY", ":0"),
                ("XDG_RUNTIME_DIR", "/run/user/1000"),
            ],
            &["/run/user/1000", "/run/user/1000/plin"],
        );
        assert_eq!(report.session_kind, "x11");
        assert_eq!(report.display.as_deref(), Some(":0"));
        assert_eq!(report.wayland_display, None);
        assert!(report.runtime_dir_present);
        assert!(report.runtime_plin_dir_present);
        assert_eq!(report.xdg_runtime_dir.as_deref(), Some("/run/user/1000"));
    }

    #[test]
    fn infers_wayland_and_unknown_without_session_type() {
        let wayland = report_with(&[("WAYLAND_DISPLAY", "wayland-0")], &[]);
        assert_eq!(wayland.session_kind, "wayland");
        assert_eq!(wayland.wayland_display.as_deref(), Some("wayland-0"));

        let x11 = report_with(&[("DISPLAY", ":1")], &[]);
        assert_eq!(x11.session_kind, "x11");

        let unknown = report_with(&[], &[]);
        assert_eq!(unknown.session_kind, "unknown");
        assert!(!unknown.runtime_dir_present);
        assert!(!unknown.runtime_plin_dir_present);
    }

    #[test]
    fn relative_runtime_dir_is_not_counted_as_present() {
        let report = report_with(&[("XDG_RUNTIME_DIR", "relative")], &["relative"]);
        assert!(!report.runtime_dir_present);
        assert_eq!(report.xdg_runtime_dir.as_deref(), Some("relative"));
    }
}
