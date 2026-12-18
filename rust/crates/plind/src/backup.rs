//! Content-free configuration and feed-metadata backup/restore with explicit
//! profile and feed-state conflict handling.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use plin_config::{snapshot_path, Config, ConfigStore};
use plin_core::version;
use plin_open_tables::validate_entry_id;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::archive::{read_tar_gz_file, write_tar_gz, ArchiveEntry, ArchiveLimits};
use crate::error::DaemonError;
use crate::util::{
    encode_hex, ensure_output_parent, ensure_parent_not_symlink, ensure_private_dir,
    ensure_regular_file_or_absent, now_rfc3339, validate_relative_path, write_file_atomic,
};

pub const BACKUP_SCHEMA: u32 = 1;
const MAX_ARCHIVE_COMPRESSED_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CONFIG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FEED_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupManifest {
    schema: u32,
    created_at: String,
    plin_version: String,
    contents: Vec<BackupContent>,
    known_content_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BackupContent {
    path: String,
    kind: String,
    size_bytes: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct BackupReport {
    pub schema: u32,
    pub path: PathBuf,
    pub sha256: String,
    pub size_bytes: u64,
    pub created_at: String,
    pub config_included: bool,
    pub config_snapshot_included: bool,
    pub feed_state_included: bool,
    pub installed_metadata_included: bool,
    pub provenance_files: Vec<String>,
    pub known_content_paths: Vec<String>,
    pub entries: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreConflictMode {
    Fail,
    Rename,
    Overwrite,
}

impl RestoreConflictMode {
    pub fn parse(value: &str) -> Result<Self, DaemonError> {
        match value {
            "fail" => Ok(Self::Fail),
            "rename" => Ok(Self::Rename),
            "overwrite" => Ok(Self::Overwrite),
            other => Err(DaemonError::invalid(
                "invalid_request",
                format!("invalid conflict mode `{other}`; expected fail, rename, or overwrite"),
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::Rename => "rename",
            Self::Overwrite => "overwrite",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProfileRename {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreConfigReport {
    pub path: PathBuf,
    pub written: bool,
    pub snapshot_restored: bool,
    pub profiles_imported: Vec<String>,
    pub profiles_renamed: Vec<ProfileRename>,
    pub profiles_skipped_identical: Vec<String>,
    pub profiles_skipped_conflicts: Vec<String>,
    pub conflicts: Vec<String>,
    pub default_profile: Option<String>,
    pub default_profile_preserved: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreFeedReport {
    pub state_written: bool,
    pub installed_written: bool,
    pub provenance_written: Vec<String>,
    pub restored: Vec<String>,
    pub skipped_identical: Vec<String>,
    pub skipped_conflicts: Vec<String>,
    pub overwritten: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreContentPathsReport {
    pub declared: Vec<String>,
    pub present: Vec<String>,
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreReport {
    pub schema: u32,
    pub archive_path: PathBuf,
    pub archive_created_at: String,
    pub mode: String,
    pub config: RestoreConfigReport,
    pub feed: RestoreFeedReport,
    pub content_paths: RestoreContentPathsReport,
    pub info_files_modified: bool,
    pub restored_at: String,
}

fn read_optional_regular(
    path: &Path,
    max_bytes: u64,
    label: &str,
) -> Result<Option<Vec<u8>>, DaemonError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(DaemonError::forbidden(format!(
                    "refusing symlinked {label} {}",
                    path.display()
                )));
            }
            if !metadata.file_type().is_file() {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!("{label} {} is not a regular file", path.display()),
                ));
            }
            if metadata.len() > max_bytes {
                return Err(DaemonError::invalid(
                    "file_too_large",
                    format!(
                        "{label} {} exceeds the {max_bytes}-byte limit",
                        path.display()
                    ),
                ));
            }
            crate::util::read_file_strict(path).map(Some)
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(DaemonError::io(path, source)),
    }
}

fn check_data_dir_safe(data_dir: &Path) -> Result<(), DaemonError> {
    match fs::symlink_metadata(data_dir) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(DaemonError::forbidden(format!(
                    "refusing symlinked data directory {}",
                    data_dir.display()
                )));
            }
            if !metadata.file_type().is_dir() {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!("data_dir {} is not a directory", data_dir.display()),
                ));
            }
            Ok(())
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(DaemonError::io(data_dir, source)),
    }
}

fn feed_file_paths(data_dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let feed = data_dir.join("feed");
    (
        feed.join("state.json"),
        feed.join("installed.json"),
        feed.join("provenance"),
    )
}

fn extract_known_paths(installed_bytes: Option<&[u8]>) -> Result<Vec<String>, DaemonError> {
    let Some(bytes) = installed_bytes else {
        return Ok(Vec::new());
    };
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| DaemonError::InvalidInput {
            code: "invalid_feed_state",
            message: format!("feed installed metadata is not valid JSON: {error}"),
        })?;
    let object = value.as_object().ok_or_else(|| DaemonError::InvalidInput {
        code: "invalid_feed_state",
        message: "feed installed metadata must be a JSON object".to_string(),
    })?;
    if object.get("schema").and_then(Value::as_u64) != Some(1) {
        return Err(DaemonError::InvalidInput {
            code: "invalid_feed_state",
            message: "unsupported feed installed metadata schema".to_string(),
        });
    }
    let mut paths = BTreeSet::new();
    if let Some(entries) = object.get("entries").and_then(Value::as_object) {
        for entry in entries.values() {
            if let Some(relative) = entry.get("relative_path").and_then(Value::as_str) {
                validate_relative_path(relative).map_err(|_| DaemonError::InvalidInput {
                    code: "invalid_feed_state",
                    message: format!("unsafe installed relative_path `{relative}`"),
                })?;
                paths.insert(relative.to_string());
            }
        }
    }
    Ok(paths.into_iter().collect())
}

/// Creates a content-free `.tar.gz` backup containing config, its `.bak`
/// snapshot when valid, and feed state/provenance metadata only. Tables,
/// binaries, keys, staging, logs, and `.info` files are never included.
pub fn create_backup(
    config_path: &Path,
    data_dir: &Path,
    output: Option<&Path>,
) -> Result<BackupReport, DaemonError> {
    check_data_dir_safe(data_dir)?;
    let created_at = now_rfc3339();
    let mut entries: Vec<ArchiveEntry> = Vec::new();
    let mut manifest_contents: Vec<BackupContent> = Vec::new();

    let config_bytes = read_optional_regular(config_path, MAX_CONFIG_BYTES, "configuration")?;
    let mut config_included = false;
    if let Some(bytes) = &config_bytes {
        let text = std::str::from_utf8(bytes).map_err(|_| DaemonError::InvalidInput {
            code: "invalid_config",
            message: format!("configuration {} is not valid UTF-8", config_path.display()),
        })?;
        let parsed = Config::from_toml_str_with_path(text, config_path).map_err(|error| {
            DaemonError::InvalidInput {
                code: "invalid_config",
                message: format!(
                    "cannot back up invalid configuration {}: {error}",
                    config_path.display()
                ),
            }
        })?;
        parsed.validate_strict()?;
        config_included = true;
        manifest_contents.push(BackupContent {
            path: "config.toml".to_string(),
            kind: "config".to_string(),
            size_bytes: bytes.len() as u64,
            sha256: encode_hex(&Sha256::digest(bytes)),
        });
        entries.push(ArchiveEntry {
            name: "config.toml".to_string(),
            data: bytes.clone(),
        });
    }

    let backup_config_path = snapshot_path(config_path);
    let mut config_snapshot_included = false;
    if let Some(bytes) = read_optional_regular(
        &backup_config_path,
        MAX_CONFIG_BYTES,
        "configuration snapshot",
    )? {
        let text = std::str::from_utf8(&bytes).map_err(|_| DaemonError::InvalidInput {
            code: "invalid_config",
            message: format!(
                "configuration snapshot {} is not valid UTF-8",
                backup_config_path.display()
            ),
        })?;
        Config::from_toml_str_with_path(text, &backup_config_path).map_err(|error| {
            DaemonError::InvalidInput {
                code: "invalid_config",
                message: format!(
                    "cannot back up invalid configuration snapshot {}: {error}",
                    backup_config_path.display()
                ),
            }
        })?;
        config_snapshot_included = true;
        manifest_contents.push(BackupContent {
            path: "config.toml.bak".to_string(),
            kind: "config_snapshot".to_string(),
            size_bytes: bytes.len() as u64,
            sha256: encode_hex(&Sha256::digest(&bytes)),
        });
        entries.push(ArchiveEntry {
            name: "config.toml.bak".to_string(),
            data: bytes,
        });
    }

    let (state_path, installed_path, provenance_dir) = feed_file_paths(data_dir);
    for directory in [
        state_path.parent().unwrap().to_path_buf(),
        provenance_dir.clone(),
    ] {
        if let Ok(metadata) = fs::symlink_metadata(&directory) {
            if metadata.file_type().is_symlink() {
                return Err(DaemonError::forbidden(format!(
                    "refusing symlinked feed metadata directory {}",
                    directory.display()
                )));
            }
        }
    }
    let state_bytes = read_optional_regular(&state_path, MAX_FEED_FILE_BYTES, "feed state")?;
    let installed_bytes = read_optional_regular(
        &installed_path,
        MAX_FEED_FILE_BYTES,
        "installed feed metadata",
    )?;
    let mut feed_state_included = false;
    let mut installed_metadata_included = false;
    if let Some(bytes) = &state_bytes {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|error| DaemonError::InvalidInput {
                code: "invalid_feed_state",
                message: format!("feed state is not valid JSON: {error}"),
            })?;
        if value
            .as_object()
            .and_then(|object| object.get("schema"))
            .and_then(Value::as_u64)
            != Some(1)
        {
            return Err(DaemonError::InvalidInput {
                code: "invalid_feed_state",
                message: "unsupported feed state schema".to_string(),
            });
        }
        feed_state_included = true;
        manifest_contents.push(BackupContent {
            path: "feed/state.json".to_string(),
            kind: "feed_state".to_string(),
            size_bytes: bytes.len() as u64,
            sha256: encode_hex(&Sha256::digest(bytes)),
        });
        entries.push(ArchiveEntry {
            name: "feed/state.json".to_string(),
            data: bytes.clone(),
        });
    }
    if let Some(bytes) = &installed_bytes {
        let _ = extract_known_paths(Some(bytes))?;
        installed_metadata_included = true;
        manifest_contents.push(BackupContent {
            path: "feed/installed.json".to_string(),
            kind: "feed_installed".to_string(),
            size_bytes: bytes.len() as u64,
            sha256: encode_hex(&Sha256::digest(bytes)),
        });
        entries.push(ArchiveEntry {
            name: "feed/installed.json".to_string(),
            data: bytes.clone(),
        });
    }
    let known_content_paths = extract_known_paths(installed_bytes.as_deref())?;

    let mut provenance_files = Vec::new();
    match fs::symlink_metadata(&provenance_dir) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(DaemonError::forbidden(format!(
                    "refusing symlinked provenance directory {}",
                    provenance_dir.display()
                )));
            }
            if !metadata.file_type().is_dir() {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!(
                        "provenance path {} is not a directory",
                        provenance_dir.display()
                    ),
                ));
            }
            let mut names = Vec::new();
            for entry in fs::read_dir(&provenance_dir)
                .map_err(|source| DaemonError::io(&provenance_dir, source))?
            {
                let entry = entry.map_err(|source| DaemonError::io(&provenance_dir, source))?;
                let name = entry.file_name().into_string().map_err(|_| {
                    DaemonError::invalid("invalid_path", "non-UTF-8 provenance filename")
                })?;
                names.push(name);
            }
            names.sort();
            for name in names {
                let Some(stem) = name.strip_suffix(".json") else {
                    continue;
                };
                if validate_entry_id(stem).is_err() {
                    continue;
                }
                let path = provenance_dir.join(&name);
                let Some(bytes) =
                    read_optional_regular(&path, MAX_FEED_FILE_BYTES, "provenance metadata")?
                else {
                    continue;
                };
                let archive_name = format!("feed/provenance/{name}");
                validate_relative_path(&archive_name)?;
                provenance_files.push(stem.to_string());
                manifest_contents.push(BackupContent {
                    path: archive_name.clone(),
                    kind: "feed_provenance".to_string(),
                    size_bytes: bytes.len() as u64,
                    sha256: encode_hex(&Sha256::digest(&bytes)),
                });
                entries.push(ArchiveEntry {
                    name: archive_name,
                    data: bytes,
                });
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {}
        Err(source) => return Err(DaemonError::io(&provenance_dir, source)),
    }

    manifest_contents.sort_by(|left, right| left.path.cmp(&right.path));
    let manifest = BackupManifest {
        schema: BACKUP_SCHEMA,
        created_at: created_at.clone(),
        plin_version: version().to_string(),
        contents: manifest_contents,
        known_content_paths: known_content_paths.clone(),
    };
    let mut manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    manifest_bytes.push(b'\n');
    entries.push(ArchiveEntry {
        name: "manifest.json".to_string(),
        data: manifest_bytes,
    });
    let archive_bytes = write_tar_gz(&entries)?;
    let sha256 = encode_hex(&Sha256::digest(&archive_bytes));
    let destination = match output {
        Some(path) => path.to_path_buf(),
        None => {
            let backups_dir = data_dir.join("backups");
            ensure_private_dir(&backups_dir)?;
            let stamp = created_at.replace(':', "");
            backups_dir.join(format!("plin-backup-{stamp}.tar.gz"))
        }
    };
    ensure_output_parent(&destination)?;
    ensure_parent_not_symlink(&destination)?;
    ensure_regular_file_or_absent(&destination)?;
    write_file_atomic(&destination, &archive_bytes, 0o600)?;
    let mut entry_names: Vec<String> = entries.into_iter().map(|entry| entry.name).collect();
    entry_names.sort();
    Ok(BackupReport {
        schema: BACKUP_SCHEMA,
        path: destination,
        sha256,
        size_bytes: archive_bytes.len() as u64,
        created_at,
        config_included,
        config_snapshot_included,
        feed_state_included,
        installed_metadata_included,
        provenance_files,
        known_content_paths,
        entries: entry_names,
    })
}

fn allowed_restore_member(name: &str) -> bool {
    match name {
        "manifest.json"
        | "config.toml"
        | "config.toml.bak"
        | "feed/state.json"
        | "feed/installed.json" => true,
        _ => {
            if let Some(stem) = name
                .strip_prefix("feed/provenance/")
                .and_then(|rest| rest.strip_suffix(".json"))
            {
                !stem.contains('/') && validate_entry_id(stem).is_ok()
            } else {
                false
            }
        }
    }
}

fn sha256_matches(bytes: &[u8], expected: &str) -> bool {
    expected.len() == 64 && encode_hex(&Sha256::digest(bytes)) == expected
}

struct ConfigApplyPlan {
    write_config: Option<Config>,
    write_snapshot: Option<Vec<u8>>,
    report: RestoreConfigReport,
}

struct FeedFilePlan {
    write_files: Vec<(PathBuf, Vec<u8>)>,
    report: RestoreFeedReport,
}

fn feed_targets<'a>(
    data_dir: &Path,
    feed_files: &'a BTreeMap<String, Vec<u8>>,
) -> Vec<(String, PathBuf, &'a Vec<u8>)> {
    let (state_path, installed_path, provenance_dir) = feed_file_paths(data_dir);
    let mut targets = Vec::new();
    for (name, bytes) in feed_files {
        let target = match name.as_str() {
            "feed/state.json" => state_path.clone(),
            "feed/installed.json" => installed_path.clone(),
            other => {
                let file = other
                    .strip_prefix("feed/provenance/")
                    .expect("allowlisted provenance member");
                provenance_dir.join(file)
            }
        };
        targets.push((name.clone(), target, bytes));
    }
    targets
}

fn plan_feed_restore(
    data_dir: &Path,
    feed_files: &BTreeMap<String, Vec<u8>>,
    mode: RestoreConflictMode,
) -> Result<FeedFilePlan, DaemonError> {
    let feed_dir = data_dir.join("feed");
    let provenance_dir = feed_dir.join("provenance");
    for directory in [&feed_dir, &provenance_dir] {
        match fs::symlink_metadata(directory) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(DaemonError::forbidden(format!(
                        "refusing symlinked feed metadata directory {}",
                        directory.display()
                    )));
                }
                if !metadata.file_type().is_dir() {
                    return Err(DaemonError::invalid(
                        "invalid_path",
                        format!("{} is not a directory", directory.display()),
                    ));
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(directory, source)),
        }
    }

    let mut write_files = Vec::new();
    let mut report = RestoreFeedReport {
        state_written: false,
        installed_written: false,
        provenance_written: Vec::new(),
        restored: Vec::new(),
        skipped_identical: Vec::new(),
        skipped_conflicts: Vec::new(),
        overwritten: Vec::new(),
    };
    for (name, target, bytes) in feed_targets(data_dir, feed_files) {
        if let Some(parent) = target.parent() {
            ensure_parent_not_symlink(&target)?;
            let _ = parent;
        }
        ensure_regular_file_or_absent(&target)?;
        match fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_file() => {
                if metadata.len() == bytes.len() as u64 {
                    let existing = crate::util::read_file_strict(&target)?;
                    if existing == *bytes {
                        report.skipped_identical.push(name);
                        continue;
                    }
                }
                match mode {
                    RestoreConflictMode::Fail => {
                        return Err(DaemonError::Conflict {
                            message: format!(
                                "feed metadata conflict at {} while restoring {name}; use --conflict overwrite or rename",
                                target.display()
                            ),
                        });
                    }
                    RestoreConflictMode::Rename => {
                        report.skipped_conflicts.push(name);
                        continue;
                    }
                    RestoreConflictMode::Overwrite => {
                        report.overwritten.push(name.clone());
                    }
                }
            }
            Ok(_) => unreachable!("ensure_regular_file_or_absent checked"),
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(&target, source)),
        }
        match name.as_str() {
            "feed/state.json" => report.state_written = true,
            "feed/installed.json" => report.installed_written = true,
            other => {
                if let Some(id) = other
                    .strip_prefix("feed/provenance/")
                    .and_then(|rest| rest.strip_suffix(".json"))
                {
                    report.provenance_written.push(id.to_string());
                }
            }
        }
        report.restored.push(name.clone());
        write_files.push((target, bytes.clone()));
    }
    Ok(FeedFilePlan {
        write_files,
        report,
    })
}

fn sorted_match_set(profile: &plin_config::ProfileConfig) -> Vec<String> {
    let mut set = profile.match_displays.clone();
    set.sort();
    set.dedup();
    set
}

fn plan_config_restore(
    config_path: &Path,
    archived_config: Option<&Config>,
    archived_snapshot: Option<&[u8]>,
    mode: RestoreConflictMode,
) -> Result<ConfigApplyPlan, DaemonError> {
    let mut report = RestoreConfigReport {
        path: config_path.to_path_buf(),
        written: false,
        snapshot_restored: false,
        profiles_imported: Vec::new(),
        profiles_renamed: Vec::new(),
        profiles_skipped_identical: Vec::new(),
        profiles_skipped_conflicts: Vec::new(),
        conflicts: Vec::new(),
        default_profile: None,
        default_profile_preserved: false,
    };
    let Some(backup_config) = archived_config else {
        return Ok(ConfigApplyPlan {
            write_config: None,
            write_snapshot: None,
            report,
        });
    };
    ensure_parent_not_symlink(config_path)?;
    ensure_regular_file_or_absent(config_path)?;
    let target_exists = config_path
        .symlink_metadata_exists()
        .map_err(|source| DaemonError::io(config_path, source))?;
    if !target_exists {
        report.default_profile = Some(backup_config.preferences.default_profile.clone());
        report.profiles_imported = backup_config.profiles.keys().cloned().collect();
        return Ok(ConfigApplyPlan {
            write_config: Some(backup_config.clone()),
            write_snapshot: archived_snapshot.map(|bytes| bytes.to_vec()),
            report,
        });
    }

    let target_bytes = match crate::util::read_file_strict(config_path) {
        Ok(bytes) => bytes,
        Err(DaemonError::Io { source, .. }) if source.kind() == io::ErrorKind::NotFound => {
            report.default_profile = Some(backup_config.preferences.default_profile.clone());
            report.profiles_imported = backup_config.profiles.keys().cloned().collect();
            return Ok(ConfigApplyPlan {
                write_config: Some(backup_config.clone()),
                write_snapshot: archived_snapshot.map(|bytes| bytes.to_vec()),
                report,
            });
        }
        Err(error) => return Err(error),
    };
    let target_text =
        std::str::from_utf8(&target_bytes).map_err(|_| DaemonError::InvalidInput {
            code: "invalid_config",
            message: format!(
                "existing config {} is not valid UTF-8",
                config_path.display()
            ),
        })?;
    let target_config = match Config::from_toml_str_with_path(target_text, config_path) {
        Ok(config) => config,
        Err(error) => {
            if mode == RestoreConflictMode::Overwrite {
                report.default_profile = Some(backup_config.preferences.default_profile.clone());
                report.profiles_imported = backup_config.profiles.keys().cloned().collect();
                return Ok(ConfigApplyPlan {
                    write_config: Some(backup_config.clone()),
                    write_snapshot: archived_snapshot.map(|bytes| bytes.to_vec()),
                    report,
                });
            }
            return Err(DaemonError::Conflict {
                message: format!(
                    "existing configuration {} is invalid ({error}); fix it or use --conflict overwrite",
                    config_path.display()
                ),
            });
        }
    };

    if mode == RestoreConflictMode::Overwrite {
        report.default_profile = Some(backup_config.preferences.default_profile.clone());
        report.profiles_imported = backup_config.profiles.keys().cloned().collect();
        report.snapshot_restored = archived_snapshot.is_some();
        return Ok(ConfigApplyPlan {
            write_config: Some(backup_config.clone()),
            write_snapshot: archived_snapshot.map(|bytes| bytes.to_vec()),
            report,
        });
    }

    let mut merged = target_config.clone();
    report.default_profile = Some(target_config.preferences.default_profile.clone());
    report.default_profile_preserved = true;
    let mut used_match_sets: BTreeSet<Vec<String>> = target_config
        .profiles
        .values()
        .map(sorted_match_set)
        .collect();
    let mut used_names: BTreeSet<String> = target_config.profiles.keys().cloned().collect();
    let mut profile_conflicts: Vec<String> = Vec::new();

    for (name, backup_profile) in &backup_config.profiles {
        if let Some(existing) = target_config.profiles.get(name) {
            if existing == backup_profile {
                report.profiles_skipped_identical.push(name.clone());
                continue;
            }
            if mode == RestoreConflictMode::Fail {
                profile_conflicts.push(name.clone());
                continue;
            }
            let match_set = sorted_match_set(backup_profile);
            if used_match_sets.contains(&match_set) {
                // Renaming cannot keep the config valid because Plin's schema
                // requires unique EDID match sets. Preserve the machine-local
                // profile and report the explicit conflict.
                report.conflicts.push(format!(
                    "profile `{name}` conflicts in name and display match set; machine-local profile preserved"
                ));
                report.profiles_skipped_conflicts.push(name.clone());
                continue;
            }
            let mut suffix = 1u64;
            let new_name = loop {
                let candidate = if suffix == 1 {
                    format!("{name}-restored")
                } else {
                    format!("{name}-restored-{suffix}")
                };
                if !used_names.contains(&candidate)
                    && !backup_config.profiles.contains_key(&candidate)
                    && !merged.profiles.contains_key(&candidate)
                {
                    break candidate;
                }
                suffix += 1;
            };
            used_names.insert(new_name.clone());
            used_match_sets.insert(match_set);
            merged
                .profiles
                .insert(new_name.clone(), backup_profile.clone());
            report.profiles_renamed.push(ProfileRename {
                from: name.clone(),
                to: new_name,
            });
            continue;
        }
        let match_set = sorted_match_set(backup_profile);
        if used_match_sets.contains(&match_set) {
            report.conflicts.push(format!(
                "profile `{name}` conflicts on display match set with an existing profile; machine-local profile preserved"
            ));
            report.profiles_skipped_conflicts.push(name.clone());
            continue;
        }
        used_match_sets.insert(match_set);
        used_names.insert(name.clone());
        merged.profiles.insert(name.clone(), backup_profile.clone());
        report.profiles_imported.push(name.clone());
    }

    if mode == RestoreConflictMode::Fail && !profile_conflicts.is_empty() {
        report.conflicts = profile_conflicts
            .iter()
            .map(|name| format!("profile `{name}` exists with different settings"))
            .collect();
        return Err(DaemonError::Conflict {
            message: format!(
                "profile conflict(s) while restoring config: {}; use --conflict rename or overwrite",
                profile_conflicts.join(", ")
            ),
        });
    }
    if merged == target_config {
        return Ok(ConfigApplyPlan {
            write_config: None,
            write_snapshot: None,
            report,
        });
    }
    merged.validate_strict()?;
    Ok(ConfigApplyPlan {
        write_config: Some(merged),
        write_snapshot: None,
        report,
    })
}

trait PathExistsExt {
    fn symlink_metadata_exists(&self) -> io::Result<bool>;
}

impl PathExistsExt for Path {
    fn symlink_metadata_exists(&self) -> io::Result<bool> {
        match fs::symlink_metadata(self) {
            Ok(_) => Ok(true),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(source),
        }
    }
}

/// Restores a backup archive with allowlist, traversal/symlink rejection,
/// manifest hash verification, and explicit conflict handling. Tables/content
/// are never downloaded or written, and `.info` files are never touched.
pub fn restore_backup(
    archive_path: &Path,
    config_path: &Path,
    data_dir: &Path,
    mode: RestoreConflictMode,
) -> Result<RestoreReport, DaemonError> {
    check_data_dir_safe(data_dir)?;
    let json_limits = ArchiveLimits {
        max_members: 1500,
        max_member_bytes: MAX_FEED_FILE_BYTES,
        max_total_bytes: 64 * 1024 * 1024,
    };
    let entries = read_tar_gz_file(
        archive_path,
        MAX_ARCHIVE_COMPRESSED_BYTES,
        json_limits,
        allowed_restore_member,
    )?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for entry in entries {
        if files.insert(entry.name.clone(), entry.data).is_some() {
            return Err(DaemonError::Archive {
                message: format!("duplicate archive entry `{}`", entry.name),
            });
        }
    }
    let manifest_bytes = files
        .remove("manifest.json")
        .ok_or_else(|| DaemonError::Archive {
            message: "backup archive is missing manifest.json".to_string(),
        })?;
    let manifest: BackupManifest =
        serde_json::from_slice(&manifest_bytes).map_err(|error| DaemonError::Archive {
            message: format!("invalid backup manifest: {error}"),
        })?;
    if manifest.schema != BACKUP_SCHEMA {
        return Err(DaemonError::Archive {
            message: format!(
                "unsupported backup manifest schema {} (expected {BACKUP_SCHEMA})",
                manifest.schema
            ),
        });
    }
    let mut declared: BTreeMap<String, &BackupContent> = BTreeMap::new();
    for content in &manifest.contents {
        validate_relative_path(&content.path)?;
        if !allowed_restore_member(&content.path) || content.path == "manifest.json" {
            return Err(DaemonError::Archive {
                message: format!("manifest lists non-allowlisted path `{}`", content.path),
            });
        }
        if declared.insert(content.path.clone(), content).is_some() {
            return Err(DaemonError::Archive {
                message: format!("duplicate manifest content `{}`", content.path),
            });
        }
    }
    if declared.len() != files.len() {
        return Err(DaemonError::Archive {
            message: "backup archive members do not match manifest contents".to_string(),
        });
    }
    for (path, bytes) in &files {
        let Some(entry) = declared.get(path) else {
            return Err(DaemonError::Archive {
                message: format!("archive member `{path}` is not listed in manifest"),
            });
        };
        if entry.size_bytes != bytes.len() as u64 || !sha256_matches(bytes, &entry.sha256) {
            return Err(DaemonError::Archive {
                message: format!("manifest size/hash mismatch for `{path}`"),
            });
        }
    }
    let mut known_content_paths = Vec::new();
    for path in &manifest.known_content_paths {
        validate_relative_path(path)?;
        if path.starts_with('/') || path.contains('\\') {
            return Err(DaemonError::Archive {
                message: format!("unsafe known content path `{path}`"),
            });
        }
        known_content_paths.push(path.clone());
    }
    known_content_paths.sort();
    known_content_paths.dedup();

    // Validate config members before planning or writing.
    let archived_config = match files.get("config.toml") {
        Some(bytes) => {
            let text = std::str::from_utf8(bytes).map_err(|_| DaemonError::Archive {
                message: "config.toml is not valid UTF-8".to_string(),
            })?;
            Some(
                Config::from_toml_str(text).map_err(|error| DaemonError::Archive {
                    message: format!("config.toml in archive is invalid: {error}"),
                })?,
            )
        }
        None => None,
    };
    if let Some(bytes) = files.get("config.toml.bak") {
        let text = std::str::from_utf8(bytes).map_err(|_| DaemonError::Archive {
            message: "config.toml.bak is not valid UTF-8".to_string(),
        })?;
        Config::from_toml_str(text).map_err(|error| DaemonError::Archive {
            message: format!("config.toml.bak in archive is invalid: {error}"),
        })?;
    }
    // Validate feed JSON members.
    for name in ["feed/state.json", "feed/installed.json"] {
        if let Some(bytes) = files.get(name) {
            let value: Value =
                serde_json::from_slice(bytes).map_err(|error| DaemonError::Archive {
                    message: format!("{name} in archive is not valid JSON: {error}"),
                })?;
            if value
                .as_object()
                .and_then(|object| object.get("schema"))
                .and_then(Value::as_u64)
                != Some(1)
            {
                return Err(DaemonError::Archive {
                    message: format!("{name} has unsupported schema"),
                });
            }
            if name == "feed/installed.json" {
                extract_known_paths(Some(bytes)).map_err(|_| DaemonError::Archive {
                    message: "feed/installed.json in archive has unsafe or invalid entries"
                        .to_string(),
                })?;
            }
        }
    }
    for (name, bytes) in &files {
        if name.starts_with("feed/provenance/") {
            let value: Value =
                serde_json::from_slice(bytes).map_err(|error| DaemonError::Archive {
                    message: format!("{name} in archive is not valid JSON: {error}"),
                })?;
            if !value.is_object() {
                return Err(DaemonError::Archive {
                    message: format!("{name} in archive must be a JSON object"),
                });
            }
        }
    }

    let mut feed_files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for key in ["feed/state.json", "feed/installed.json"] {
        if let Some(bytes) = files.get(key) {
            feed_files.insert(key.to_string(), bytes.clone());
        }
    }
    for (name, bytes) in &files {
        if name.starts_with("feed/provenance/") {
            feed_files.insert(name.clone(), bytes.clone());
        }
    }

    // Plan both config and feed changes before writing anything so conflicts
    // leave every target untouched.
    let config_plan = plan_config_restore(
        config_path,
        archived_config.as_ref(),
        files.get("config.toml.bak").map(Vec::as_slice),
        mode,
    )?;
    let feed_plan = plan_feed_restore(data_dir, &feed_files, mode)?;

    // Apply config plan.
    let mut config_report = config_plan.report;
    if let Some(config) = &config_plan.write_config {
        ensure_output_parent(config_path)?;
        ConfigStore::save_atomic(config_path, config)?;
        config_report.written = true;
        if let Some(snapshot_bytes) = &config_plan.write_snapshot {
            let snapshot = snapshot_path(config_path);
            write_file_atomic(&snapshot, snapshot_bytes, 0o644)?;
            config_report.snapshot_restored = true;
        }
    }

    // Apply feed plan. Provenance directories are private; data files are 0644.
    if !feed_plan.write_files.is_empty() {
        let feed_dir = data_dir.join("feed");
        let provenance_dir = feed_dir.join("provenance");
        ensure_private_dir(&feed_dir)?;
        if feed_plan
            .write_files
            .iter()
            .any(|(path, _)| path.starts_with(&provenance_dir))
        {
            ensure_private_dir(&provenance_dir)?;
        }
        for (path, bytes) in &feed_plan.write_files {
            write_file_atomic(path, bytes, 0o644)?;
        }
    }

    let mut present = Vec::new();
    let mut missing = Vec::new();
    for relative in &known_content_paths {
        let candidate = data_dir.join(relative);
        match fs::symlink_metadata(&candidate) {
            Ok(metadata)
                if metadata.file_type().is_file() && !metadata.file_type().is_symlink() =>
            {
                present.push(relative.clone())
            }
            _ => missing.push(relative.clone()),
        }
    }
    Ok(RestoreReport {
        schema: BACKUP_SCHEMA,
        archive_path: archive_path.to_path_buf(),
        archive_created_at: manifest.created_at,
        mode: mode.as_str().to_string(),
        config: config_report,
        feed: feed_plan.report,
        content_paths: RestoreContentPathsReport {
            declared: known_content_paths,
            present,
            missing,
        },
        info_files_modified: false,
        restored_at: now_rfc3339(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{read_tar_gz, write_raw_tar_gz};
    use flate2::read::GzDecoder;
    use serde_json::json;
    use std::io::Read;

    fn example_config_with(label: &str, sink: &str) -> Config {
        use sha2::Digest as _;
        let mut config = Config::example();
        let profile = config.profiles.get_mut("cabinet").unwrap();
        for (index, display) in profile.displays.iter_mut().enumerate() {
            let digest = Sha256::digest(format!("{label}-display-{index}").as_bytes());
            display.id = format!("edid:sha256:{}", encode_hex(&digest));
        }
        profile.match_displays = profile
            .displays
            .iter()
            .map(|display| display.id.clone())
            .collect();
        profile.audio.playfield_sink = sink.to_string();
        config
    }

    fn setup_backup() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("source-config");
        let data_dir = dir.path().join("source-data");
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(data_dir.join("feed/provenance")).unwrap();
        let config_path = config_dir.join("config.toml");
        let config = Config::example();
        ConfigStore::save_atomic(&config_path, &config).unwrap();
        ConfigStore::save_atomic(&config_path, &config).unwrap();
        fs::write(
            data_dir.join("feed/state.json"),
            br#"{"schema":1,"enabled":true,"automation_enabled":false,"policy_accepted":true,"accepted_policy_at":null,"feeds":{}}"#,
        )
        .unwrap();
        fs::write(
            data_dir.join("feed/installed.json"),
            br#"{"schema":1,"entries":{"org.plin.demo-table":{"entry_id":"org.plin.demo-table","title":"Demo","feed_id":"test.open-tables","feed_version":1,"manifest_sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","version":"1.2.0","filename":"demo.vpx","relative_path":"library/open-tables/org.plin.demo-table/demo.vpx","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":10,"installed_at":"2026-12-18T00:00:00Z","attribution":"Demo","license":"CC-BY-4.0"}}}"#,
        )
        .unwrap();
        fs::write(
            data_dir.join("feed/provenance/org.plin.demo-table.json"),
            br#"{"schema":1,"entry_id":"org.plin.demo-table"}"#,
        )
        .unwrap();
        // Forbidden-to-backup content and an untouched .info sentinel.
        fs::create_dir_all(data_dir.join("feed/staging/tmp")).unwrap();
        fs::write(data_dir.join("feed/staging/tmp/secret.vpx"), b"big payload").unwrap();
        fs::create_dir_all(data_dir.join("library/open-tables/org.plin.demo-table")).unwrap();
        fs::write(
            data_dir.join("library/open-tables/org.plin.demo-table/.info"),
            b"info-sentinel",
        )
        .unwrap();
        let backup = dir.path().join("backup.tar.gz");
        (dir, config_path, data_dir, backup)
    }

    #[test]
    fn backup_is_content_free_and_restore_round_trips() {
        let (dir, config_path, data_dir, backup) = setup_backup();
        let report = create_backup(&config_path, &data_dir, Some(&backup)).unwrap();
        assert!(report.config_included);
        assert!(report.feed_state_included);
        assert!(report.installed_metadata_included);
        assert_eq!(
            report.provenance_files,
            vec!["org.plin.demo-table".to_string()]
        );
        assert_eq!(
            report.known_content_paths,
            vec!["library/open-tables/org.plin.demo-table/demo.vpx".to_string()]
        );
        let raw = fs::read(&backup).unwrap();
        let mut decoder = GzDecoder::new(&raw[..]);
        let mut decompressed = Vec::new();
        decoder.read_to_end(&mut decompressed).unwrap();
        let text = String::from_utf8_lossy(&decompressed);
        assert!(!text.contains("big payload"));
        assert!(!text.contains(".info"));
        let entries = read_tar_gz(&raw, ArchiveLimits::default(), |_| true).unwrap();
        for entry in &entries {
            assert!(!entry.name.contains("staging"));
            assert!(!entry.name.contains("library"));
            assert!(!entry.name.contains(".info"));
            assert!(!entry.name.contains("keys"));
        }

        let target_config_dir = dir.path().join("target-config");
        let target_data_dir = dir.path().join("target-data");
        let target_config = target_config_dir.join("config.toml");
        let restore = restore_backup(
            &backup,
            &target_config,
            &target_data_dir,
            RestoreConflictMode::Fail,
        )
        .unwrap();
        assert!(restore.config.written);
        assert!(restore.config.snapshot_restored);
        assert!(restore.feed.state_written);
        assert!(restore.feed.installed_written);
        assert_eq!(
            restore.feed.provenance_written,
            vec!["org.plin.demo-table".to_string()]
        );
        assert_eq!(
            restore.content_paths.missing,
            vec!["library/open-tables/org.plin.demo-table/demo.vpx".to_string()]
        );
        assert!(!restore.info_files_modified);
        assert!(Config::load_strict(&target_config).is_ok());
        assert!(!target_data_dir
            .join("library/open-tables/org.plin.demo-table/.info")
            .exists());
        assert!(!fs::read_to_string(target_data_dir.join("feed/state.json"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn backup_preserves_existing_output_modes_and_creates_private_dir() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let config_dir = dir.path().join("cfg");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&config_dir).unwrap();
        fs::create_dir_all(&data_dir).unwrap();
        fs::set_permissions(&data_dir, fs::Permissions::from_mode(0o755)).unwrap();
        let config_path = config_dir.join("config.toml");
        ConfigStore::save_atomic(&config_path, &Config::example()).unwrap();
        // Existing 0755 output parent remains 0755.
        let output_parent = dir.path().join("existing-output-755");
        fs::create_dir(&output_parent).unwrap();
        fs::set_permissions(&output_parent, fs::Permissions::from_mode(0o755)).unwrap();
        let output = output_parent.join("manual-backup.tar.gz");
        create_backup(&config_path, &data_dir, Some(&output)).unwrap();
        assert_eq!(
            fs::metadata(&output_parent).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(output.is_file());
        // Pre-existing 0755 backups dir remains 0755.
        let backups_dir = data_dir.join("backups");
        fs::create_dir(&backups_dir).unwrap();
        fs::set_permissions(&backups_dir, fs::Permissions::from_mode(0o755)).unwrap();
        create_backup(&config_path, &data_dir, None).unwrap();
        assert_eq!(
            fs::metadata(&backups_dir).unwrap().permissions().mode() & 0o777,
            0o755
        );
        // Fresh managed data/backups dirs are created 0700.
        let fresh_data = dir.path().join("fresh-data");
        let fresh = create_backup(&config_path, &fresh_data, None).unwrap();
        assert!(fresh.path.starts_with(fresh_data.join("backups")));
        assert_eq!(
            fs::metadata(&fresh_data).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(fresh_data.join("backups"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    #[test]
    fn restore_conflict_modes_for_profiles_and_feed() {
        let (dir, _config_path, data_dir, backup) = setup_backup();
        create_backup(&_config_path, &data_dir, Some(&backup)).unwrap();

        let target_config_dir = dir.path().join("target-config");
        fs::create_dir_all(&target_config_dir).unwrap();
        let target_config_path = target_config_dir.join("config.toml");
        let target_data_dir = dir.path().join("target-data");
        // Local config has a different default profile and modified cabinet
        // with distinct EDID match set so rename can import a valid profile.
        let mut local = example_config_with("local", "local-sink");
        // Add a distinct second local profile and make it the default.
        let mut second = Config::example().profiles.get("cabinet").unwrap().clone();
        for (index, display) in second.displays.iter_mut().enumerate() {
            let digest = Sha256::digest(format!("second-display-{index}").as_bytes());
            display.id = format!("edid:sha256:{}", encode_hex(&digest));
        }
        second.match_displays = second.displays.iter().map(|d| d.id.clone()).collect();
        local.profiles.insert("local-default".to_string(), second);
        local.preferences.default_profile = "local-default".to_string();
        ConfigStore::save_atomic(&target_config_path, &local).unwrap();
        fs::create_dir_all(target_data_dir.join("feed/provenance")).unwrap();
        fs::write(target_data_dir.join("feed/state.json"), b"{\"local\":true}").unwrap();

        // Default fail mode reports conflicts without partial changes.
        let error = restore_backup(
            &backup,
            &target_config_path,
            &target_data_dir,
            RestoreConflictMode::Fail,
        )
        .unwrap_err();
        assert!(error.to_string().contains("conflict"), "{error}");
        assert!(Config::load_strict(&target_config_path).is_ok());
        assert_eq!(
            Config::load_strict(&target_config_path)
                .unwrap()
                .preferences
                .default_profile,
            "local-default"
        );
        assert_eq!(
            fs::read_to_string(target_data_dir.join("feed/state.json")).unwrap(),
            "{\"local\":true}"
        );

        // Rename imports the conflicting backup profile under -restored while
        // preserving local default and existing feed state.
        let renamed = restore_backup(
            &backup,
            &target_config_path,
            &target_data_dir,
            RestoreConflictMode::Rename,
        )
        .unwrap();
        assert!(renamed.config.written);
        assert!(renamed.config.default_profile_preserved);
        assert_eq!(
            renamed.config.default_profile.as_deref(),
            Some("local-default")
        );
        assert!(renamed
            .config
            .profiles_renamed
            .iter()
            .any(|rename| rename.from == "cabinet" && rename.to == "cabinet-restored"));
        let merged = Config::load_strict(&target_config_path).unwrap();
        assert!(merged.profiles.contains_key("cabinet-restored"));
        assert!(merged.profiles.contains_key("local-default"));
        assert_eq!(merged.preferences.default_profile, "local-default");
        assert!(!renamed.feed.state_written);
        assert!(renamed
            .feed
            .skipped_conflicts
            .contains(&"feed/state.json".to_string()));
        assert_eq!(
            fs::read_to_string(target_data_dir.join("feed/state.json")).unwrap(),
            "{\"local\":true}"
        );

        // Overwrite replaces configuration and feed metadata.
        let overwritten = restore_backup(
            &backup,
            &target_config_path,
            &target_data_dir,
            RestoreConflictMode::Overwrite,
        )
        .unwrap();
        assert!(overwritten.config.written);
        assert_eq!(
            overwritten.config.default_profile.as_deref(),
            Some("cabinet")
        );
        assert!(!overwritten.config.default_profile_preserved);
        assert!(overwritten.feed.state_written);
        assert!(fs::read_to_string(target_data_dir.join("feed/state.json"))
            .unwrap()
            .contains("policy_accepted"));
    }

    #[test]
    fn restore_rejects_traversal_symlink_unknown_members_and_bad_hash() {
        let dir = tempfile::tempdir().unwrap();
        let target_config = dir.path().join("cfg/config.toml");
        let target_data = dir.path().join("data");

        // Path traversal member.
        let traversal =
            write_raw_tar_gz(&[("../escape".to_string(), b"x".to_vec(), b'0')]).unwrap();
        let path = dir.path().join("traversal.tar.gz");
        fs::write(&path, traversal).unwrap();
        assert!(restore_backup(
            &path,
            &target_config,
            &target_data,
            RestoreConflictMode::Fail
        )
        .is_err());

        // Archive with .info member.
        let info = write_raw_tar_gz(&[
            ("manifest.json".to_string(), b"{}".to_vec(), b'0'),
            ("library/.info".to_string(), b"x".to_vec(), b'0'),
        ])
        .unwrap();
        let info_path = dir.path().join("info.tar.gz");
        fs::write(&info_path, info).unwrap();
        assert!(restore_backup(
            &info_path,
            &target_config,
            &target_data,
            RestoreConflictMode::Fail
        )
        .is_err());

        // Tampered hash in a valid-looking archive.
        let mut entries = vec![ArchiveEntry {
            name: "config.toml".to_string(),
            data: b"schema = 1\n".to_vec(),
        }];
        let manifest = json!({
            "schema": 1,
            "created_at": "2026-12-18T00:00:00Z",
            "plin_version": "0.1.0-alpha.1",
            "contents": [{"path": "config.toml", "kind": "config", "size_bytes": 11, "sha256": "0".repeat(64)}],
            "known_content_paths": []
        });
        entries.push(ArchiveEntry {
            name: "manifest.json".to_string(),
            data: serde_json::to_vec(&manifest).unwrap(),
        });
        let bytes = write_tar_gz(&entries).unwrap();
        let bad_path = dir.path().join("badhash.tar.gz");
        fs::write(&bad_path, bytes).unwrap();
        let error = restore_backup(
            &bad_path,
            &target_config,
            &target_data,
            RestoreConflictMode::Fail,
        )
        .unwrap_err();
        assert!(error.to_string().contains("hash"), "{error}");
    }

    #[test]
    fn restore_rejects_symlink_member_created_externally() {
        let dir = tempfile::tempdir().unwrap();
        let archive = write_raw_tar_gz(&[
            ("manifest.json".to_string(), b"{}".to_vec(), b'0'),
            ("config.toml".to_string(), Vec::new(), b'2'),
        ])
        .unwrap();
        let path = dir.path().join("symlink.tar.gz");
        fs::write(&path, archive).unwrap();
        let error = restore_backup(
            &path,
            &dir.path().join("cfg/config.toml"),
            &dir.path().join("data"),
            RestoreConflictMode::Fail,
        )
        .unwrap_err();
        assert!(error.to_string().contains("regular file"), "{error}");
    }
}
