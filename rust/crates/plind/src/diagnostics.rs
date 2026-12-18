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
    create_dir_safe, encode_hex, ensure_parent_not_symlink, ensure_regular_file_or_absent,
    now_rfc3339, write_file_atomic,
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

fn render_system(
    session: Option<SessionKind>,
    redaction: &RedactionContext,
) -> Result<Vec<u8>, DaemonError> {
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let session_kind = session.unwrap_or_else(detect_session_from_env);
    let mut value = json!({
        "schema": DIAGNOSTICS_SCHEMA,
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "kernel_release": kernel,
        "session_kind": session_kind.as_str(),
        "display_env_present": std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty()),
        "wayland_display_env_present": std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty()),
        "xdg_session_type_present": std::env::var_os("XDG_SESSION_TYPE").is_some_and(|value| !value.is_empty()),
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
        data: render_system(context.session, &redaction)?,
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
            create_dir_safe(&exports_dir, 0o700)?;
            let stamp = created_at.replace(':', "");
            exports_dir.join(format!("plin-diagnostics-{stamp}.tar.gz"))
        }
    };
    if let Some(parent) = destination.parent() {
        if !parent.as_os_str().is_empty() {
            create_dir_safe(parent, 0o700)?;
        }
    }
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
    }
}
