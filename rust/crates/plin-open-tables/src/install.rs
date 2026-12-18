//! Feed opt-in state, locked staged atomic install, provenance records, and
//! safe uninstall under `<data_dir>/feed/` and `<data_dir>/library/open-tables/`.
//!
//! Security model: all Plin-managed directories are pinned with
//! `O_DIRECTORY | O_NOFOLLOW` file descriptors before downloads/activation;
//! all activation, provenance, state, and rollback operations use `*at`
//! syscalls against those pinned descriptors (`renameat`, `unlinkat`,
//! `openat`, `statat`, `fsync`). Directory identity is revalidated before
//! activation and metadata writes so a concurrently swapped symlink parent is
//! rejected without writing or deleting through the swapped path. The feed lock
//! is a persistent file protected by an advisory `flock`; the kernel releases
//! it on descriptor close/crash and the file is never unlinked.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::dirfs::{self, AdvisoryFileLock, PinnedDir};
use crate::download::DownloadContext;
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
        match self.open_existing_feed()? {
            Some((_data, feed)) => self.read_state_from(&feed),
            None => Ok(FeedState::default()),
        }
    }

    /// Reads installed records without creating or modifying any files.
    pub fn installed(&self) -> Result<InstalledState, FeedError> {
        match self.open_existing_feed()? {
            Some((_data, feed)) => self.read_installed_from(&feed),
            None => Ok(InstalledState::default()),
        }
    }

    /// Read-only status snapshot; no network and no writes.
    pub fn status(&self) -> Result<FeedStatus, FeedError> {
        match self.open_existing_feed()? {
            None => Ok(FeedStatus {
                schema: FEED_STATE_SCHEMA,
                enabled: false,
                automation_enabled: false,
                policy_accepted: false,
                accepted_policy_at: None,
                last_feeds: BTreeMap::new(),
                installed: Vec::new(),
            }),
            Some((_data, feed)) => {
                let state = self.read_state_from(&feed)?;
                let installed = self.read_installed_from(&feed)?;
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
        }
    }

    /// Explicit opt-in. Requires `accept_policy = true`.
    pub fn enable(&self, accept_policy: bool, automation: bool) -> Result<FeedState, FeedError> {
        if !accept_policy {
            return Err(FeedError::PolicyNotAccepted);
        }
        let (_data, feed) = self.ensure_data_and_feed_dirs()?;
        let _lock = AdvisoryFileLock::acquire(&feed, LOCK_FILE)?;
        let mut state = self.read_state_from(&feed)?;
        let now = now_rfc3339();
        state.schema = FEED_STATE_SCHEMA;
        state.enabled = true;
        state.automation_enabled = automation;
        state.policy_accepted = true;
        state.accepted_policy_at = Some(now);
        self.write_state_to(&feed, &state)?;
        let _ = self.cleanup_staging_locked(&feed);
        Ok(state)
    }

    /// Turns the feed off; installed entries and version cursors are retained.
    pub fn disable(&self) -> Result<FeedState, FeedError> {
        let Some((_data, feed)) = self.open_existing_feed()? else {
            return Ok(FeedState::default());
        };
        let _lock = AdvisoryFileLock::acquire(&feed, LOCK_FILE)?;
        let mut state = self.read_state_from(&feed)?;
        state.schema = FEED_STATE_SCHEMA;
        state.enabled = false;
        state.automation_enabled = false;
        state.policy_accepted = false;
        state.accepted_policy_at = None;
        self.write_state_to(&feed, &state)?;
        Ok(state)
    }

    /// Removes all stale staging directories. Install/uninstall also perform
    /// this cleanup under the feed lock.
    pub fn cleanup_stale_staging(&self) -> Result<usize, FeedError> {
        let Some((_data, feed)) = self.open_existing_feed()? else {
            return Ok(0);
        };
        let _lock = AdvisoryFileLock::acquire(&feed, LOCK_FILE)?;
        self.cleanup_staging_locked(&feed)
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
        let initial_state = self.state()?;
        if !initial_state.enabled {
            return Err(FeedError::FeedDisabled);
        }
        if auto && !initial_state.automation_enabled {
            return Err(FeedError::AutomationDisabled);
        }

        let (data_fd, feed_fd) = self.ensure_data_and_feed_dirs()?;
        let _lock = AdvisoryFileLock::acquire(&feed_fd, LOCK_FILE)?;
        let mut state = self.read_state_from(&feed_fd)?;
        if !state.enabled {
            return Err(FeedError::FeedDisabled);
        }
        if auto && !state.automation_enabled {
            return Err(FeedError::AutomationDisabled);
        }
        // Under the exclusive lock, every pre-existing staging entry is stale.
        let _ = self.cleanup_staging_locked(&feed_fd)?;
        feed_fd.ensure_child_dir("staging", 0o700)?;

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

        let mut installed = self.read_installed_from(&feed_fd)?;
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

        // Pin the library directory chain and lookup/create/open the entry
        // directory with no-follow descriptors *before* downloading. The
        // descriptors stay pinned across the download and activation.
        let library_fd = data_fd.ensure_child_dir("library", 0o755)?;
        let open_tables_fd = library_fd.ensure_child_dir("open-tables", 0o755)?;
        let mut entry_dir_cleanup: Option<EmptyEntryDirCleanup> = None;
        let entry_fd = if let Some(installed_entry) = &existing {
            let Some(fd) = open_tables_fd.open_child_dir(entry_id)? else {
                return Err(FeedError::InvalidState {
                    message: format!(
                        "installed entry `{}` is missing its library directory {}",
                        installed_entry.entry_id,
                        open_tables_fd.child_path(entry_id).display()
                    ),
                });
            };
            let old_name = &installed_entry.filename;
            if let Some(stat) = fd.stat_child(old_name)? {
                let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
                if file_type.is_symlink() {
                    return Err(FeedError::SymlinkRejected {
                        path: fd.child_path(old_name),
                    });
                }
                if !file_type.is_file() {
                    return Err(FeedError::UnsafePath {
                        path: fd.child_path(old_name),
                        reason: "installed table path is not a regular file".to_string(),
                    });
                }
            }
            if old_name != &filename {
                fd.require_absent(&filename)?;
            } else if let Some(stat) = fd.stat_child(&filename)? {
                let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
                if file_type.is_symlink() {
                    return Err(FeedError::SymlinkRejected {
                        path: fd.child_path(&filename),
                    });
                }
                if !file_type.is_file() {
                    return Err(FeedError::UnsafePath {
                        path: fd.child_path(&filename),
                        reason: "destination table path is not a regular file".to_string(),
                    });
                }
            }
            fd
        } else {
            match open_tables_fd.open_child_dir(entry_id)? {
                Some(fd) => {
                    let names = fd.entry_names()?;
                    let mut saw_info = false;
                    for name in names {
                        if name.as_c_str() != c".info" {
                            return Err(FeedError::DestinationExists {
                                path: fd.path().to_path_buf(),
                            });
                        }
                        let info_stat =
                            fd.stat_child(".info")?
                                .ok_or_else(|| FeedError::InvalidState {
                                    message: format!(
                                        ".info sentinel disappeared from {}",
                                        fd.child_path(".info").display()
                                    ),
                                })?;
                        let file_type = rustix::fs::FileType::from_raw_mode(info_stat.st_mode);
                        if file_type.is_symlink() {
                            return Err(FeedError::SymlinkRejected {
                                path: fd.child_path(".info"),
                            });
                        }
                        if !file_type.is_file() {
                            return Err(FeedError::UnsafePath {
                                path: fd.child_path(".info"),
                                reason: ".info sentinel is not a regular file".to_string(),
                            });
                        }
                        saw_info = true;
                    }
                    if !saw_info {
                        return Err(FeedError::DestinationExists {
                            path: fd.path().to_path_buf(),
                        });
                    }
                    fd.require_absent(&filename)?;
                    fd
                }
                None => {
                    let fd = match open_tables_fd.create_child_dir_new(entry_id, 0o755) {
                        Ok(fd) => fd,
                        Err(FeedError::Io { source, .. })
                            if source.kind() == io::ErrorKind::AlreadyExists =>
                        {
                            return Err(FeedError::DestinationExists {
                                path: open_tables_fd.child_path(entry_id),
                            })
                        }
                        Err(error) => return Err(error),
                    };
                    entry_dir_cleanup = Some(EmptyEntryDirCleanup {
                        parent: open_tables_fd.try_clone()?,
                        name: entry_id.to_string(),
                        child: fd.try_clone()?,
                        armed: true,
                    });
                    fd
                }
            }
        };

        // Stage the download in a unique private 0700 directory pinned via
        // the feed directory descriptor. Download uses the pinned staging
        // subdirectory path through /proc/self/fd on Linux.
        let staging = StagingGuard::create(&feed_fd, &filename)?;
        let downloaded = context.download_entry(&entry, &staging.download_path())?;
        if downloaded.filename != filename
            || downloaded.size_bytes != entry.size_bytes
            || downloaded.sha256 != entry.sha256
        {
            return Err(FeedError::ChecksumMismatch {
                expected: entry.sha256.clone(),
                actual: downloaded.sha256,
            });
        }
        staging
            .subdir
            .verify_regular_file(&filename, entry.size_bytes, &entry.sha256)?;

        // Revalidate pinned path components immediately after the download
        // before creating or writing anything else.
        data_fd.verify_child_identity("library", &library_fd)?;
        library_fd.verify_child_identity("open-tables", &open_tables_fd)?;
        open_tables_fd.verify_child_identity(entry_id, &entry_fd)?;
        data_fd.verify_child_identity("feed", &feed_fd)?;

        // Pin/create the provenance directory before any activation and use
        // its descriptor for provenance writes and rollback.
        let provenance_fd = feed_fd.ensure_child_dir("provenance", 0o700)?;
        feed_fd.verify_child_identity("provenance", &provenance_fd)?;
        let provenance_name = format!("{entry_id}.json");
        if let Some(stat) = provenance_fd.stat_child(&provenance_name)? {
            let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
            if file_type.is_symlink() {
                return Err(FeedError::SymlinkRejected {
                    path: provenance_fd.child_path(&provenance_name),
                });
            }
            if existing.is_none() {
                return Err(FeedError::DestinationExists {
                    path: provenance_fd.child_path(&provenance_name),
                });
            }
            if !file_type.is_file() {
                return Err(FeedError::UnsafePath {
                    path: provenance_fd.child_path(&provenance_name),
                    reason: "provenance path is not a regular file".to_string(),
                });
            }
        }
        let previous_provenance_bytes = provenance_fd.read_file(&provenance_name)?;
        let previous_installed_bytes = feed_fd.read_file(INSTALLED_FILE)?;
        let previous_state_bytes = feed_fd.read_file(STATE_FILE)?;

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

        // Revalidate every pinned directory path component before activation
        // so a symlink swap during the download is rejected without touching
        // the swapped target.
        data_fd.verify_child_identity("library", &library_fd)?;
        library_fd.verify_child_identity("open-tables", &open_tables_fd)?;
        open_tables_fd.verify_child_identity(entry_id, &entry_fd)?;
        feed_fd.verify_child_identity("provenance", &provenance_fd)?;
        data_fd.verify_child_identity("feed", &feed_fd)?;

        // Atomically move the verified staged file into the pinned entry
        // directory under a private incoming name.
        let incoming_name = unique_name(&format!(".incoming-{filename}"));
        let mut incoming_cleanup = DirFileCleanup {
            dir: entry_fd.try_clone()?,
            name: incoming_name.clone(),
        };
        staging.move_file_to(&entry_fd, &incoming_name, entry.size_bytes, &entry.sha256)?;
        entry_fd.set_child_mode_no_follow(&incoming_name, 0o644)?;

        let old_name = existing.as_ref().map(|record| record.filename.clone());
        let same_name = old_name.as_deref() == Some(filename.as_str());
        let mut backup_file: Option<String> = None;
        if same_name {
            if let Some(stat) = entry_fd.stat_child(&filename)? {
                let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
                if file_type.is_symlink() {
                    return Err(FeedError::SymlinkRejected {
                        path: entry_fd.child_path(&filename),
                    });
                }
                if !file_type.is_file() {
                    return Err(FeedError::UnsafePath {
                        path: entry_fd.child_path(&filename),
                        reason: "destination table path is not a regular file".to_string(),
                    });
                }
                let backup_name = unique_name(&format!(".backup-{filename}"));
                entry_fd.rename_child(&filename, &backup_name)?;
                backup_file = Some(backup_name);
            }
        }
        let activate_result = entry_fd
            .require_absent(&filename)
            .and_then(|_| entry_fd.rename_child_noreplace(&incoming_name, &filename));
        if let Err(error) = activate_result {
            if let Some(backup) = &backup_file {
                let _ = entry_fd.rename_child(backup, &filename);
            }
            return Err(error);
        }
        incoming_cleanup.name.clear();
        entry_fd.sync()?;
        open_tables_fd.sync()?;
        library_fd.sync()?;
        let old_file_to_remove = old_name.filter(|name| name != &filename);

        let write_result = (|| -> Result<(), FeedError> {
            data_fd.verify_child_identity("feed", &feed_fd)?;
            feed_fd.verify_child_identity("provenance", &provenance_fd)?;
            provenance_fd.write_file_atomic(&provenance_name, &provenance_bytes, 0o644)?;
            feed_fd.write_file_atomic(INSTALLED_FILE, &installed_bytes, 0o644)?;
            feed_fd.write_file_atomic(STATE_FILE, &state_bytes, 0o644)?;
            Ok(())
        })();
        if let Err(error) = write_result {
            // Roll back via pinned descriptors only (no path-based deletes).
            let _ = restore_file_at(&feed_fd, STATE_FILE, previous_state_bytes.as_deref());
            let _ = restore_file_at(
                &feed_fd,
                INSTALLED_FILE,
                previous_installed_bytes.as_deref(),
            );
            let _ = restore_file_at(
                &provenance_fd,
                &provenance_name,
                previous_provenance_bytes.as_deref(),
            );
            let _ = entry_fd.remove_file_if_exists(&filename);
            if let Some(backup) = &backup_file {
                let _ = entry_fd.rename_child(backup, &filename);
            }
            return Err(error);
        }
        if let Some(backup) = backup_file {
            let _ = entry_fd.remove_file_if_exists(&backup);
        }
        if let Some(old_name) = old_file_to_remove {
            entry_fd.remove_file_if_exists(&old_name)?;
        }
        if let Some(cleanup) = entry_dir_cleanup.as_mut() {
            cleanup.disarm();
        }
        drop(incoming_cleanup);
        drop(staging);
        Ok(InstallOutcome {
            entry_id: entry_id.to_string(),
            feed_id: feed.feed_id.clone(),
            feed_version: feed.feed_version,
            manifest_sha256,
            version: entry.version.clone(),
            filename: filename.clone(),
            path: self.entry_dir(entry_id).join(&filename),
            provenance_path: self.provenance_path(entry_id),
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
        let Some((data_fd, feed_fd)) = self.open_existing_feed()? else {
            return Err(FeedError::EntryNotInstalled {
                id: entry_id.to_string(),
            });
        };
        let _lock = AdvisoryFileLock::acquire(&feed_fd, LOCK_FILE)?;
        let _ = self.cleanup_staging_locked(&feed_fd)?;
        let mut installed = self.read_installed_from(&feed_fd)?;
        let Some(record) = installed.entries.get(entry_id).cloned() else {
            return Err(FeedError::EntryNotInstalled {
                id: entry_id.to_string(),
            });
        };
        validate_installed_entry(&record)?;
        let library_fd = data_fd.open_child_dir("library")?;
        let open_tables_fd = match &library_fd {
            Some(lib) => lib.open_child_dir("open-tables")?,
            None => None,
        };
        let entry_fd = match &open_tables_fd {
            Some(open_tables) => open_tables.open_child_dir(entry_id)?,
            None => None,
        };
        let file_exists = if let Some(fd) = &entry_fd {
            match fd.stat_child(&record.filename)? {
                Some(stat) => {
                    let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
                    if file_type.is_symlink() {
                        return Err(FeedError::SymlinkRejected {
                            path: fd.child_path(&record.filename),
                        });
                    }
                    if !file_type.is_file() {
                        return Err(FeedError::UnsafePath {
                            path: fd.child_path(&record.filename),
                            reason: "installed table path is not a regular file".to_string(),
                        });
                    }
                    true
                }
                None => false,
            }
        } else {
            false
        };
        let provenance_fd = feed_fd.open_child_dir("provenance")?;
        let provenance_name = format!("{entry_id}.json");
        let prov_exists = if let Some(fd) = &provenance_fd {
            match fd.stat_child(&provenance_name)? {
                Some(stat) => {
                    let file_type = rustix::fs::FileType::from_raw_mode(stat.st_mode);
                    if file_type.is_symlink() {
                        return Err(FeedError::SymlinkRejected {
                            path: fd.child_path(&provenance_name),
                        });
                    }
                    if !file_type.is_file() {
                        return Err(FeedError::UnsafePath {
                            path: fd.child_path(&provenance_name),
                            reason: "provenance path is not a regular file".to_string(),
                        });
                    }
                    true
                }
                None => false,
            }
        } else {
            false
        };

        let mut quarantine_file: Option<String> = None;
        let mut quarantine_prov: Option<String> = None;
        if file_exists {
            let fd = entry_fd
                .as_ref()
                .expect("entry fd present when file exists");
            let name = unique_name(&format!(".remove-{}", record.filename));
            fd.rename_child_noreplace(&record.filename, &name)?;
            quarantine_file = Some(name);
        }
        if prov_exists {
            let fd = provenance_fd
                .as_ref()
                .expect("provenance fd present when provenance exists");
            let name = unique_name(&format!(".remove-{entry_id}"));
            if let Err(error) = fd.rename_child_noreplace(&provenance_name, &name) {
                if let (Some(entry_fd), Some(q)) = (&entry_fd, &quarantine_file) {
                    let _ = entry_fd.rename_child(q, &record.filename);
                }
                return Err(error);
            }
            quarantine_prov = Some(name);
        }
        installed.entries.remove(entry_id);
        let bytes = json_bytes(&installed)?;
        if let Err(error) = feed_fd.write_file_atomic(INSTALLED_FILE, &bytes, 0o644) {
            if let (Some(entry_fd), Some(q)) = (&entry_fd, &quarantine_file) {
                let _ = entry_fd.rename_child(q, &record.filename);
            }
            if let (Some(prov_fd), Some(q)) = (&provenance_fd, &quarantine_prov) {
                let _ = prov_fd.rename_child(q, &provenance_name);
            }
            return Err(error);
        }
        if let (Some(fd), Some(q)) = (&entry_fd, &quarantine_file) {
            fd.remove_file_if_exists(q)?;
        }
        if let (Some(fd), Some(q)) = (&provenance_fd, &quarantine_prov) {
            fd.remove_file_if_exists(q)?;
        }
        // Remove the entry directory only if it is now empty and still the
        // same pinned directory; preserve VPinFE `.info` and user files.
        if let (Some(open_tables), Some(fd)) = (&open_tables_fd, &entry_fd) {
            if open_tables.child_matches_identity(entry_id, fd)? {
                open_tables.remove_empty_dir(entry_id)?;
            }
        }
        if let Some(open_tables) = &open_tables_fd {
            open_tables.sync()?;
        }
        feed_fd.sync()?;
        Ok(UninstallOutcome {
            entry_id: entry_id.to_string(),
            removed_path: self.entry_dir(entry_id),
            removed_provenance: prov_exists.then(|| self.provenance_path(entry_id)),
        })
    }

    fn open_existing_feed(&self) -> Result<Option<(PinnedDir, PinnedDir)>, FeedError> {
        let Some(data) = PinnedDir::open_root_optional(&self.data_dir)? else {
            return Ok(None);
        };
        let Some(feed) = data.open_child_dir("feed")? else {
            return Ok(None);
        };
        Ok(Some((data, feed)))
    }

    fn ensure_data_and_feed_dirs(&self) -> Result<(PinnedDir, PinnedDir), FeedError> {
        ensure_base_dir(&self.data_dir)?;
        let data = PinnedDir::open_root(&self.data_dir)?;
        let feed = data.ensure_child_dir("feed", 0o700)?;
        Ok((data, feed))
    }

    fn read_state_from(&self, feed: &PinnedDir) -> Result<FeedState, FeedError> {
        let Some(bytes) = feed.read_file(STATE_FILE)? else {
            return Ok(FeedState::default());
        };
        let state: FeedState =
            serde_json::from_slice(&bytes).map_err(|error| FeedError::InvalidState {
                message: format!(
                    "state file {} is invalid: {error}",
                    self.state_file().display()
                ),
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

    fn read_installed_from(&self, feed: &PinnedDir) -> Result<InstalledState, FeedError> {
        let Some(bytes) = feed.read_file(INSTALLED_FILE)? else {
            return Ok(InstalledState::default());
        };
        let installed: InstalledState =
            serde_json::from_slice(&bytes).map_err(|error| FeedError::InvalidState {
                message: format!(
                    "installed file {} is invalid: {error}",
                    self.installed_file().display()
                ),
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

    fn write_state_to(&self, feed: &PinnedDir, state: &FeedState) -> Result<(), FeedError> {
        let bytes = json_bytes(state)?;
        feed.write_file_atomic(STATE_FILE, &bytes, 0o644)
    }

    fn cleanup_staging_locked(&self, feed: &PinnedDir) -> Result<usize, FeedError> {
        let Some(staging) = feed.open_child_dir("staging")? else {
            return Ok(0);
        };
        dirfs::clear_dir_contents(&staging)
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
    parent: PinnedDir,
    subdir_name: String,
    subdir: PinnedDir,
    file_name: String,
}

impl StagingGuard {
    fn create(feed_fd: &PinnedDir, file_name: &str) -> Result<Self, FeedError> {
        let staging_root = feed_fd.ensure_child_dir("staging", 0o700)?;
        for _ in 0..64 {
            let name = unique_name(".install");
            match staging_root.create_child_dir_new(&name, 0o700) {
                Ok(subdir) => {
                    return Ok(Self {
                        parent: staging_root,
                        subdir_name: name,
                        subdir,
                        file_name: file_name.to_string(),
                    });
                }
                Err(FeedError::Io { source, .. })
                    if source.kind() == io::ErrorKind::AlreadyExists =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
        }
        Err(FeedError::InvalidState {
            message: "could not allocate a unique staging directory".to_string(),
        })
    }

    fn download_path(&self) -> PathBuf {
        PathBuf::from(format!(
            "/proc/self/fd/{}/{}",
            self.subdir.fd.as_raw_fd(),
            self.file_name
        ))
    }

    fn move_file_to(
        &self,
        dest: &PinnedDir,
        dest_name: &str,
        expected_size: u64,
        expected_sha256: &str,
    ) -> Result<(), FeedError> {
        dirfs::move_verified_between(
            &self.subdir,
            &self.file_name,
            dest,
            dest_name,
            expected_size,
            expected_sha256,
        )
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = self.subdir.remove_file_if_exists(&self.file_name);
        let _ = self.parent.remove_empty_dir(&self.subdir_name);
    }
}

struct EmptyEntryDirCleanup {
    parent: PinnedDir,
    name: String,
    child: PinnedDir,
    armed: bool,
}

impl EmptyEntryDirCleanup {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for EmptyEntryDirCleanup {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let matches = self
            .parent
            .child_matches_identity(&self.name, &self.child)
            .unwrap_or(false);
        if matches {
            let _ = self.parent.remove_empty_dir(&self.name);
        }
    }
}

struct DirFileCleanup {
    dir: PinnedDir,
    name: String,
}

impl Drop for DirFileCleanup {
    fn drop(&mut self) {
        if !self.name.is_empty() {
            let _ = self.dir.remove_file_if_exists(&self.name);
        }
    }
}

fn restore_file_at(dir: &PinnedDir, name: &str, previous: Option<&[u8]>) -> Result<(), FeedError> {
    match previous {
        Some(bytes) => dir.write_file_atomic(name, bytes, 0o644),
        None => dir.remove_file_if_exists(name),
    }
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

fn unique_name(prefix: &str) -> String {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{counter}-{nanos}", std::process::id())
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dirfs::AdvisoryFileLock;

    fn lock_dir(dir: &Path) -> PinnedDir {
        let feed = dir.join("feed");
        fs::create_dir_all(&feed).unwrap();
        PinnedDir::open_root(&feed).unwrap()
    }

    #[test]
    fn lock_is_released_when_guard_drops_without_cleanup_and_contends() {
        let temp = tempfile::tempdir().unwrap();
        let feed = lock_dir(temp.path());
        let first = AdvisoryFileLock::acquire(&feed, LOCK_FILE).unwrap();
        let error = AdvisoryFileLock::acquire(&feed, LOCK_FILE).err().unwrap();
        assert!(matches!(error, FeedError::FeedBusy { .. }));
        // Dropping the guard closes the descriptor; the OS releases flock and
        // the persistent lock file is not unlinked or cleaned up manually.
        drop(first);
        let lock_path = feed.child_path(LOCK_FILE);
        assert!(lock_path.is_file(), "lock file must persist");
        let second = AdvisoryFileLock::acquire(&feed, LOCK_FILE).unwrap();
        drop(second);
        assert!(lock_path.is_file());
    }

    #[test]
    fn lock_ignores_stale_contents_and_has_no_pid_logic() {
        let temp = tempfile::tempdir().unwrap();
        let feed = lock_dir(temp.path());
        let lock_path = feed.child_path(LOCK_FILE);
        // Empty, malformed, and stale PID contents have no effect on flock.
        for contents in ["", "not-a-pid\n", "4294967295\n1970-01-01T00:00:00Z\n"] {
            fs::write(&lock_path, contents).unwrap();
            let guard = AdvisoryFileLock::acquire(&feed, LOCK_FILE).unwrap();
            drop(guard);
            assert_eq!(fs::read_to_string(&lock_path).unwrap(), contents);
        }
        // Crash-style release: hold the OS lock via an independent open file
        // description, then close it without unlinking/explicit unlock; the
        // next acquire succeeds against the same persistent file.
        {
            use rustix::fs::{flock, FlockOperation, Mode, OFlags};
            use std::fs::File;
            let fd = rustix::fs::openat(
                &feed.fd,
                LOCK_FILE,
                OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::from_bits_truncate(0o600),
            )
            .unwrap();
            let file = File::from(fd);
            flock(&file, FlockOperation::NonBlockingLockExclusive).unwrap();
            assert!(matches!(
                AdvisoryFileLock::acquire(&feed, LOCK_FILE),
                Err(FeedError::FeedBusy { .. })
            ));
            drop(file);
        }
        let guard = AdvisoryFileLock::acquire(&feed, LOCK_FILE).unwrap();
        drop(guard);
        assert!(lock_path.is_file());
    }
}
