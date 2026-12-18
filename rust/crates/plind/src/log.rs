//! Structured JSON logs with size-based rotation and redaction.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::{json, Value};

use crate::error::DaemonError;
use crate::redact::RedactionContext;
use crate::util::{ensure_parent_not_symlink, ensure_regular_file_or_absent, now_rfc3339};

pub const DEFAULT_LOG_MAX_BYTES: u64 = 1024 * 1024;
pub const DEFAULT_LOG_BACKUPS: usize = 3;

struct LogInner {
    _guard: (),
}

/// Append-only structured JSON-line log writer with rotation and redaction.
pub struct LogWriter {
    path: PathBuf,
    max_bytes: u64,
    max_backups: usize,
    redaction: RedactionContext,
    lock: Mutex<LogInner>,
}

impl LogWriter {
    pub fn new(
        path: PathBuf,
        max_bytes: u64,
        max_backups: usize,
        redaction: RedactionContext,
    ) -> Self {
        Self {
            path,
            max_bytes: max_bytes.max(256),
            max_backups,
            redaction,
            lock: Mutex::new(LogInner { _guard: () }),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    pub fn redaction(&self) -> &RedactionContext {
        &self.redaction
    }

    /// Appends one JSON line. Never fails the caller's operation; returns the
    /// write result for tests.
    pub fn log(&self, level: &str, event: &str, fields: Value) -> Result<(), DaemonError> {
        let _guard = self
            .lock
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                crate::util::create_dir_safe(parent, 0o700)?;
            }
        }
        ensure_parent_not_symlink(&self.path)?;
        ensure_regular_file_or_absent(&self.path)?;
        let record = json!({
            "timestamp": now_rfc3339(),
            "level": level,
            "event": event,
            "fields": fields,
        });
        let mut line = serde_json::to_string(&record).map_err(DaemonError::from)?;
        line = self.redaction.redact(&line);
        line.push('\n');
        self.rotate_if_needed(line.len() as u64)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&self.path)
            .map_err(|source| DaemonError::io(&self.path, source))?;
        file.write_all(line.as_bytes())
            .and_then(|_| file.flush())
            .map_err(|source| DaemonError::io(&self.path, source))?;
        Ok(())
    }

    fn rotate_if_needed(&self, incoming: u64) -> Result<(), DaemonError> {
        let current_size = match fs::symlink_metadata(&self.path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                    return Err(DaemonError::forbidden(format!(
                        "refusing unsafe log path {}",
                        self.path.display()
                    )));
                }
                metadata.len()
            }
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => 0,
            Err(source) => return Err(DaemonError::io(&self.path, source)),
        };
        if current_size == 0 || current_size.saturating_add(incoming) <= self.max_bytes {
            return Ok(());
        }
        if self.max_backups == 0 {
            let _ = fs::remove_file(&self.path);
            return Ok(());
        }
        // Shift .N-1 -> .N from oldest to newest, refusing symlinked targets.
        for index in (1..self.max_backups).rev() {
            let from = rotated_path(&self.path, index);
            let to = rotated_path(&self.path, index + 1);
            match fs::symlink_metadata(&from) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        let _ = fs::remove_file(&from);
                        continue;
                    }
                    ensure_regular_file_or_absent(&to)?;
                    fs::rename(&from, &to).map_err(|source| DaemonError::io(&to, source))?;
                }
                Err(source) if source.kind() == std::io::ErrorKind::NotFound => {}
                Err(source) => return Err(DaemonError::io(&from, source)),
            }
        }
        let first = rotated_path(&self.path, 1);
        ensure_regular_file_or_absent(&first)?;
        fs::rename(&self.path, &first).map_err(|source| DaemonError::io(&first, source))?;
        Ok(())
    }

    /// Reads recent lines from the active log and rotated files, capped by
    /// `max_lines`, for diagnostics. Symlinked/unsafe files are skipped.
    pub fn recent_lines(&self, max_lines: usize) -> Vec<String> {
        let mut paths = vec![self.path.clone()];
        for index in 1..=self.max_backups {
            paths.push(rotated_path(&self.path, index));
        }
        let mut lines = Vec::new();
        for path in paths {
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                continue;
            };
            if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                continue;
            }
            if metadata.len() > 2 * 1024 * 1024 {
                continue;
            }
            let Ok(bytes) = crate::util::read_file_strict(&path) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            for line in text.lines() {
                lines.push(self.redaction.redact(line));
            }
        }
        if lines.len() > max_lines {
            lines.drain(0..lines.len() - max_lines);
        }
        lines
    }
}

pub fn rotated_path(path: &Path, index: usize) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(format!(".{index}"));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn writes_redacted_json_lines_and_rotates() {
        let dir = tempfile::tempdir().unwrap();
        let mut redaction = RedactionContext::new();
        redaction.add_secret("tok-SECRET-123");
        redaction = RedactionContext::for_paths(
            Some(Path::new("/home/alice")),
            None,
            None,
            &["tok-SECRET-123".to_string()],
        );
        let log_path = dir.path().join("logs").join("plind.log");
        let writer = LogWriter::new(log_path.clone(), 280, 2, redaction);
        for index in 0..20 {
            writer
                .log(
                    "info",
                    "test.event",
                    json!({
                        "index": index,
                        "token": "tok-SECRET-123",
                        "path": "/home/alice/private",
                    }),
                )
                .unwrap();
        }
        let text = fs::read_to_string(&log_path).unwrap();
        assert!(!text.contains("tok-SECRET-123"));
        assert!(!text.contains("/home/alice"));
        assert!(text.contains("[REDACTED]"));
        let rotated = rotated_path(&log_path, 1);
        assert!(rotated.is_file());
        assert!(fs::metadata(&log_path).unwrap().len() <= 280);
        assert!(fs::metadata(&rotated).unwrap().len() <= 280);
        let lines = writer.recent_lines(10);
        assert!(!lines.is_empty());
        assert!(lines.len() <= 10);
        assert!(lines.iter().all(|line| line.contains("test.event")));
    }
}
