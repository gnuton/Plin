use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{PlinError, Result};

pub const DEFAULT_FILE_MODE: u32 = 0o644;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn io_error(path: &Path, source: io::Error) -> PlinError {
    PlinError::io(path, source)
}

/// Ensures that `path`, if it exists, is a regular file and not a symlink.
/// Missing paths are allowed.
pub fn ensure_not_symlink(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                Err(PlinError::SymlinkRejected {
                    path: path.to_path_buf(),
                })
            } else if !metadata.file_type().is_file() {
                Err(PlinError::invalid_path(
                    path,
                    "existing path is not a regular file",
                ))
            } else {
                Ok(())
            }
        }
        Err(source) if source.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(io_error(path, source)),
    }
}

/// Ensures that `path` is not a symlink, that an existing immediate parent is
/// not a symlink and is a directory, and that an existing target is a regular
/// file. Missing paths and missing parents are allowed.
pub fn ensure_not_symlink_path(path: &Path) -> Result<()> {
    ensure_not_symlink(path)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            match fs::symlink_metadata(parent) {
                Ok(metadata) => {
                    if metadata.file_type().is_symlink() {
                        return Err(PlinError::SymlinkRejected {
                            path: parent.to_path_buf(),
                        });
                    }
                    if !metadata.file_type().is_dir() {
                        return Err(PlinError::invalid_path(parent, "parent is not a directory"));
                    }
                }
                Err(source) if source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => return Err(io_error(parent, source)),
            }
        }
    }
    Ok(())
}

/// Reads a regular file while refusing symlink paths and symlinked parents.
pub fn read_file_no_symlink(path: &Path) -> Result<Vec<u8>> {
    ensure_not_symlink_path(path)?;
    fs::read(path).map_err(|source| io_error(path, source))
}

/// Atomically writes `contents` to `path` with mode 0644.
///
/// The temporary file is created in the same directory, fsynced, replaced via
/// rename, and the parent directory is fsynced. Symlink targets are refused.
pub fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    atomic_write_with_mode(path, contents, DEFAULT_FILE_MODE)
}

/// Atomically writes `contents` to `path` with an explicit Unix mode.
#[cfg(unix)]
pub fn atomic_write_with_mode(path: &Path, contents: &[u8], mode: u32) -> Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    if path.file_name().is_none() {
        return Err(PlinError::invalid_path(path, "path has no file name"));
    }

    ensure_not_symlink_path(path)?;

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    if !parent.exists() {
        fs::create_dir_all(parent).map_err(|source| io_error(parent, source))?;
    }

    match fs::symlink_metadata(parent) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(PlinError::SymlinkRejected {
                    path: parent.to_path_buf(),
                });
            }
            if !metadata.file_type().is_dir() {
                return Err(PlinError::invalid_path(parent, "parent is not a directory"));
            }
        }
        Err(source) => return Err(io_error(parent, source)),
    }

    let file_name = path
        .file_name()
        .ok_or_else(|| PlinError::invalid_path(path, "path has no file name"))?;

    let mut temp_path: Option<PathBuf> = None;
    let mut temp_file: Option<File> = None;
    let mut last_error: Option<io::Error> = None;

    for _ in 0..16 {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(
            ".{}.tmp.{}.{}",
            file_name.to_string_lossy(),
            std::process::id(),
            counter
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&candidate)
        {
            Ok(file) => {
                temp_path = Some(candidate);
                temp_file = Some(file);
                break;
            }
            Err(source) if source.kind() == io::ErrorKind::AlreadyExists => {
                last_error = Some(source);
            }
            Err(source) => return Err(io_error(&candidate, source)),
        }
    }

    let (Some(temp_path), Some(mut file)) = (temp_path, temp_file) else {
        return Err(io_error(
            parent,
            last_error.unwrap_or_else(|| {
                io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "could not allocate temporary file name",
                )
            }),
        ));
    };

    let write_result = (|| -> Result<()> {
        file.write_all(contents)
            .map_err(|source| io_error(&temp_path, source))?;
        file.flush()
            .map_err(|source| io_error(&temp_path, source))?;
        file.sync_all()
            .map_err(|source| io_error(&temp_path, source))?;
        file.set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|source| io_error(&temp_path, source))?;
        file.sync_all()
            .map_err(|source| io_error(&temp_path, source))?;
        drop(file);
        fs::rename(&temp_path, path).map_err(|source| io_error(path, source))?;
        let directory = File::open(parent).map_err(|source| io_error(parent, source))?;
        directory
            .sync_all()
            .map_err(|source| io_error(parent, source))?;
        Ok(())
    })();

    if let Err(error) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(error);
    }

    Ok(())
}

#[cfg(not(unix))]
pub fn atomic_write_with_mode(_path: &Path, _contents: &[u8], _mode: u32) -> Result<()> {
    Err(PlinError::Unsupported(
        "atomic file writes are only supported on Unix platforms".to_string(),
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn creates_parent_directories_and_writes_mode_0644() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/plin/config.toml");
        atomic_write(&path, b"schema = 1\n").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"schema = 1\n");
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);

        let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("config.toml")]);
    }

    #[test]
    fn overwrites_existing_file_without_temp_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        atomic_write(&path, b"first").unwrap();
        atomic_write(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        let entries: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("config.toml")]);
    }

    #[test]
    fn rejects_symlink_target_and_symlinked_parent() {
        let dir = tempfile::tempdir().unwrap();
        let victim = dir.path().join("victim");
        fs::write(&victim, b"unchanged").unwrap();
        let link = dir.path().join("config.toml");
        symlink(&victim, &link).unwrap();

        let err = atomic_write(&link, b"new").unwrap_err();
        assert!(matches!(err, PlinError::SymlinkRejected { .. }));
        assert_eq!(fs::read(&victim).unwrap(), b"unchanged");

        let real_dir = dir.path().join("real");
        fs::create_dir(&real_dir).unwrap();
        let linked_dir = dir.path().join("linked");
        symlink(&real_dir, &linked_dir).unwrap();
        let via_link = linked_dir.join("config.toml");
        let err = atomic_write(&via_link, b"new").unwrap_err();
        assert!(matches!(err, PlinError::SymlinkRejected { .. }));
        assert!(!real_dir.join("config.toml").exists());
    }

    #[test]
    fn read_no_symlink_refuses_symlink_and_accepts_regular_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        fs::write(&file, b"hello").unwrap();
        assert_eq!(read_file_no_symlink(&file).unwrap(), b"hello");

        let link = dir.path().join("link");
        symlink(&file, &link).unwrap();
        let err = read_file_no_symlink(&link).unwrap_err();
        assert!(matches!(err, PlinError::SymlinkRejected { .. }));
    }
}
