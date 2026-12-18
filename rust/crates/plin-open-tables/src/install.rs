//! Feed opt-in state, locked staged atomic install, provenance records, and
//! safe uninstall under `<data_dir>/feed/` and `<data_dir>/library/open-tables/`.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::download::{verify_regular_file, DownloadContext};
use crate::encoding::{encode_lower_hex, is_lower_hex};
use crate::error::FeedError;
use crate::keys::TrustStore;
use crate::manifest::{classify_feed_id, validate_entry_id, Compatibility, Feed};
use crate::policy::{
    download_filename_from_url, validate_download_url, validate_payload_filename, PayloadKind,
};

pub const FEED_STATE_SCHEMA: u32 = 1;
const STATE_FILE: &str = "state.json";
const INSTALLED_FILE: &str = "installed.json";
const LOCK_FILE: &str = ".feed.lock";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Per-feed accepted version cursor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedCursor {
    pub feed_version: u64,
    pub manifest_sha256: String,
    pub accepted_at: String,
}

/// Persistent opt-in state under `<data_dir>/feed/state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeedState {
    pub schema: u32,
    pub enabled: bool,
    pub automation_enabled: bool,
    pub policy_accepted: bool,
    pub accepted_policy_at: Option<String>,
    #[serde(default)]
    pub feeds: BTreeMap<String, FeedCursor>,
}

impl Default for FeedState {
    fn default() -> Self {
        Self {
            schema: FEED_STATE_SCHEMA,
            enabled: false,
            automation_enabled: false,
            policy_accepted: false,
            accepted_policy_at: None,
            feeds: BTreeMap::new(),
        }
    }
}

/// One installed table entry under `<data_dir>/feed/installed.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstalledEntry {
    pub entry_id: String,
    pub title: String,
    pub feed_id: String,
    pub feed_version: u64,
    pub manifest_sha256: String,
    pub version: String,
    pub filename: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub installed_at: String,
    pub attribution: String,
    pub license: String,
}

/// Persistent installed-entry records under `<data_dir>/feed/installed.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstalledState {
    pub schema: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, InstalledEntry>,
}

impl Default for InstalledState {
    fn default() -> Self {
        Self {
            schema: FEED_STATE_SCHEMA,
            entries: BTreeMap::new(),
        }
    }
}

/// One file hash recorded in provenance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceFile {
    pub filename: String,
    pub role: String,
    pub sha256: String,
    pub size_bytes: u64,
}

/// Provenance and attribution record written atomically to
/// `<data_dir>/feed/provenance/<entry-id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProvenanceRecord {
    pub schema: u32,
    pub entry_id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub version: String,
    pub feed_id: String,
    pub feed_version: u64,
    pub manifest_sha256: String,
    pub installed_at: String,
    pub attribution: String,
    pub license: String,
    pub license_url: String,
    pub evidence_url: String,
    pub source_url: String,
    pub download_url: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub rom_free: bool,
    pub automation_allowed: bool,
    pub redistribution_allowed: bool,
    pub third_party_assets_cleared: bool,
    pub compatibility: Compatibility,
    pub files: Vec<ProvenanceFile>,
}

/// Read-only status snapshot for `plin feed status`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FeedStatus {
    pub schema: u32,
    pub enabled: bool,
    pub automation_enabled: bool,
    pub policy_accepted: bool,
    pub accepted_policy_at: Option<String>,
    pub last_feeds: BTreeMap<String, FeedCursor>,
    pub installed: Vec<InstalledEntry>,
}

/// Result of a successful install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstallOutcome {
    pub entry_id: String,
    pub feed_id: String,
    pub feed_version: u64,
    pub manifest_sha256: String,
    pub version: String,
    pub filename: String,
    pub path: PathBuf,
    pub provenance_path: PathBuf,
    pub installed_at: String,
    pub sha256: String,
    pub size_bytes: u64,
    pub attribution: String,
    pub license: String,
}

/// Result of a successful uninstall.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UninstallOutcome {
    pub entry_id: String,
    pub removed_path: PathBuf,
    pub removed_provenance: Option<PathBuf>,
}

/// Feed store rooted at a Plin data directory (`$XDG_DATA_HOME/plin`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedStore {
    data_dir: PathBuf,
}

impl FeedStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn feed_dir(&self) -> PathBuf {
        self.data_dir.join("feed")
    }

    pub fn staging_dir(&self) -> PathBuf {
        self.feed_dir().join("staging")
    }

    pub fn provenance_dir(&self) -> PathBuf {
        self.feed_dir().join("provenance")
    }

    pub fn state_file(&self) -> PathBuf {
        self.feed_dir().join(STATE_FILE)
    }

    pub fn installed_file(&self) -> PathBuf {
        self.feed_dir().join(INSTALLED_FILE)
    }

    pub fn library_root(&self) -> PathBuf {
        self.data_dir.join("library").join("open-tables")
    }

    pub fn entry_dir(&self, entry_id: &str) -> PathBuf {
        self.library_root().join(entry_id)
    }

    pub fn provenance_path(&self, entry_id: &str) -> PathBuf {
        self.provenance_dir().join(format!("{entry_id}.json"))
    }

    /// Reads state without creating or modifying any files. Missing state is
    /// the default disabled state.
    pub fn state(&self) -> Result<FeedState, FeedError> {
        self.read_state()
    }

    /// Reads installed records without creating or modifying any files.
    pub fn installed(&self) -> Result<InstalledState, FeedError> {
        self.read_installed()
    }

    /// Read-only status snapshot; no network and no writes.
    pub fn status(&self) -> Result<FeedStatus, FeedError> {
        let state = self.read_state()?;
        let installed = self.read_installed()?;
        Ok(FeedStatus {
            schema: FEED_STATE_SCHEMA,
            enabled: state.enabled,
            automation_enabled: state.automation_enabled,
            policy_accepted: state.policy_accepted,
            accepted_policy_at: state.accepted_policy_at,
            last_feeds: state.feeds,
            installed: installed.entries.into_values().collect(),
        })
    }

    /// Explicit opt-in. Requires `accept_policy = true`.
    pub fn enable(&self, accept_policy: bool, automation: bool) -> Result<FeedState, FeedError> {
        if !accept_policy {
            return Err(FeedError::PolicyNotAccepted);
        }
        self.ensure_data_and_feed_dirs()?;
        let _lock = FeedLock::acquire(&self.feed_dir())?;
        let mut state = self.read_state()?;
        let now = now_rfc3339();
        state.schema = FEED_STATE_SCHEMA;
        state.enabled = true;
        state.automation_enabled = automation;
        state.policy_accepted = true;
        state.accepted_policy_at = Some(now);
        self.write_state(&state)?;
        let _ = self.cleanup_staging_locked();
        Ok(state)
    }

    /// Turns the feed off; installed entries and version cursors are retained.
    pub fn disable(&self) -> Result<FeedState, FeedError> {
        if !self.feed_dir().exists() {
            return Ok(FeedState::default());
        }
        self.check_feed_dir_safe()?;
        let _lock = FeedLock::acquire(&self.feed_dir())?;
        let mut state = self.read_state()?;
        state.schema = FEED_STATE_SCHEMA;
        state.enabled = false;
        state.automation_enabled = false;
        state.policy_accepted = false;
        state.accepted_policy_at = None;
        self.write_state(&state)?;
        Ok(state)
    }

    /// Removes all stale staging directories. Install/uninstall also perform
    /// this cleanup under the feed lock.
    pub fn cleanup_stale_staging(&self) -> Result<usize, FeedError> {
        if !self.feed_dir().exists() {
            return Ok(0);
        }
        self.check_feed_dir_safe()?;
        let _lock = FeedLock::acquire(&self.feed_dir())?;
        self.cleanup_staging_locked()
    }

    /// Validates, downloads, verifies, and atomically activates an entry.
    pub fn install(
        &self,
        manifest_path: &Path,
        entry_id: &str,
        context: &DownloadContext<'_>,
        trust: &TrustStore,
        auto: bool,
    ) -> Result<InstallOutcome, FeedError> {
        validate_entry_id(entry_id)?;
        // Check opt-in before touching the filesystem or network.
        let initial_state = self.read_state()?;
        if !initial_state.enabled {
            return Err(FeedError::FeedDisabled);
        }
        if auto && !initial_state.automation_enabled {
            return Err(FeedError::AutomationDisabled);
        }

        self.ensure_data_and_feed_dirs()?;
        let _lock = FeedLock::acquire(&self.feed_dir())?;
        let mut state = self.read_state()?;
        if !state.enabled {
            return Err(FeedError::FeedDisabled);
        }
        if auto && !state.automation_enabled {
            return Err(FeedError::AutomationDisabled);
        }
        // Under the exclusive lock, every pre-existing staging entry is stale.
        let _ = self.cleanup_staging_locked()?;
        self.ensure_staging_dir()?;

        let manifest_bytes = crate::manifest::read_manifest_bytes(manifest_path, context.limits)?;
        let manifest_sha256 = encode_lower_hex(&Sha256::digest(&manifest_bytes));
        let feed = Feed::from_json_bytes(&manifest_bytes, context.limits)?;
        feed.verify(trust, context.policy, context.limits)?;
        let entry = feed
            .entry(entry_id)
            .ok_or_else(|| FeedError::EntryNotFound {
                id: entry_id.to_string(),
            })?
            .clone();

        if let Some(cursor) = state.feeds.get(&feed.feed_id) {
            if feed.feed_version < cursor.feed_version {
                return Err(FeedError::FeedVersionRollback {
                    feed_id: feed.feed_id.clone(),
                    accepted: cursor.feed_version,
                    offered: feed.feed_version,
                });
            }
            if feed.feed_version == cursor.feed_version && manifest_sha256 != cursor.manifest_sha256
            {
                return Err(FeedError::FeedVersionConflict {
                    feed_id: feed.feed_id.clone(),
                    version: feed.feed_version,
                });
            }
        }

        let mut installed = self.read_installed()?;
        let existing = installed.entries.get(entry_id).cloned();
        if let Some(installed_entry) = &existing {
            let installed_version =
                semver::Version::parse(&installed_entry.version).map_err(|error| {
                    FeedError::InvalidState {
                        message: format!(
                            "installed entry `{entry_id}` has invalid version: {error}"
                        ),
                    }
                })?;
            let offered_version = semver::Version::parse(&entry.version).map_err(|error| {
                FeedError::ManifestInvalid {
                    field: format!("entries.{entry_id}.version"),
                    message: format!("invalid semver: {error}"),
                }
            })?;
            if offered_version <= installed_version {
                return Err(FeedError::VersionNotGreater {
                    entry_id: entry_id.to_string(),
                    installed: installed_entry.version.clone(),
                    offered: entry.version.clone(),
                });
            }
        }

        let _ = validate_download_url(&entry.download_url, context.policy)?;
        let filename = download_filename_from_url(&entry.download_url)?;
        if validate_payload_filename(&filename)? != PayloadKind::Vpx {
            return Err(FeedError::PayloadFilenameRejected {
                name: filename,
                reason: "table payload must be `.vpx`".to_string(),
            });
        }

        // Check library path safety and existing destination before download.
        self.check_library_chain(false)?;
        let entry_dir = self.entry_dir(entry_id);
        let final_path = entry_dir.join(&filename);
        let entry_exists = match fs::symlink_metadata(&entry_dir) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected { path: entry_dir });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::DestinationExists { path: entry_dir });
                }
                if existing.is_none() {
                    // A fresh install may preserve a pre-existing `.info`
                    // sentinel owned by VPinFE, but rejects any other existing
                    // destination content.
                    let entries = fs::read_dir(&entry_dir)
                        .map_err(|source| FeedError::io(&entry_dir, source))?;
                    let mut saw_info = false;
                    for entry in entries {
                        let entry = entry.map_err(|source| FeedError::io(&entry_dir, source))?;
                        let name = entry.file_name();
                        if name != ".info" {
                            return Err(FeedError::DestinationExists { path: entry_dir });
                        }
                        let info_path = entry.path();
                        let info_meta = fs::symlink_metadata(&info_path)
                            .map_err(|source| FeedError::io(&info_path, source))?;
                        if info_meta.file_type().is_symlink() {
                            return Err(FeedError::SymlinkRejected { path: info_path });
                        }
                        if !info_meta.file_type().is_file() {
                            return Err(FeedError::UnsafePath {
                                path: info_path,
                                reason: ".info sentinel is not a regular file".to_string(),
                            });
                        }
                        saw_info = true;
                    }
                    if !saw_info {
                        return Err(FeedError::DestinationExists { path: entry_dir });
                    }
                }
                true
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                if let Some(installed_entry) = &existing {
                    return Err(FeedError::InvalidState {
                        message: format!(
                            "installed entry `{}` is missing its library directory {}",
                            installed_entry.entry_id,
                            entry_dir.display()
                        ),
                    });
                }
                false
            }
            Err(source) => return Err(FeedError::io(&entry_dir, source)),
        };
        if let Some(installed_entry) = &existing {
            let old_path = entry_dir.join(&installed_entry.filename);
            match fs::symlink_metadata(&old_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected { path: old_path });
                    }
                    if !metadata.file_type().is_file() {
                        return Err(FeedError::UnsafePath {
                            path: old_path,
                            reason: "installed table path is not a regular file".to_string(),
                        });
                    }
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FeedError::io(&old_path, source)),
            }
            if installed_entry.filename != filename {
                match fs::symlink_metadata(&final_path) {
                    Ok(metadata) => {
                        if metadata.file_type().is_symlink() {
                            return Err(FeedError::SymlinkRejected { path: final_path });
                        }
                        return Err(FeedError::DestinationExists { path: final_path });
                    }
                    Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                    Err(source) => return Err(FeedError::io(&final_path, source)),
                }
            }
        } else {
            match fs::symlink_metadata(&final_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected { path: final_path });
                    }
                    return Err(FeedError::DestinationExists { path: final_path });
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FeedError::io(&final_path, source)),
            }
        }
        let provenance_path = self.provenance_path(entry_id);
        if existing.is_none() {
            match fs::symlink_metadata(&provenance_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected {
                            path: provenance_path,
                        });
                    }
                    return Err(FeedError::DestinationExists {
                        path: provenance_path,
                    });
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FeedError::io(&provenance_path, source)),
            }
        }
        if existing.is_some() {
            match fs::symlink_metadata(&provenance_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected {
                            path: provenance_path,
                        });
                    }
                    if !metadata.file_type().is_file() {
                        return Err(FeedError::UnsafePath {
                            path: provenance_path,
                            reason: "provenance path is not a regular file".to_string(),
                        });
                    }
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FeedError::io(&provenance_path, source)),
            }
        }

        // Private staging directory with unique name and 0700 permissions.
        let staging = self.create_staging_dir()?;
        let staged_file = staging.path().join(&filename);
        let downloaded = context.download_entry(&entry, &staged_file)?;
        if downloaded.filename != filename
            || downloaded.size_bytes != entry.size_bytes
            || downloaded.sha256 != entry.sha256
        {
            return Err(FeedError::ChecksumMismatch {
                expected: entry.sha256.clone(),
                actual: downloaded.sha256,
            });
        }
        let (verified_size, verified_sha) = verify_regular_file(&staged_file)?;
        if verified_size != entry.size_bytes {
            return Err(FeedError::SizeMismatch {
                expected: entry.size_bytes,
                actual: verified_size,
            });
        }
        if verified_sha != entry.sha256 {
            return Err(FeedError::ChecksumMismatch {
                expected: entry.sha256.clone(),
                actual: verified_sha,
            });
        }

        // Create library directory chain safely and prepare atomic file
        // activation. Existing `.info` files (owned by VPinFE) are never
        // rewritten or removed.
        self.check_library_chain(true)?;
        let library_root = self.library_root();
        let mut dir_cleanup = EmptyDirCleanup::new();
        if !entry_exists {
            create_dir_mode(&entry_dir, 0o755)?;
            let _ = set_dir_mode(&entry_dir, 0o755);
            dir_cleanup.arm(entry_dir.clone());
        }
        let incoming = unique_path(&entry_dir, &format!(".incoming-{filename}"))?;
        move_verified_file(&staged_file, &incoming, entry.size_bytes, &entry.sha256)?;
        let mut incoming_cleanup = FileCleanup::new();
        incoming_cleanup.arm(incoming.clone());
        let (activation_size, activation_sha) = verify_regular_file(&incoming)?;
        if activation_size != entry.size_bytes || activation_sha != entry.sha256 {
            return Err(FeedError::ChecksumMismatch {
                expected: entry.sha256.clone(),
                actual: activation_sha,
            });
        }
        set_file_mode(&incoming, 0o644)?;

        let installed_at = now_rfc3339();
        let relative_path = format!("library/open-tables/{entry_id}/{filename}");
        let new_installed_entry = InstalledEntry {
            entry_id: entry_id.to_string(),
            title: entry.title.clone(),
            feed_id: feed.feed_id.clone(),
            feed_version: feed.feed_version,
            manifest_sha256: manifest_sha256.clone(),
            version: entry.version.clone(),
            filename: filename.clone(),
            relative_path,
            sha256: entry.sha256.clone(),
            size_bytes: entry.size_bytes,
            installed_at: installed_at.clone(),
            attribution: entry.attribution.clone(),
            license: entry.license.clone(),
        };
        let provenance = ProvenanceRecord {
            schema: FEED_STATE_SCHEMA,
            entry_id: entry_id.to_string(),
            title: entry.title.clone(),
            authors: entry.authors.clone(),
            version: entry.version.clone(),
            feed_id: feed.feed_id.clone(),
            feed_version: feed.feed_version,
            manifest_sha256: manifest_sha256.clone(),
            installed_at: installed_at.clone(),
            attribution: entry.attribution.clone(),
            license: entry.license.clone(),
            license_url: entry.license_url.clone(),
            evidence_url: entry.evidence_url.clone(),
            source_url: entry.source_url.clone(),
            download_url: entry.download_url.clone(),
            sha256: entry.sha256.clone(),
            size_bytes: entry.size_bytes,
            rom_free: entry.rom_free,
            automation_allowed: entry.automation_allowed,
            redistribution_allowed: entry.redistribution_allowed,
            third_party_assets_cleared: entry.third_party_assets_cleared,
            compatibility: entry.compatibility.clone(),
            files: vec![ProvenanceFile {
                filename: filename.clone(),
                role: "table".to_string(),
                sha256: entry.sha256.clone(),
                size_bytes: entry.size_bytes,
            }],
        };

        let previous_installed_bytes = read_optional_file(&self.installed_file())?;
        let previous_state_bytes = read_optional_file(&self.state_file())?;
        let previous_provenance_bytes = read_optional_file(&provenance_path)?;

        installed
            .entries
            .insert(entry_id.to_string(), new_installed_entry);
        state.feeds.insert(
            feed.feed_id.clone(),
            FeedCursor {
                feed_version: feed.feed_version,
                manifest_sha256: manifest_sha256.clone(),
                accepted_at: installed_at.clone(),
            },
        );
        let installed_bytes = json_bytes(&installed)?;
        let state_bytes = json_bytes(&state)?;
        let provenance_bytes = json_bytes(&provenance)?;

        // Atomically activate the verified file into the entry directory.
        // When updating the same filename, preserve the previous file as a
        // hidden backup until all metadata writes commit so rollback works.
        let old_path = existing
            .as_ref()
            .map(|installed_entry| entry_dir.join(&installed_entry.filename));
        let same_name = old_path.as_deref() == Some(final_path.as_path());
        let mut backup_file: Option<PathBuf> = None;
        if same_name {
            match fs::symlink_metadata(&final_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected { path: final_path });
                    }
                    if !metadata.file_type().is_file() {
                        return Err(FeedError::UnsafePath {
                            path: final_path.clone(),
                            reason: "destination table path is not a regular file".to_string(),
                        });
                    }
                    let backup = unique_path(&entry_dir, &format!(".backup-{filename}"))?;
                    fs::rename(&final_path, &backup)
                        .map_err(|source| FeedError::io(&final_path, source))?;
                    backup_file = Some(backup);
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(FeedError::io(&final_path, source)),
            }
        }
        let rename_result = ensure_absent(&final_path).and_then(|_| {
            fs::rename(&incoming, &final_path).map_err(|source| FeedError::io(&final_path, source))
        });
        if let Err(error) = rename_result {
            if let Some(backup) = &backup_file {
                let _ = fs::rename(backup, &final_path);
            }
            return Err(error);
        }
        incoming_cleanup.disarm();
        fsync_dir(&entry_dir);
        fsync_dir(&library_root);
        let old_file_to_remove = old_path.filter(|path| path != &final_path);

        let write_result = (|| -> Result<(), FeedError> {
            self.ensure_provenance_dir()?;
            write_bytes_atomic(&provenance_path, &provenance_bytes)?;
            write_bytes_atomic(&self.installed_file(), &installed_bytes)?;
            write_bytes_atomic(&self.state_file(), &state_bytes)?;
            Ok(())
        })();
        if let Err(error) = write_result {
            // Roll back metadata files and the activated file.
            let _ = restore_optional_file(&self.state_file(), previous_state_bytes.as_deref());
            let _ =
                restore_optional_file(&self.installed_file(), previous_installed_bytes.as_deref());
            let _ = restore_optional_file(&provenance_path, previous_provenance_bytes.as_deref());
            let _ = fs::remove_file(&final_path);
            if let Some(backup) = &backup_file {
                let _ = fs::rename(backup, &final_path);
            }
            return Err(error);
        }
        if let Some(backup) = backup_file {
            let _ = fs::remove_file(backup);
        }
        if let Some(old_path) = old_file_to_remove {
            if let Err(source) = fs::remove_file(&old_path) {
                if source.kind() != io::ErrorKind::NotFound {
                    return Err(FeedError::io(&old_path, source));
                }
            }
        }
        dir_cleanup.disarm();
        drop(staging);
        Ok(InstallOutcome {
            entry_id: entry_id.to_string(),
            feed_id: feed.feed_id.clone(),
            feed_version: feed.feed_version,
            manifest_sha256,
            version: entry.version.clone(),
            filename,
            path: final_path,
            provenance_path,
            installed_at,
            sha256: entry.sha256,
            size_bytes: entry.size_bytes,
            attribution: entry.attribution,
            license: entry.license,
        })
    }

    /// Removes installed files and provenance, enabling downgrade/reinstall.
    pub fn uninstall(&self, entry_id: &str) -> Result<UninstallOutcome, FeedError> {
        validate_entry_id(entry_id)?;
        if !self.feed_dir().exists() {
            return Err(FeedError::EntryNotInstalled {
                id: entry_id.to_string(),
            });
        }
        self.check_feed_dir_safe()?;
        let _lock = FeedLock::acquire(&self.feed_dir())?;
        let _ = self.cleanup_staging_locked()?;
        let mut installed = self.read_installed()?;
        let Some(record) = installed.entries.get(entry_id).cloned() else {
            return Err(FeedError::EntryNotInstalled {
                id: entry_id.to_string(),
            });
        };
        validate_installed_entry(&record)?;
        self.check_library_chain(false)?;
        let entry_dir = self.entry_dir(entry_id);
        let table_path = entry_dir.join(&record.filename);
        let provenance_path = self.provenance_path(entry_id);
        let (dir_exists, file_exists, prov_exists) =
            self.validate_uninstall_paths(&entry_dir, &table_path, &provenance_path)?;

        let library_root = self.library_root();
        let mut quarantine_file: Option<PathBuf> = None;
        let mut quarantine_prov: Option<PathBuf> = None;
        if file_exists {
            let path = unique_path(&entry_dir, &format!(".remove-{}", record.filename))?;
            fs::rename(&table_path, &path).map_err(|source| FeedError::io(&table_path, source))?;
            quarantine_file = Some(path);
        }
        if prov_exists {
            let dir = self.provenance_dir();
            let path = unique_path(&dir, &format!(".remove-{entry_id}"))?;
            if let Err(error) = fs::rename(&provenance_path, &path) {
                if let Some(q) = &quarantine_file {
                    let _ = fs::rename(q, &table_path);
                }
                return Err(FeedError::io(&provenance_path, error));
            }
            quarantine_prov = Some(path);
        }
        installed.entries.remove(entry_id);
        let bytes = json_bytes(&installed)?;
        if let Err(error) = write_bytes_atomic(&self.installed_file(), &bytes) {
            if let Some(q) = &quarantine_file {
                let _ = fs::rename(q, &table_path);
            }
            if let Some(q) = &quarantine_prov {
                let _ = fs::rename(q, &provenance_path);
            }
            return Err(error);
        }
        if let Some(q) = quarantine_file {
            fs::remove_file(&q).map_err(|source| FeedError::io(&q, source))?;
        }
        if let Some(q) = quarantine_prov {
            fs::remove_file(&q).map_err(|source| FeedError::io(&q, source))?;
        }
        // Remove the entry directory only if it is now empty; preserve
        // VPinFE-owned `.info` and any other user/manager files.
        if dir_exists {
            if let Err(source) = fs::remove_dir(&entry_dir) {
                if source.kind() != io::ErrorKind::NotFound && source.raw_os_error() != Some(39) {
                    return Err(FeedError::io(&entry_dir, source));
                }
            }
        }
        fsync_dir(&library_root);
        Ok(UninstallOutcome {
            entry_id: entry_id.to_string(),
            removed_path: entry_dir,
            removed_provenance: prov_exists.then_some(provenance_path),
        })
    }

    fn validate_uninstall_paths(
        &self,
        entry_dir: &Path,
        table_path: &Path,
        provenance_path: &Path,
    ) -> Result<(bool, bool, bool), FeedError> {
        let dir_exists = match fs::symlink_metadata(entry_dir) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected {
                        path: entry_dir.to_path_buf(),
                    });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::UnsafePath {
                        path: entry_dir.to_path_buf(),
                        reason: "installed entry path is not a directory".to_string(),
                    });
                }
                true
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => false,
            Err(source) => return Err(FeedError::io(entry_dir, source)),
        };
        let file_exists = if dir_exists {
            match fs::symlink_metadata(table_path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected {
                            path: table_path.to_path_buf(),
                        });
                    }
                    if !metadata.file_type().is_file() {
                        return Err(FeedError::UnsafePath {
                            path: table_path.to_path_buf(),
                            reason: "installed table path is not a regular file".to_string(),
                        });
                    }
                    true
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => false,
                Err(source) => return Err(FeedError::io(table_path, source)),
            }
        } else {
            false
        };
        let prov_exists = match fs::symlink_metadata(provenance_path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected {
                        path: provenance_path.to_path_buf(),
                    });
                }
                if !metadata.file_type().is_file() {
                    return Err(FeedError::UnsafePath {
                        path: provenance_path.to_path_buf(),
                        reason: "provenance path is not a regular file".to_string(),
                    });
                }
                true
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => false,
            Err(source) => return Err(FeedError::io(provenance_path, source)),
        };
        if prov_exists {
            if let Some(parent) = provenance_path.parent() {
                check_optional_dir_no_symlink(parent)?;
            }
        }
        Ok((dir_exists, file_exists, prov_exists))
    }

    fn read_state(&self) -> Result<FeedState, FeedError> {
        self.check_feed_dir_safe()?;
        let Some(bytes) = read_optional_file(&self.state_file())? else {
            return Ok(FeedState::default());
        };
        let state: FeedState =
            serde_json::from_slice(&bytes).map_err(|error| FeedError::InvalidState {
                message: format!("state file is invalid: {error}"),
            })?;
        if state.schema != FEED_STATE_SCHEMA {
            return Err(FeedError::InvalidState {
                message: format!("unsupported state schema {}", state.schema),
            });
        }
        for (feed_id, cursor) in &state.feeds {
            classify_feed_id(feed_id)?;
            if cursor.feed_version == 0 {
                return Err(FeedError::InvalidState {
                    message: format!("feed `{feed_id}` has zero feed_version"),
                });
            }
            if !is_lower_hex(&cursor.manifest_sha256, 32) {
                return Err(FeedError::InvalidState {
                    message: format!("feed `{feed_id}` cursor has invalid manifest digest"),
                });
            }
        }
        Ok(state)
    }

    fn read_installed(&self) -> Result<InstalledState, FeedError> {
        self.check_feed_dir_safe()?;
        let Some(bytes) = read_optional_file(&self.installed_file())? else {
            return Ok(InstalledState::default());
        };
        let installed: InstalledState =
            serde_json::from_slice(&bytes).map_err(|error| FeedError::InvalidState {
                message: format!("installed file is invalid: {error}"),
            })?;
        if installed.schema != FEED_STATE_SCHEMA {
            return Err(FeedError::InvalidState {
                message: format!("unsupported installed schema {}", installed.schema),
            });
        }
        for (key, entry) in &installed.entries {
            if key != &entry.entry_id {
                return Err(FeedError::InvalidState {
                    message: format!(
                        "installed entry key `{key}` does not match entry_id `{}`",
                        entry.entry_id
                    ),
                });
            }
            validate_installed_entry(entry)?;
        }
        Ok(installed)
    }

    fn write_state(&self, state: &FeedState) -> Result<(), FeedError> {
        let bytes = json_bytes(state)?;
        write_bytes_atomic(&self.state_file(), &bytes)
    }

    fn check_feed_dir_safe(&self) -> Result<(), FeedError> {
        check_optional_dir_no_symlink(&self.feed_dir())
    }

    fn ensure_data_and_feed_dirs(&self) -> Result<(), FeedError> {
        ensure_base_dir(&self.data_dir)?;
        let feed_dir = self.feed_dir();
        match fs::symlink_metadata(&feed_dir) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected { path: feed_dir });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::UnsafePath {
                        path: feed_dir,
                        reason: "feed path is not a directory".to_string(),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                create_dir_mode(&feed_dir, 0o700)?;
                let _ = set_dir_mode(&feed_dir, 0o700);
            }
            Err(source) => return Err(FeedError::io(&feed_dir, source)),
        }
        Ok(())
    }

    fn check_library_chain(&self, create: bool) -> Result<(), FeedError> {
        ensure_base_dir(&self.data_dir)?;
        let library = self.data_dir.join("library");
        let open_tables = library.join("open-tables");
        for (path, mode) in [(&library, 0o755), (&open_tables, 0o755)] {
            match fs::symlink_metadata(path) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(FeedError::SymlinkRejected { path: path.clone() });
                    }
                    if !metadata.file_type().is_dir() {
                        return Err(FeedError::UnsafePath {
                            path: path.clone(),
                            reason: "library path component is not a directory".to_string(),
                        });
                    }
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {
                    if create {
                        create_dir_mode(path, mode)?;
                    }
                }
                Err(source) => return Err(FeedError::io(path, source)),
            }
        }
        Ok(())
    }

    fn ensure_staging_dir(&self) -> Result<(), FeedError> {
        let staging = self.staging_dir();
        match fs::symlink_metadata(&staging) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected { path: staging });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::UnsafePath {
                        path: staging,
                        reason: "staging path is not a directory".to_string(),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                create_dir_mode(&staging, 0o700)?;
            }
            Err(source) => return Err(FeedError::io(&staging, source)),
        }
        let _ = set_dir_mode(&staging, 0o700);
        Ok(())
    }

    fn ensure_provenance_dir(&self) -> Result<(), FeedError> {
        let provenance = self.provenance_dir();
        match fs::symlink_metadata(&provenance) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected { path: provenance });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::UnsafePath {
                        path: provenance,
                        reason: "provenance path is not a directory".to_string(),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                create_dir_mode(&provenance, 0o700)?;
            }
            Err(source) => return Err(FeedError::io(&provenance, source)),
        }
        Ok(())
    }

    fn create_staging_dir(&self) -> Result<StagingGuard, FeedError> {
        let staging = self.staging_dir();
        self.ensure_staging_dir()?;
        for _ in 0..64 {
            let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = staging.join(format!(".install-{}-{counter}-{nanos}", std::process::id()));
            match create_dir_new_mode(&path, 0o700) {
                Ok(()) => return Ok(StagingGuard { path: Some(path) }),
                Err(source) if source.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(source) => return Err(FeedError::io(&path, source)),
            }
        }
        Err(FeedError::InvalidState {
            message: "could not allocate a unique staging directory".to_string(),
        })
    }

    fn cleanup_staging_locked(&self) -> Result<usize, FeedError> {
        let staging = self.staging_dir();
        match fs::symlink_metadata(&staging) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(FeedError::SymlinkRejected { path: staging });
                }
                if !metadata.file_type().is_dir() {
                    return Err(FeedError::UnsafePath {
                        path: staging,
                        reason: "staging path is not a directory".to_string(),
                    });
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(source) => return Err(FeedError::io(&staging, source)),
        }
        let mut removed = 0usize;
        for entry in fs::read_dir(&staging).map_err(|source| FeedError::io(&staging, source))? {
            let entry = entry.map_err(|source| FeedError::io(&staging, source))?;
            let path = entry.path();
            let metadata =
                fs::symlink_metadata(&path).map_err(|source| FeedError::io(&path, source))?;
            if metadata.file_type().is_dir() {
                fs::remove_dir_all(&path).map_err(|source| FeedError::io(&path, source))?;
            } else {
                fs::remove_file(&path).map_err(|source| FeedError::io(&path, source))?;
            }
            removed += 1;
        }
        Ok(removed)
    }
}

fn validate_installed_entry(entry: &InstalledEntry) -> Result<(), FeedError> {
    validate_entry_id(&entry.entry_id).map_err(|_| FeedError::InvalidState {
        message: format!("installed record has invalid entry id `{}`", entry.entry_id),
    })?;
    classify_feed_id(&entry.feed_id)?;
    semver::Version::parse(&entry.version).map_err(|error| FeedError::InvalidState {
        message: format!("installed record has invalid version: {error}"),
    })?;
    if validate_payload_filename(&entry.filename)? != PayloadKind::Vpx {
        return Err(FeedError::InvalidState {
            message: format!("installed record has unsafe filename `{}`", entry.filename),
        });
    }
    if !is_lower_hex(&entry.sha256, 32) || !is_lower_hex(&entry.manifest_sha256, 32) {
        return Err(FeedError::InvalidState {
            message: format!("installed record `{}` has invalid hashes", entry.entry_id),
        });
    }
    if entry.size_bytes == 0 {
        return Err(FeedError::InvalidState {
            message: format!("installed record `{}` has zero size", entry.entry_id),
        });
    }
    let expected_relative = format!("library/open-tables/{}/{}", entry.entry_id, entry.filename);
    if entry.relative_path != expected_relative {
        return Err(FeedError::InvalidState {
            message: format!(
                "installed record `{}` has unexpected relative path `{}`",
                entry.entry_id, entry.relative_path
            ),
        });
    }
    Ok(())
}

struct StagingGuard {
    path: Option<PathBuf>,
}

impl StagingGuard {
    fn path(&self) -> &Path {
        self.path.as_deref().expect("staging guard is armed")
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

struct FeedLock {
    path: PathBuf,
}

impl FeedLock {
    fn acquire(feed_dir: &Path) -> Result<Self, FeedError> {
        check_optional_dir_no_symlink(feed_dir)?;
        let path = feed_dir.join(LOCK_FILE);
        for _ in 0..2 {
            match open_new_lock_file(&path) {
                Ok(mut file) => {
                    let contents = format!("{}\n{}\n", std::process::id(), now_rfc3339());
                    let _ = file.write_all(contents.as_bytes());
                    let _ = file.sync_all();
                    return Ok(Self { path });
                }
                Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
                    let stale = fs::read_to_string(&path)
                        .ok()
                        .and_then(|contents| {
                            contents
                                .lines()
                                .next()
                                .and_then(|line| line.trim().parse::<u32>().ok())
                        })
                        .is_some_and(|pid| pid != std::process::id() && !process_exists(pid));
                    if stale {
                        match fs::remove_file(&path) {
                            Ok(()) => continue,
                            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                            Err(error) => return Err(FeedError::io(&path, error)),
                        }
                    }
                    return Err(FeedError::FeedBusy { path });
                }
                Err(source) => return Err(FeedError::io(&path, source)),
            }
        }
        Err(FeedError::FeedBusy { path })
    }
}

impl Drop for FeedLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn process_exists(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn open_new_lock_file(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn ensure_base_dir(path: &Path) -> Result<(), FeedError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(FeedError::SymlinkRejected {
                    path: path.to_path_buf(),
                });
            }
            if !metadata.file_type().is_dir() {
                return Err(FeedError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "data path is not a directory".to_string(),
                });
            }
            Ok(())
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => {
            fs::create_dir_all(path).map_err(|source| FeedError::io(path, source))?;
            let metadata =
                fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
            if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
                return Err(FeedError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "data path is not a directory".to_string(),
                });
            }
            Ok(())
        }
        Err(source) => Err(FeedError::io(path, source)),
    }
}

fn check_optional_dir_no_symlink(path: &Path) -> Result<(), FeedError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(FeedError::SymlinkRejected {
                    path: path.to_path_buf(),
                });
            }
            if !metadata.file_type().is_dir() {
                return Err(FeedError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "expected a directory".to_string(),
                });
            }
            Ok(())
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(FeedError::io(path, source)),
    }
}

fn create_dir_mode(path: &Path, mode: u32) -> Result<(), FeedError> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(mode);
    }
    let _ = mode;
    builder
        .create(path)
        .map_err(|source| FeedError::io(path, source))
}

fn create_dir_new_mode(path: &Path, mode: u32) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(mode);
    }
    let _ = mode;
    builder.create(path)
}

fn unique_path(parent: &Path, prefix: &str) -> Result<PathBuf, FeedError> {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    Ok(parent.join(format!("{prefix}-{}-{counter}-{nanos}", std::process::id())))
}

fn set_file_mode(path: &Path, mode: u32) -> Result<(), FeedError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|source| FeedError::io(path, source))?;
    }
    let _ = (path, mode);
    Ok(())
}

fn set_dir_mode(path: &Path, mode: u32) -> Result<(), FeedError> {
    set_file_mode(path, mode)
}

fn ensure_absent(path: &Path) -> Result<(), FeedError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(FeedError::DestinationExists {
            path: path.to_path_buf(),
        }),
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(FeedError::io(path, source)),
    }
}

fn move_verified_file(
    source: &Path,
    destination: &Path,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), FeedError> {
    let mut cleanup = FileCleanup::new();
    match fs::rename(source, destination) {
        Ok(()) => {
            cleanup.arm(destination.to_path_buf());
        }
        Err(error) if error.raw_os_error() == Some(18) => {
            // EXDEV: fall back to copy + fsync + verify.
            let mut input = File::open(source).map_err(|error| FeedError::io(source, error))?;
            let mut output = {
                let mut options = OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(destination) {
                    Ok(file) => file,
                    Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
                        return Err(FeedError::DestinationExists {
                            path: destination.to_path_buf(),
                        })
                    }
                    Err(source) => return Err(FeedError::io(destination, source)),
                }
            };
            cleanup.arm(destination.to_path_buf());
            io::copy(&mut input, &mut output)
                .map_err(|source| FeedError::io(destination, source))?;
            output
                .flush()
                .map_err(|source| FeedError::io(destination, source))?;
            output
                .sync_all()
                .map_err(|source| FeedError::io(destination, source))?;
            drop(output);
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            return Err(FeedError::DestinationExists {
                path: destination.to_path_buf(),
            })
        }
        Err(error) => return Err(FeedError::io(destination, error)),
    }
    let (size, sha) = verify_regular_file(destination)?;
    if size != expected_size {
        return Err(FeedError::SizeMismatch {
            expected: expected_size,
            actual: size,
        });
    }
    if sha != expected_sha256 {
        return Err(FeedError::ChecksumMismatch {
            expected: expected_sha256.to_string(),
            actual: sha,
        });
    }
    cleanup.disarm();
    let _ = fs::remove_file(source);
    Ok(())
}

struct EmptyDirCleanup {
    path: Option<PathBuf>,
}

impl EmptyDirCleanup {
    fn new() -> Self {
        Self { path: None }
    }

    fn arm(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for EmptyDirCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir(path);
        }
    }
}

struct FileCleanup {
    path: Option<PathBuf>,
}

impl FileCleanup {
    fn new() -> Self {
        Self { path: None }
    }

    fn arm(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for FileCleanup {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn fsync_dir(path: &Path) {
    if let Ok(directory) = File::open(path) {
        let _ = directory.sync_all();
    }
}

fn read_optional_file(path: &Path) -> Result<Option<Vec<u8>>, FeedError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(FeedError::SymlinkRejected {
                    path: path.to_path_buf(),
                });
            }
            if !metadata.file_type().is_file() {
                return Err(FeedError::UnsafePath {
                    path: path.to_path_buf(),
                    reason: "expected a regular file".to_string(),
                });
            }
            fs::read(path)
                .map(Some)
                .map_err(|source| FeedError::io(path, source))
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(FeedError::io(path, source)),
    }
}

fn restore_optional_file(path: &Path, previous: Option<&[u8]>) -> Result<(), FeedError> {
    match previous {
        Some(bytes) => write_bytes_atomic(path, bytes),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(source) => Err(FeedError::io(path, source)),
        },
    }
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), FeedError> {
    plin_core::atomic_write(path, bytes)?;
    Ok(())
}

fn json_bytes<T: Serialize>(value: &T) -> Result<Vec<u8>, FeedError> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|error| FeedError::InvalidState {
        message: format!("failed to serialize feed state JSON: {error}"),
    })?;
    bytes.push(b'\n');
    Ok(bytes)
}

fn now_rfc3339() -> String {
    plin_core::format_rfc3339_utc(plin_core::now_unix_seconds())
}
