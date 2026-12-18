#![forbid(unsafe_code)]
//! Shared primitives used across Plin crates: errors, XDG paths, display roles,
//! stable table identifiers, EDID fingerprints, atomic file writes, and time
//! formatting.

pub mod display;
pub mod edid;
pub mod error;
pub mod fs;
pub mod paths;
pub mod table_id;
pub mod timestamp;
pub mod version;

pub use display::DisplayRole;
pub use edid::{
    edid_fingerprint, is_valid_edid_fingerprint, validate_edid_fingerprint, EdidFingerprint,
    EDID_FINGERPRINT_PREFIX,
};
pub use error::{PlinError, Result};
pub use fs::{
    atomic_write, atomic_write_with_mode, ensure_not_symlink, ensure_not_symlink_path,
    read_file_no_symlink, DEFAULT_FILE_MODE,
};
pub use paths::XdgPaths;
pub use table_id::TableId;
pub use timestamp::{format_rfc3339_utc, now_unix_seconds};
pub use version::{version, version_string, VERSION};
