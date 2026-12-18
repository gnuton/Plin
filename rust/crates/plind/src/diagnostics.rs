//! Redacted diagnostics export and summary metadata.

use std::fs;
use std::path::{Path, PathBuf};

use plin_config::{Config, ConfigStore};
use plin_core::XdgPaths;
use plin_display::{detect_session_from_env, SessionKind};
use plin_open_tables::FeedStore;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::archive::{write_tar_gz, ArchiveEntry};
use crate::error::DaemonError;
use crate::redact::{redact_json_value, RedactionContext};
use crate::util::{
    encode_hex, ensure_output_parent, ensure_parent_not_symlink, ensure_private_dir,
    ensure_regular_file_or_absent, now_rfc3339, write_file_atomic,
};

pub const DIAGNOSTICS_SCHEMA: u32 = 1;
const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_LOG_LINES: usize = 400;
const MAX_LOG_FILES: usize = 24;

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsExport {
    pub schema: u32,
    pub path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
    pub created_at: String,
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LogSummary {
    pub name: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticsSummary {
    pub schema: u32,
    pub plin_version: String,
    pub config_path: Option<PathBuf>,
    pub config_exists: bool,
    pub config_valid: bool,
    pub config_error: Option<String>,
    pub data_dir: PathBuf,
    pub logs: Vec<LogSummary>,
    pub exports_dir: PathBuf,
    pub exports_count: usize,
    pub latest_export: Option<String>,
    pub feed_enabled: bool,
    pub feed_installed_count: usize,
    pub launch_history_count: usize,
    pub redaction: bool,
}

#[derive(Debug, Clone)]
pub struct DiagnosticsContext {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub session: Option<SessionKind>,
    pub extra_secrets: Vec<String>,
}

fn build_redaction(context: &DiagnosticsContext) -> RedactionContext {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut redaction = RedactionContext::for_paths(
        home.as_deref(),
        Some(&context.config_path),
        Some(&context.data_dir),
        &context.extra_secrets,
    );
    // Also redact common runtime and export locations when discoverable.
    if let Ok(paths) = XdgPaths::from_env() {
        redaction.add_path(&paths.config_dir(), "$CONFIG_DIR");
        redaction.add_path(&paths.data_dir(), "$DATA_DIR");
        if let Some(runtime) = paths.runtime_plin_dir() {
            redaction.add_path(&runtime, "$RUNTIME_DIR");
        }
    }
    redaction
}

fn json_bytes(value: &Value) -> Result<Vec<u8>, DaemonError> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn render_config(path: &Path, redaction: &RedactionContext) -> String {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {
            return format!(
                "# Plin configuration not found at {}\n",
                redaction.redact(&path.display().to_string())
            );
        }
        Err(source) => {
            return format!(
                "# Configuration metadata unavailable: {}\n",
                redaction.redact(&source.to_string())
            );
        }
    };
    if metadata.file_type().is_symlink() {
        return "# Configuration path is a symlink; refused and omitted.\n".to_string();
    }
    if !metadata.file_type().is_file() {
        return "# Configuration path is not a regular file; omitted.\n".to_string();
    }
    match ConfigStore::load_with_recovery(path) {
        Ok(loaded) => {
            let mut output = String::new();
            if let Some(warning) = &loaded.recovery_warning {
                output.push_str("# warning: ");
                output.push_str(&redaction.redact(warning));
                output.push('\n');
            }
            match loaded.config.to_toml_string() {
                Ok(toml) => {
                    output.push_str(&toml);
                    redaction.redact(&output)
                }
                Err(error) => format!(
                    "# Configuration could not be serialized: {}\n",
                    redaction.redact(&error.to_string())
                ),
            }
        }
        Err(error) => format!(
            "# Configuration could not be loaded ({}): {}\n",
            error.kind(),
            redaction.redact(&error.to_string())
        ),
    }
}

fn render_launch_history(
    data_dir: &Path,
    redaction: &RedactionContext,
) -> Result<Vec<u8>, DaemonError> {
    let path = data_dir.join("logs").join("launch-history.jsonl");
    let mut reports: Vec<Value> = Vec::new();
    match fs::symlink_metadata(&path) {
        Ok(metadata) => {
            if metadata.file_type().is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() <= MAX_LOG_FILE_BYTES
            {
                if let Ok(bytes) = crate::util::read_file_strict(&path) {
                    for line in String::from_utf8_lossy(&bytes).lines() {
                        if let Ok(mut value) = serde_json::from_str::<Value>(line) {
                            redact_json_value(&mut value, redaction);
                            reports.push(value);
                        }
                    }
                }
            }
        }
        Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(DaemonError::io(&path, source)),
    }
    if reports.len() > 50 {
        reports.drain(0..reports.len() - 50);
    }
    json_bytes(&json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "reports": reports,
    }))
}

fn render_feed_status(
    data_dir: &Path,
    redaction: &RedactionContext,
) -> Result<Vec<u8>, DaemonError> {
    let store = FeedStore::new(data_dir);
    let value = match store.status() {
        Ok(status) => serde_json::to_value(status)?,
        Err(error) => json!({
            "error": {
                "kind": error.kind(),
                "message": redaction.redact(&error.to_string()),
            }
        }),
    };
    let mut value = value;
    redact_json_value(&mut value, redaction);
    json_bytes(&value)
}

fn is_log_filename(name: &str) -> bool {
    if name.starts_with('.') || !crate::util::is_safe_archive_name(name) {
        return false;
    }
    if !name.contains(".log") {
        return false;
    }
    name.ends_with(".log")
        || name.rsplit_once(".log.").is_some_and(|(_, suffix)| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn collect_logs(data_dir: &Path, redaction: &RedactionContext) -> Vec<ArchiveEntry> {
    let logs_dir = data_dir.join("logs");
    let metadata = match fs::symlink_metadata(&logs_dir) {
        Ok(metadata) => metadata,
        Err(_) => return Vec::new(),
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return Vec::new();
    }
    let entries = match fs::read_dir(&logs_dir) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut files: Vec<(String, PathBuf, u64)> = Vec::new();
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !is_log_filename(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(file_meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if file_meta.file_type().is_symlink() || !file_meta.file_type().is_file() {
            continue;
        }
        files.push((name, path, file_meta.len()));
    }
    files.sort_by(|left, right| left.0.cmp(&right.0));
    if files.len() > MAX_LOG_FILES {
        files.drain(0..files.len() - MAX_LOG_FILES);
    }
    let mut output = Vec::new();
    for (name, path, size) in files {
        if size > MAX_LOG_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = crate::util::read_file_strict(&path) else {
            continue;
        };
        let text = String::from_utf8_lossy(&bytes);
        let redacted_text = redaction.redact(&text);
        let mut lines: Vec<String> = redacted_text.lines().map(str::to_string).collect();
        if lines.len() > MAX_LOG_LINES {
            lines.drain(0..lines.len() - MAX_LOG_LINES);
        }
        let mut content = lines.join("\n");
        if !content.is_empty() {
            content.push('\n');
        }
        output.push(ArchiveEntry {
            name: format!("logs/{name}"),
            data: content.into_bytes(),
        });
    }
    output
}

fn env_text(key: &str, redaction: &RedactionContext) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(|value| redaction.redact(&value))
}

fn active_profile(config_path: &Path) -> Option<(String, plin_config::ProfileConfig)> {
    let config = Config::load_strict(config_path).ok()?;
    let name = config.preferences.default_profile.clone();
    let profile = config.profiles.get(&name).cloned()?;
    Some((name, profile))
}

fn render_system(
    session: Option<SessionKind>,
    config_path: &Path,
    redaction: &RedactionContext,
) -> Result<Vec<u8>, DaemonError> {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let session_source = if session.is_some() {
        "override"
    } else {
        "detected"
    };
    let session_kind = session.unwrap_or_else(detect_session_from_env);
    let display = env_text("DISPLAY", redaction);
    let wayland_display = env_text("WAYLAND_DISPLAY", redaction);
    let xdg_session_type = env_text("XDG_SESSION_TYPE", redaction);
    let desktop = env_text("XDG_CURRENT_DESKTOP", redaction);
    let session_value = json!({
        "kind": session_kind.as_str(),
        "source": session_source,
        "display": display,
        "wayland_display": wayland_display,
        "xdg_session_type": xdg_session_type,
        "desktop": desktop,
        "display_env_present": display.is_some(),
        "wayland_display_env_present": wayland_display.is_some(),
        "xdg_session_type_present": xdg_session_type.is_some(),
    });

    let profile_info = active_profile(config_path);
    let (display_source, display_profile, displays_value, audio_value, input_value, placeholder) =
        match &profile_info {
            Some((profile_name, profile)) => {
                let displays: Vec<Value> = profile
                    .displays
                    .iter()
                    .map(|display| {
                        json!({
                            "id": display.id,
                            "role": display.role,
                            "connector_hint": display.connector_hint,
                            "mode": {
                                "width": display.mode.width,
                                "height": display.mode.height,
                                "refresh": display.mode.refresh,
                                "depth": display.mode.depth,
                            },
                            "fullscreen": display.fullscreen,
                            "output_mode": display.output_mode,
                            "rect": display.rect,
                            "scale": display.scale,
                            "os_rotation": display.os_rotation,
                            "render_rotation": display.render_rotation,
                        })
                    })
                    .collect();
                let audio = json!({
                    "source": "profile",
                    "profile": profile_name,
                    "playfield_sink": profile.audio.playfield_sink,
                    "backglass_sink": profile.audio.backglass_sink,
                    "playfield_mode": profile.audio.playfield_mode,
                    "haptic_sink": profile.audio.haptic_sink,
                    "volume": {
                        "playfield": profile.audio.volume.playfield,
                        "backglass": profile.audio.volume.backglass,
                        "haptic": profile.audio.volume.haptic,
                    },
                });
                let input = json!({
                    "source": "profile",
                    "profile": profile_name,
                    "controller_profile": profile.input.controller_profile,
                    "use_steam_input": profile.input.use_steam_input,
                    "nudge_sensor": profile.input.nudge.as_ref().map(|nudge| nudge.sensor.clone()),
                    "nudge_cabinet_weight_kg": profile
                        .input
                        .nudge
                        .as_ref()
                        .and_then(|nudge| nudge.cabinet_weight_kg),
                });
                (
                    "profile",
                    Some(profile_name.clone()),
                    Value::Array(displays),
                    audio,
                    input,
                    false,
                )
            }
            None => {
                let displays = json!([{
                    "role": "unknown",
                    "connector_hint": null,
                    "mode": {
                        "width": null,
                        "height": null,
                        "refresh": null,
                        "depth": null,
                    },
                    "fullscreen": null,
                    "output_mode": null,
                    "scale": null,
                    "os_rotation": null,
                    "render_rotation": null,
                    "placeholder": true,
                }]);
                let audio = json!({
                    "source": "probe_placeholder",
                    "profile": null,
                    "playfield_sink": null,
                    "backglass_sink": null,
                    "playfield_mode": null,
                    "haptic_sink": null,
                    "volume": {
                        "playfield": null,
                        "backglass": null,
                        "haptic": null,
                    },
                    "placeholder": true,
                });
                let input = json!({
                    "source": "probe_placeholder",
                    "profile": null,
                    "controller_profile": null,
                    "use_steam_input": null,
                    "nudge_sensor": null,
                    "nudge_cabinet_weight_kg": null,
                    "placeholder": true,
                });
                ("probe_placeholder", None, displays, audio, input, true)
            }
        };

    let hardware = json!({
        "session": session_value.clone(),
        "displays": displays_value.clone(),
        "audio": audio_value.clone(),
        "input": input_value.clone(),
        "source": display_source,
        "profile": display_profile,
        "placeholder": placeholder,
    });
    let mut value = json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "plin_version": plin_core::version(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "kernel_release": kernel,
        "session_kind": session_kind.as_str(),
        "session": session_value,
        "display_env_present": display.is_some(),
        "wayland_display_env_present": wayland_display.is_some(),
        "xdg_session_type_present": xdg_session_type.is_some(),
        "display_source": display_source,
        "display_profile": display_profile,
        "hardware_probe_placeholder": placeholder,
        "displays": displays_value,
        "audio": audio_value,
        "input": input_value,
        "hardware": hardware,
        "note": if placeholder {
            "No valid active profile was found; hardware sections contain explicit probe placeholders."
        } else {
            "Display/audio/input summary is derived from the active configuration profile."
        },
    });
    redact_json_value(&mut value, redaction);
    json_bytes(&value)
}

/// Creates the redacted diagnostics archive. Defaults to
/// `<data_dir>/exports/plin-diagnostics-<timestamp>.tar.gz`.
pub fn export_diagnostics(
    context: &DiagnosticsContext,
    output: Option<&Path>,
) -> Result<DiagnosticsExport, DaemonError> {
    let redaction = build_redaction(context);
    let created_at = now_rfc3339();
    let entries_list = vec![
        "config.redacted.toml",
        "feed-status.json",
        "launch-history.json",
        "manifest.json",
        "system.json",
        "versions.json",
    ];
    let mut entries: Vec<ArchiveEntry> = Vec::new();

    let versions = json_bytes(&json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "plin_version": plin_core::version(),
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "diagnostics_schema": DIAGNOSTICS_SCHEMA,
        "redaction": "tokens, headers, query secrets, home paths, configured paths, serials, emails, private keys",
    }))?;
    entries.push(ArchiveEntry {
        name: "versions.json".to_string(),
        data: versions,
    });
    entries.push(ArchiveEntry {
        name: "system.json".to_string(),
        data: render_system(context.session, &context.config_path, &redaction)?,
    });
    entries.push(ArchiveEntry {
        name: "config.redacted.toml".to_string(),
        data: render_config(&context.config_path, &redaction).into_bytes(),
    });
    entries.push(ArchiveEntry {
        name: "launch-history.json".to_string(),
        data: render_launch_history(&context.data_dir, &redaction)?,
    });
    entries.push(ArchiveEntry {
        name: "feed-status.json".to_string(),
        data: render_feed_status(&context.data_dir, &redaction)?,
    });
    entries.extend(collect_logs(&context.data_dir, &redaction));

    let mut contents = Vec::new();
    for entry in &entries {
        contents.push(json!({
            "path": entry.name,
            "size_bytes": entry.data.len() as u64,
            "sha256": encode_hex(&Sha256::digest(&entry.data)),
        }));
    }
    contents.sort_by(|left, right| {
        left["path"]
            .as_str()
            .unwrap_or("")
            .cmp(right["path"].as_str().unwrap_or(""))
    });
    let manifest = json_bytes(&json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "created_at": created_at,
        "plin_version": plin_core::version(),
        "planned_entries": entries_list,
        "contents": contents,
        "redacted": true,
    }))?;
    entries.push(ArchiveEntry {
        name: "manifest.json".to_string(),
        data: manifest,
    });

    let archive_bytes = write_tar_gz(&entries)?;
    let sha256 = encode_hex(&Sha256::digest(&archive_bytes));
    let destination = match output {
        Some(path) => path.to_path_buf(),
        None => {
            let exports_dir = context.data_dir.join("exports");
            ensure_private_dir(&exports_dir)?;
            let stamp = created_at.replace(':', "");
            exports_dir.join(format!("plin-diagnostics-{stamp}.tar.gz"))
        }
    };
    ensure_output_parent(&destination)?;
    ensure_parent_not_symlink(&destination)?;
    ensure_regular_file_or_absent(&destination)?;
    write_file_atomic(&destination, &archive_bytes, 0o600)?;

    let mut names: Vec<String> = entries.into_iter().map(|entry| entry.name).collect();
    names.sort();
    Ok(DiagnosticsExport {
        schema: DIAGNOSTICS_SCHEMA,
        path: destination,
        sha256,
        size_bytes: archive_bytes.len() as u64,
        created_at,
        entries: names,
    })
}

/// Collects summary metadata only (no log contents, config values, or secrets).
pub fn diagnostics_summary(
    context: &DiagnosticsContext,
) -> Result<DiagnosticsSummary, DaemonError> {
    let redaction = build_redaction(context);
    let config_exists = fs::symlink_metadata(&context.config_path).is_ok();
    let (config_valid, config_error) = match Config::load_strict(&context.config_path) {
        Ok(_) => (true, None),
        Err(error) => (
            false,
            match error {
                plin_config::ConfigError::Io { ref source, .. }
                    if source.kind() == std::io::ErrorKind::NotFound =>
                {
                    None
                }
                _ => Some(redaction.redact(&error.to_string())),
            },
        ),
    };
    let logs_dir = context.data_dir.join("logs");
    let mut logs = Vec::new();
    if let Ok(entries) = fs::read_dir(&logs_dir) {
        let mut collected: Vec<LogSummary> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                if !is_log_filename(&name) {
                    return None;
                }
                let metadata = fs::symlink_metadata(entry.path()).ok()?;
                if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                    return None;
                }
                Some(LogSummary {
                    name,
                    size_bytes: metadata.len(),
                })
            })
            .collect();
        collected.sort_by(|left, right| left.name.cmp(&right.name));
        logs = collected;
    }
    let exports_dir = context.data_dir.join("exports");
    let mut exports: Vec<String> = fs::read_dir(&exports_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !name.ends_with(".tar.gz") {
                return None;
            }
            let metadata = fs::symlink_metadata(entry.path()).ok()?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                return None;
            }
            Some(name)
        })
        .collect();
    exports.sort();
    let exports_count = exports.len();
    let latest_export = exports.pop();
    let feed = FeedStore::new(&context.data_dir).status().ok();
    let history_count =
        fs::read_to_string(context.data_dir.join("logs").join("launch-history.jsonl"))
            .map(|text| text.lines().filter(|line| !line.trim().is_empty()).count())
            .unwrap_or(0);
    let redacted_path = |path: &Path| PathBuf::from(redaction.redact(&path.to_string_lossy()));
    Ok(DiagnosticsSummary {
        schema: DIAGNOSTICS_SCHEMA,
        plin_version: plin_core::version().to_string(),
        config_path: Some(redacted_path(&context.config_path)),
        config_exists,
        config_valid,
        config_error,
        data_dir: redacted_path(&context.data_dir),
        logs,
        exports_dir: redacted_path(&exports_dir),
        exports_count,
        latest_export,
        feed_enabled: feed.as_ref().is_some_and(|status| status.enabled),
        feed_installed_count: feed.map(|status| status.installed.len()).unwrap_or(0),
        launch_history_count: history_count,
        redaction: true,
    })
}

/// Redacts a single event/log string using the configured paths.
pub fn redact_for_paths(
    config_path: &Path,
    data_dir: &Path,
    secrets: &[String],
    input: &str,
) -> String {
    let context = DiagnosticsContext {
        config_path: config_path.to_path_buf(),
        data_dir: data_dir.to_path_buf(),
        session: None,
        extra_secrets: secrets.to_vec(),
    };
    build_redaction(&context).redact(input)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{read_tar_gz, ArchiveLimits};
    use flate2::read::GzDecoder;
    use std::io::Read;

    #[test]
    fn export_redacts_planted_secrets_in_every_member_and_raw_stream() {
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("config");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(data_dir.join("logs")).unwrap();
        let config_path = config_dir.join("config.toml");
        let mut config = Config::example();
        config.runtime.id = "vpx-test".to_string();
        let profile = config.profiles.get_mut("cabinet").unwrap();
        profile.dof.config_dir = Some("/home/planteduser/secret-serial=SN12345".to_string());
        profile.audio.playfield_sink = "token=CONFIGSECRET123".to_string();
        fs::write(&config_path, config.to_toml_string().unwrap()).unwrap();
        let log = "Authorization: Bearer LOGTOKEN123 token=LOGSECRET456 serial=SN-999 \
                   mail=alice@example.org path=/home/loguser/private file=/tmp-config-planted \
                   -----BEGIN PRIVATE KEY-----\nPRIVATEKEYDATA\n-----END PRIVATE KEY-----\n";
        fs::write(data_dir.join("logs/plind.log"), log).unwrap();
        let context = DiagnosticsContext {
            config_path: config_path.clone(),
            data_dir: data_dir.clone(),
            session: Some(SessionKind::X11),
            extra_secrets: vec!["SUPERSESSIONTOKEN".to_string()],
        };
        let output = dir.path().join("export.tar.gz");
        let export = export_diagnostics(&context, Some(&output)).unwrap();
        assert_eq!(export.sha256.len(), 64);
        assert!(output.is_file());

        // Raw gzip/compressed bytes do not contain readable secrets.
        let raw = fs::read(&output).unwrap();
        let raw_text = String::from_utf8_lossy(&raw);
        for secret in [
            "LOGTOKEN123",
            "LOGSECRET456",
            "SN-999",
            "planteduser",
            "alice@example.org",
            "PRIVATEKEYDATA",
            "planted",
        ] {
            assert!(!raw_text.contains(secret), "raw archive leaked {secret}");
        }
        // Also scan fully decompressed tar bytes.
        let mut decoder = GzDecoder::new(&raw[..]);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed).unwrap();
        let decompressed_text = String::from_utf8_lossy(&decompressed);
        for secret in [
            "LOGTOKEN123",
            "LOGSECRET456",
            "SN-999",
            "planteduser",
            "alice@example.org",
            "PRIVATEKEYDATA",
            "loguser",
        ] {
            assert!(
                !decompressed_text.contains(secret),
                "decompressed archive leaked {secret}"
            );
        }

        let entries = read_tar_gz(&raw, ArchiveLimits::default(), |_| true).unwrap();
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert!(names.contains(&"manifest.json"));
        assert!(names.contains(&"versions.json"));
        assert!(names.contains(&"system.json"));
        assert!(names.contains(&"config.redacted.toml"));
        assert!(names.contains(&"launch-history.json"));
        assert!(names.contains(&"feed-status.json"));
        assert!(names.contains(&"logs/plind.log"));
        for entry in &entries {
            assert!(
                !entry.name.contains("..")
                    && !entry.name.starts_with('/')
                    && !entry.name.contains("table")
                    && !entry.name.contains(".info"),
                "unexpected member {}",
                entry.name
            );
            let text = String::from_utf8_lossy(&entry.data);
            for secret in [
                "LOGTOKEN123",
                "LOGSECRET456",
                "SN-999",
                "planteduser",
                "alice@example.org",
                "PRIVATEKEYDATA",
                "SN12345",
                "CONFIGSECRET123",
            ] {
                assert!(
                    !text.contains(secret),
                    "member {} leaked {secret}",
                    entry.name
                );
            }
        }
        let manifest: Value = serde_json::from_slice(
            &entries
                .iter()
                .find(|entry| entry.name == "manifest.json")
                .unwrap()
                .data,
        )
        .unwrap();
        assert_eq!(manifest["redacted"], true);
        assert!(manifest["contents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["path"] == "logs/plind.log"));

        let system: Value = serde_json::from_slice(
            &entries
                .iter()
                .find(|entry| entry.name == "system.json")
                .unwrap()
                .data,
        )
        .unwrap();
        assert_eq!(system["os"], std::env::consts::OS);
        assert_eq!(system["arch"], std::env::consts::ARCH);
        assert!(system.get("kernel_release").is_some());
        assert_eq!(system["plin_version"], "0.1.0-alpha.1");
        assert_eq!(system["session"]["kind"], "x11");
        assert_eq!(system["session"]["source"], "override");
        assert_eq!(system["display_source"], "profile");
        assert_eq!(system["display_profile"], "cabinet");
        assert_eq!(system["hardware"]["displays"].as_array().unwrap().len(), 3);
        assert_eq!(system["hardware"]["audio"]["source"], "profile");
        assert_eq!(
            system["hardware"]["input"]["controller_profile"],
            "standard-gamepad"
        );
        let displays = system["displays"].as_array().unwrap();
        assert_eq!(displays.len(), 3);
        let roles: Vec<&str> = displays
            .iter()
            .map(|display| display["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, vec!["playfield", "backglass", "dmd"]);
        assert_eq!(displays[0]["connector_hint"], "DP-1");
        assert_eq!(displays[1]["connector_hint"], "HDMI-A-1");
        assert_eq!(displays[2]["connector_hint"], "DP-2");
        assert_eq!(displays[0]["mode"]["width"], 1080);
        assert_eq!(displays[0]["mode"]["height"], 1920);
        assert_eq!(displays[0]["mode"]["refresh"], 120);
        assert_eq!(displays[0]["render_rotation"], 90);
        assert_eq!(system["audio"]["source"], "profile");
        assert_eq!(system["audio"]["playfield_mode"], "ssf");
        assert_eq!(system["audio"]["volume"]["backglass"], 100);
        let sink = system["audio"]["playfield_sink"].as_str().unwrap();
        assert!(!sink.contains("CONFIGSECRET123"), "{sink}");
        assert_eq!(system["input"]["source"], "profile");
        assert_eq!(system["input"]["controller_profile"], "standard-gamepad");
        assert_eq!(system["input"]["use_steam_input"], false);
        assert!(system["input"]["nudge_sensor"].is_null());
    }

    #[test]
    fn export_preserves_existing_directory_modes_and_handles_tmp_parent() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("missing/config.toml");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o755)).unwrap();
        let context = DiagnosticsContext {
            config_path: config_path.clone(),
            data_dir: data_dir.clone(),
            session: Some(SessionKind::X11),
            extra_secrets: Vec::new(),
        };

        // Existing 0755 output parent stays 0755.
        let output_parent = dir.path().join("existing-output-755");
        fs::create_dir(&output_parent).unwrap();
        fs::set_permissions(&output_parent, fs::Permissions::from_mode(0o755)).unwrap();
        let output = output_parent.join("export.tar.gz");
        export_diagnostics(&context, Some(&output)).unwrap();
        assert_eq!(
            fs::metadata(&output_parent).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(output.is_file());

        // Pre-existing 0755 exports dir is never tightened.
        let exports_dir = data_dir.join("exports");
        fs::create_dir(&exports_dir).unwrap();
        fs::set_permissions(&exports_dir, fs::Permissions::from_mode(0o755)).unwrap();
        export_diagnostics(&context, None).unwrap();
        assert_eq!(
            fs::metadata(&exports_dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&data_dir).unwrap().permissions().mode() & 0o777,
            0o755
        );

        // Newly created managed directories are 0700.
        let fresh_data = dir.path().join("fresh-data");
        let fresh_context = DiagnosticsContext {
            config_path: config_path.clone(),
            data_dir: fresh_data.clone(),
            session: Some(SessionKind::X11),
            extra_secrets: Vec::new(),
        };
        let fresh_export = export_diagnostics(&fresh_context, None).unwrap();
        assert!(fresh_export.path.starts_with(fresh_data.join("exports")));
        assert_eq!(
            fs::metadata(&fresh_data).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(fresh_data.join("exports"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );

        // Writing an output file directly under root-owned /tmp must not try to
        // chmod /tmp (which fails for an unprivileged user and would be unsafe
        // even for root).
        let tmp_before = fs::metadata("/tmp").unwrap().permissions().mode() & 0o7777;
        let unique = format!(
            "plin-diagnostics-mode-test-{}-{}.tar.gz",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let tmp_output = PathBuf::from("/tmp").join(unique);
        export_diagnostics(&context, Some(&tmp_output)).unwrap();
        assert!(tmp_output.is_file());
        assert_eq!(
            fs::metadata("/tmp").unwrap().permissions().mode() & 0o7777,
            tmp_before
        );
        fs::remove_file(&tmp_output).unwrap();
    }

    #[test]
    fn system_summary_uses_explicit_placeholders_without_a_valid_profile() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        let missing_config = dir.path().join("missing/config.toml");
        let output = dir.path().join("export.tar.gz");
        let context = DiagnosticsContext {
            config_path: missing_config,
            data_dir,
            session: Some(SessionKind::KWin),
            extra_secrets: Vec::new(),
        };
        export_diagnostics(&context, Some(&output)).unwrap();
        let raw = fs::read(&output).unwrap();
        let entries = read_tar_gz(&raw, ArchiveLimits::default(), |_| true).unwrap();
        let system: Value = serde_json::from_slice(
            &entries
                .iter()
                .find(|entry| entry.name == "system.json")
                .unwrap()
                .data,
        )
        .unwrap();
        assert_eq!(system["session"]["kind"], "kwin");
        assert_eq!(system["hardware_probe_placeholder"], true);
        assert_eq!(system["display_source"], "probe_placeholder");
        assert!(system["display_profile"].is_null());
        assert_eq!(system["hardware"]["placeholder"], true);
        assert_eq!(system["hardware"]["displays"][0]["placeholder"], true);
        let displays = system["displays"].as_array().unwrap();
        assert_eq!(displays.len(), 1);
        assert_eq!(displays[0]["role"], "unknown");
        assert_eq!(displays[0]["placeholder"], true);
        assert!(displays[0]["connector_hint"].is_null());
        assert!(displays[0]["mode"]["width"].is_null());
        assert_eq!(system["audio"]["source"], "probe_placeholder");
        assert_eq!(system["audio"]["placeholder"], true);
        assert!(system["audio"]["playfield_sink"].is_null());
        assert_eq!(system["input"]["source"], "probe_placeholder");
        assert_eq!(system["input"]["placeholder"], true);
        assert!(system["input"]["controller_profile"].is_null());
        assert_eq!(system["os"], std::env::consts::OS);
        assert_eq!(system["arch"], std::env::consts::ARCH);
        assert_eq!(system["plin_version"], "0.1.0-alpha.1");
    }
}
