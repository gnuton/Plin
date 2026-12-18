//! Small filesystem, encoding, time, and loopback helpers shared by `plind`.

use std::ffi::OsString;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use plin_core::{atomic_write_with_mode, format_rfc3339_utc, now_unix_seconds};

use crate::error::DaemonError;

static NAME_COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn now_rfc3339() -> String {
    format_rfc3339_utc(now_unix_seconds())
}

pub fn unique_suffix() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0);
    let counter = NAME_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{millis}-{}-{counter}", std::process::id())
}

pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

pub fn decode_hex(text: &str, expected_bytes: usize) -> Option<Vec<u8>> {
    if text.len() != expected_bytes * 2 || !text.is_ascii() {
        return None;
    }
    let bytes = text.as_bytes();
    let mut output = Vec::with_capacity(expected_bytes);
    for chunk in bytes.as_chunks::<2>().0 {
        let high = hex_nibble(chunk[0])?;
        let low = hex_nibble(chunk[1])?;
        output.push((high << 4) | low);
    }
    Some(output)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Validates a bind address string and refuses any non-loopback address.
pub fn validate_loopback_bind(address: &str) -> Result<IpAddr, DaemonError> {
    let ip: IpAddr = address.parse().map_err(|_| {
        DaemonError::invalid(
            "invalid_bind_address",
            format!("invalid listen address `{address}`; expected a loopback IP such as 127.0.0.1"),
        )
    })?;
    if !ip.is_loopback() {
        return Err(DaemonError::forbidden(format!(
            "refusing non-loopback bind address {ip}; plind only listens on loopback (127.0.0.1 or ::1)"
        )));
    }
    Ok(ip)
}

/// Returns true when `host` is a literal loopback IP.
pub fn ip_is_loopback(ip: IpAddr) -> bool {
    ip.is_loopback()
}

/// Creates missing directories without following symlinks. Only directories
/// created by this call receive `mode`; pre-existing directories are validated
/// as real directories but their permissions are never modified.
pub fn create_dir_safe(path: &Path, mode: u32) -> Result<(), DaemonError> {
    if path.as_os_str().is_empty() {
        return Err(DaemonError::invalid(
            "invalid_path",
            "directory path must not be empty",
        ));
    }
    let absolute = path.is_absolute();
    let mut current = if absolute {
        PathBuf::from("/")
    } else {
        PathBuf::new()
    };
    for component in path.components() {
        match component {
            Component::RootDir => continue,
            Component::CurDir => continue,
            Component::ParentDir => {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!("directory path {} must not contain `..`", path.display()),
                ))
            }
            Component::Normal(part) => current.push(part),
            Component::Prefix(_) => {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!("unsupported path prefix in {}", path.display()),
                ))
            }
        }
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err(DaemonError::forbidden(format!(
                        "refusing symlinked directory path {}",
                        current.display()
                    )));
                }
                if !metadata.file_type().is_dir() {
                    return Err(DaemonError::invalid(
                        "invalid_path",
                        format!("{} exists and is not a directory", current.display()),
                    ));
                }
                // Never chmod pre-existing directories, including root-owned
                // output parents such as /tmp or user documents directories.
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {
                DirBuilder::new()
                    .mode(mode)
                    .create(&current)
                    .map_err(|source| DaemonError::io(&current, source))?;
                // mkdir is subject to umask; set the exact requested mode only
                // for a directory created here.
                fs::set_permissions(&current, fs::Permissions::from_mode(mode))
                    .map_err(|source| DaemonError::io(&current, source))?;
            }
            Err(source) => return Err(DaemonError::io(&current, source)),
        }
    }
    let metadata = fs::symlink_metadata(path).map_err(|source| DaemonError::io(path, source))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("{} is not a real directory", path.display()),
        ));
    }
    Ok(())
}

/// Ensures a Plin-managed private directory exists. Missing components are
/// created with mode `0700`; existing directories are never chmodded.
pub fn ensure_private_dir(path: &Path) -> Result<(), DaemonError> {
    create_dir_safe(path, 0o700)
}

/// Ensures a user-supplied output/restore parent directory exists without
/// changing pre-existing directory modes. Missing components are created with
/// standard `0755` permissions (subject to umask then set explicitly).
pub fn ensure_output_parent(path: &Path) -> Result<(), DaemonError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            create_dir_safe(parent, 0o755)?;
        }
    }
    Ok(())
}

/// Ensures a user-supplied output directory exists without changing
/// pre-existing permissions. Missing components are created with `0755`.
pub fn ensure_output_dir(path: &Path) -> Result<(), DaemonError> {
    create_dir_safe(path, 0o755)
}

/// Validates that an existing directory has exactly `expected_mode` (low 12
/// permission bits). Used by explicit managed-directory checks; never chmods.
pub fn validate_dir_mode(path: &Path, expected_mode: u32) -> Result<(), DaemonError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| DaemonError::io(path, source))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_dir() {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("{} is not a real directory", path.display()),
        ));
    }
    let actual = metadata.permissions().mode() & 0o7777;
    if actual != expected_mode {
        return Err(DaemonError::forbidden(format!(
            "directory {} has mode {actual:04o}; expected {expected_mode:04o}; fix permissions explicitly",
            path.display()
        )));
    }
    Ok(())
}

/// Checks that `path`, when present, is a regular non-symlink file.
pub fn ensure_regular_file_or_absent(path: &Path) -> Result<(), DaemonError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(DaemonError::forbidden(format!(
                    "refusing symlink path {}",
                    path.display()
                )));
            }
            if !metadata.file_type().is_file() {
                return Err(DaemonError::invalid(
                    "invalid_path",
                    format!("{} is not a regular file", path.display()),
                ));
            }
            Ok(())
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(DaemonError::io(path, source)),
    }
}

/// Rejects symlink components in the parent chain of `path` when they exist.
pub fn ensure_parent_not_symlink(path: &Path) -> Result<(), DaemonError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            match fs::symlink_metadata(parent) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(DaemonError::forbidden(format!(
                            "refusing symlinked parent {}",
                            parent.display()
                        )));
                    }
                    if !metadata.file_type().is_dir() {
                        return Err(DaemonError::invalid(
                            "invalid_path",
                            format!("parent {} is not a directory", parent.display()),
                        ));
                    }
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(DaemonError::io(parent, source)),
            }
        }
    }
    Ok(())
}

/// Reads a regular file, refusing symlinks and symlinked parents.
pub fn read_file_strict(path: &Path) -> Result<Vec<u8>, DaemonError> {
    ensure_parent_not_symlink(path)?;
    plin_core::read_file_no_symlink(path).map_err(DaemonError::from)
}

/// Atomically writes `contents` with an explicit mode after symlink checks.
pub fn write_file_atomic(path: &Path, contents: &[u8], mode: u32) -> Result<(), DaemonError> {
    ensure_parent_not_symlink(path)?;
    ensure_regular_file_or_absent(path)?;
    atomic_write_with_mode(path, contents, mode).map_err(DaemonError::from)
}

/// Creates a new private file with mode, refusing existing paths/symlinks.
pub fn create_new_file(path: &Path, mode: u32) -> Result<File, DaemonError> {
    ensure_parent_not_symlink(path)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
        .map_err(|source| DaemonError::io(path, source))
}

/// Creates a unique new log file in `dir` with mode 0600.
pub fn create_log_file(dir: &Path, stem: &str) -> Result<(PathBuf, File), DaemonError> {
    for _ in 0..32 {
        let name = format!("{stem}-{}.log", unique_suffix());
        let path = dir.join(&name);
        match create_new_file(&path, 0o600) {
            Ok(file) => return Ok((path, file)),
            Err(DaemonError::Io { source, .. })
                if source.kind() == io::ErrorKind::AlreadyExists =>
            {
                continue;
            }
            Err(error) => return Err(error),
        }
    }
    Err(DaemonError::conflict(format!(
        "could not allocate a unique log file in {}",
        dir.display()
    )))
}

/// Writes all bytes and flushes, converting errors to `DaemonError`.
pub fn write_all_flush(file: &mut File, bytes: &[u8], path: &Path) -> Result<(), DaemonError> {
    file.write_all(bytes)
        .and_then(|_| file.flush())
        .map_err(|source| DaemonError::io(path, source))
}

/// Sanitizes a filename for safe inclusion inside archives and log readers.
pub fn is_safe_archive_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with('/')
        && !name.ends_with('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Ensures a relative archive path is safe and has no traversal/absolute parts.
pub fn validate_relative_path(path: &str) -> Result<(), DaemonError> {
    if !is_safe_archive_name(path) {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("unsafe relative path `{path}`"),
        ));
    }
    Ok(())
}

/// Returns a path as a string, requiring UTF-8.
pub fn path_to_string(path: &Path) -> Result<String, DaemonError> {
    path.to_str()
        .map(str::to_string)
        .ok_or_else(|| DaemonError::invalid("invalid_path", "path is not valid UTF-8"))
}

/// Rejects strings containing NUL or control characters.
pub fn validate_identifier_text(field: &str, value: &str) -> Result<(), DaemonError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(DaemonError::invalid(
            "invalid_request",
            format!("{field} must be non-empty and contain no control characters"),
        ));
    }
    Ok(())
}

/// Converts an environment-like key to an `OsString` path parent.
pub fn parent_or_dot(path: &Path) -> PathBuf {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Ensures a path is absolute without resolving symlinks, using the current
/// directory for relative inputs and cleaning `.`/`..` components.
pub fn absolutize_clean(path: &Path) -> Result<PathBuf, DaemonError> {
    let base = if path.is_absolute() {
        PathBuf::new()
    } else {
        std::env::current_dir().map_err(|source| DaemonError::io(".", source))?
    };
    let combined = base.join(path);
    let mut cleaned = PathBuf::new();
    for component in combined.components() {
        match component {
            Component::RootDir => cleaned.push("/"),
            Component::CurDir => {}
            Component::ParentDir => {
                cleaned.pop();
            }
            Component::Normal(part) => cleaned.push(part),
            Component::Prefix(_) => {}
        }
    }
    Ok(cleaned)
}

pub fn env_os(key: &str) -> Option<OsString> {
    std::env::var_os(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips_and_rejects_bad_input() {
        let bytes = [0u8, 1, 0xab, 0xff];
        let encoded = encode_hex(&bytes);
        assert_eq!(encoded, "0001abff");
        assert_eq!(decode_hex(&encoded, 4).unwrap(), bytes);
        assert!(decode_hex("xyz", 2).is_none());
        assert!(decode_hex("00", 2).is_none());
    }

    #[test]
    fn loopback_binding_is_enforced() {
        assert!(validate_loopback_bind("127.0.0.1").is_ok());
        assert!(validate_loopback_bind("::1").is_ok());
        assert!(validate_loopback_bind("0.0.0.0").is_err());
        assert!(validate_loopback_bind("192.168.1.4").is_err());
        assert!(validate_loopback_bind("localhost").is_err());
    }

    #[test]
    fn safe_directory_creation_never_chmods_existing_directories() {
        let dir = tempfile::tempdir().unwrap();
        let created = dir.path().join("a/b");
        ensure_private_dir(&created).unwrap();
        assert_eq!(
            fs::metadata(&created).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(created.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );

        let existing = dir.path().join("existing-755");
        fs::create_dir(&existing).unwrap();
        fs::set_permissions(&existing, fs::Permissions::from_mode(0o755)).unwrap();
        let nested = existing.join("new-private");
        ensure_private_dir(&nested).unwrap();
        assert_eq!(
            fs::metadata(&existing).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(&nested).unwrap().permissions().mode() & 0o777,
            0o700
        );
        ensure_private_dir(&existing).unwrap();
        assert_eq!(
            fs::metadata(&existing).unwrap().permissions().mode() & 0o777,
            0o755
        );

        let existing_private = dir.path().join("existing-700");
        fs::create_dir(&existing_private).unwrap();
        fs::set_permissions(&existing_private, fs::Permissions::from_mode(0o700)).unwrap();
        ensure_output_dir(&existing_private).unwrap();
        ensure_output_parent(&existing_private.join("out.txt")).unwrap();
        assert_eq!(
            fs::metadata(&existing_private)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
        let new_output_parent = dir.path().join("out-parent");
        ensure_output_parent(&new_output_parent.join("file.txt")).unwrap();
        assert_eq!(
            fs::metadata(&new_output_parent)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );

        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&created, &link).unwrap();
        assert!(create_dir_safe(&link.join("c"), 0o700).is_err());
    }

    #[test]
    fn validate_dir_mode_is_explicit_and_never_chmods() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("mode-test");
        fs::create_dir(&target).unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(validate_dir_mode(&target, 0o700).is_err());
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );
        fs::set_permissions(&target, fs::Permissions::from_mode(0o700)).unwrap();
        validate_dir_mode(&target, 0o700).unwrap();
    }

    #[test]
    fn archive_names_reject_traversal_and_absolute_paths() {
        assert!(is_safe_archive_name("config.toml"));
        assert!(is_safe_archive_name("feed/provenance/x.json"));
        for bad in ["", "/etc/passwd", "../x", "a/../b", "a//b", "a/", "a\\b"] {
            assert!(!is_safe_archive_name(bad), "{bad:?}");
        }
    }

    #[test]
    fn absolutize_clean_normalizes_relative_paths() {
        let path = absolutize_clean(Path::new("./a/../b/c")).unwrap();
        assert!(path.is_absolute());
        assert!(path.ends_with("b/c"));
    }
}
