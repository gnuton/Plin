//! Kernel-enforced directory pinning and `*at` filesystem helpers.
//!
//! All operations on Plin-managed feed/library paths go through directory file
//! descriptors opened with `O_DIRECTORY | O_NOFOLLOW` and `*at` syscalls
//! (`openat`, `mkdirat`, `renameat`, `unlinkat`, `statat`, `fsync`). This
//! prevents symlink and parent-directory swap races between validation and
//! activation.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rustix::fd::OwnedFd;
use rustix::fs::{
    fchmod, flock, fstat, fsync, mkdirat, openat, renameat, renameat_with, statat, unlinkat,
    AtFlags, Dir, FileType, FlockOperation, Mode, OFlags, RenameFlags, Stat,
};
use rustix::io::{dup, Errno};
use sha2::{Digest, Sha256};

use crate::encoding::encode_lower_hex;
use crate::error::FeedError;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

const C_DOT: &CStr = c".";
const C_DOT_DOT: &CStr = c"..";

fn io_error(errno: Errno) -> io::Error {
    io::Error::from_raw_os_error(errno.raw_os_error())
}

fn io_error_at(path: &Path, errno: Errno) -> FeedError {
    FeedError::io(path, io_error(errno))
}

fn map_dir_open_errno(errno: Errno, path: &Path) -> FeedError {
    match errno {
        Errno::LOOP => FeedError::SymlinkRejected {
            path: path.to_path_buf(),
        },
        Errno::NOTDIR => FeedError::UnsafePath {
            path: path.to_path_buf(),
            reason: "path component is not a directory".to_string(),
        },
        other => io_error_at(path, other),
    }
}

fn mode_from_bits(bits: u32) -> Mode {
    Mode::from_bits_truncate(bits)
}

fn temp_name(prefix: &str) -> String {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{counter}-{nanos}", std::process::id())
}

/// An open directory file descriptor pinned to a specific directory inode.
pub(crate) struct PinnedDir {
    pub(crate) fd: OwnedFd,
    path: PathBuf,
}

impl PinnedDir {
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn child_path(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    pub(crate) fn try_clone(&self) -> Result<Self, FeedError> {
        let fd = dup(&self.fd).map_err(|errno| io_error_at(&self.path, errno))?;
        Ok(Self {
            fd,
            path: self.path.clone(),
        })
    }

    /// Opens an existing directory by path with `O_DIRECTORY | O_NOFOLLOW`.
    /// Refuses symlinks for the final component.
    pub(crate) fn open_root(path: &Path) -> Result<Self, FeedError> {
        match openat(
            rustix::fs::CWD,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => Ok(Self {
                fd,
                path: path.to_path_buf(),
            }),
            Err(errno) => Err(map_dir_open_errno(errno, path)),
        }
    }

    /// Like [`Self::open_root`], but returns `Ok(None)` if the path does not
    /// exist. Symlinks are still rejected.
    pub(crate) fn open_root_optional(path: &Path) -> Result<Option<Self>, FeedError> {
        match openat(
            rustix::fs::CWD,
            path,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => Ok(Some(Self {
                fd,
                path: path.to_path_buf(),
            })),
            Err(Errno::NOENT) => Ok(None),
            Err(errno) => Err(map_dir_open_errno(errno, path)),
        }
    }

    /// Opens an existing child directory with `O_DIRECTORY | O_NOFOLLOW`.
    /// Returns `Ok(None)` when the child does not exist.
    pub(crate) fn open_child_dir(&self, name: &str) -> Result<Option<Self>, FeedError> {
        let path = self.child_path(name);
        match openat(
            &self.fd,
            name,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        ) {
            Ok(fd) => Ok(Some(Self { fd, path })),
            Err(Errno::NOENT) => Ok(None),
            Err(Errno::NOTDIR) => {
                // Some kernels report ENOTDIR for O_NOFOLLOW on a symlink;
                // classify with a no-follow stat for the public error only.
                match statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(stat) if FileType::from_raw_mode(stat.st_mode).is_symlink() => {
                        Err(FeedError::SymlinkRejected { path })
                    }
                    Ok(_) => Err(FeedError::UnsafePath {
                        path,
                        reason: "expected a directory".to_string(),
                    }),
                    Err(_) => Err(map_dir_open_errno(Errno::NOTDIR, &path)),
                }
            }
            Err(errno) => Err(map_dir_open_errno(errno, &path)),
        }
    }

    /// Opens or creates a child directory safely via `mkdirat`/`openat` and
    /// enforces the requested permission mode with `fchmod`.
    pub(crate) fn ensure_child_dir(&self, name: &str, mode: u32) -> Result<Self, FeedError> {
        let path = self.child_path(name);
        if let Some(existing) = self.open_child_dir(name)? {
            fchmod(&existing.fd, mode_from_bits(mode))
                .map_err(|errno| io_error_at(&path, errno))?;
            return Ok(existing);
        }
        match mkdirat(&self.fd, name, mode_from_bits(mode)) {
            Ok(()) => {}
            Err(Errno::EXIST) => {}
            Err(errno) => return Err(io_error_at(&path, errno)),
        }
        let dir = self
            .open_child_dir(name)?
            .ok_or_else(|| FeedError::InvalidState {
                message: format!("directory `{}` disappeared during creation", path.display()),
            })?;
        fchmod(&dir.fd, mode_from_bits(mode)).map_err(|errno| io_error_at(&path, errno))?;
        Ok(dir)
    }

    /// Creates a new child directory and fails if it already exists.
    pub(crate) fn create_child_dir_new(&self, name: &str, mode: u32) -> Result<Self, FeedError> {
        let path = self.child_path(name);
        mkdirat(&self.fd, name, mode_from_bits(mode)).map_err(|errno| {
            if errno == Errno::EXIST {
                FeedError::io(&path, io_error(Errno::EXIST))
            } else {
                io_error_at(&path, errno)
            }
        })?;
        let dir = self
            .open_child_dir(name)?
            .ok_or_else(|| FeedError::InvalidState {
                message: format!("directory `{}` disappeared during creation", path.display()),
            })?;
        fchmod(&dir.fd, mode_from_bits(mode)).map_err(|errno| io_error_at(&path, errno))?;
        Ok(dir)
    }

    pub(crate) fn stat_child(&self, name: &str) -> Result<Option<Stat>, FeedError> {
        let path = self.child_path(name);
        match statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => Ok(Some(stat)),
            Err(Errno::NOENT) => Ok(None),
            Err(errno) => Err(io_error_at(&path, errno)),
        }
    }

    /// Returns true when `name` in this pinned directory is a directory with
    /// the same device/inode as `child` (identity check against path swaps).
    pub(crate) fn child_matches_identity(
        &self,
        name: &str,
        child: &PinnedDir,
    ) -> Result<bool, FeedError> {
        let child_stat = fstat(&child.fd).map_err(|errno| io_error_at(child.path(), errno))?;
        let parent_path = self.child_path(name);
        match statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => Ok(FileType::from_raw_mode(stat.st_mode).is_dir()
                && stat.st_dev == child_stat.st_dev
                && stat.st_ino == child_stat.st_ino),
            Err(Errno::NOENT) => Ok(false),
            Err(errno) => Err(io_error_at(&parent_path, errno)),
        }
    }

    pub(crate) fn verify_child_identity(
        &self,
        name: &str,
        child: &PinnedDir,
    ) -> Result<(), FeedError> {
        if self.child_matches_identity(name, child)? {
            Ok(())
        } else {
            let path = self.child_path(name);
            match self.stat_child(name)? {
                Some(stat) if FileType::from_raw_mode(stat.st_mode).is_symlink() => {
                    Err(FeedError::SymlinkRejected { path })
                }
                _ => Err(FeedError::UnsafePath {
                    path,
                    reason: "directory was replaced or removed during operation".to_string(),
                }),
            }
        }
    }

    pub(crate) fn read_file(&self, name: &str) -> Result<Option<Vec<u8>>, FeedError> {
        let path = self.child_path(name);
        let stat = match self.stat_child(name)? {
            Some(stat) => stat,
            None => return Ok(None),
        };
        let file_type = FileType::from_raw_mode(stat.st_mode);
        if file_type.is_symlink() {
            return Err(FeedError::SymlinkRejected { path });
        }
        if !file_type.is_file() {
            return Err(FeedError::UnsafePath {
                path,
                reason: "expected a regular file".to_string(),
            });
        }
        let fd = openat(
            &self.fd,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| match errno {
            Errno::LOOP => FeedError::SymlinkRejected { path: path.clone() },
            Errno::NOENT => FeedError::io(&path, io_error(errno)),
            other => io_error_at(&path, other),
        })?;
        let mut file = File::from(fd);
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)
            .map_err(|source| FeedError::io(&path, source))?;
        Ok(Some(bytes))
    }

    /// Atomically writes `bytes` to `name` within this pinned directory:
    /// temp file via `openat(O_CREAT|O_EXCL|O_NOFOLLOW)`, fsync, `renameat`,
    /// and directory fsync. Never follows symlinked targets or parents.
    pub(crate) fn write_file_atomic(
        &self,
        name: &str,
        bytes: &[u8],
        mode: u32,
    ) -> Result<(), FeedError> {
        let path = self.child_path(name);
        if let Some(stat) = self.stat_child(name)? {
            let file_type = FileType::from_raw_mode(stat.st_mode);
            if file_type.is_symlink() {
                return Err(FeedError::SymlinkRejected { path });
            }
            if !file_type.is_file() {
                return Err(FeedError::UnsafePath {
                    path,
                    reason: "existing target is not a regular file".to_string(),
                });
            }
        }
        let mut temp_name_opt = None;
        let mut temp_fd_opt = None;
        for _ in 0..16 {
            let candidate = temp_name(&format!(".{name}.tmp"));
            match openat(
                &self.fd,
                &candidate,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                mode_from_bits(0o600),
            ) {
                Ok(fd) => {
                    temp_name_opt = Some(candidate);
                    temp_fd_opt = Some(fd);
                    break;
                }
                Err(Errno::EXIST) => continue,
                Err(errno) => return Err(io_error_at(&path, errno)),
            }
        }
        let (Some(temp_name), Some(fd)) = (temp_name_opt, temp_fd_opt) else {
            return Err(FeedError::InvalidState {
                message: format!("could not allocate temp file for {}", path.display()),
            });
        };
        let temp_path = self.child_path(&temp_name);
        let write_result = (|| -> Result<(), FeedError> {
            let mut file = File::from(fd);
            file.write_all(bytes)
                .map_err(|source| FeedError::io(&temp_path, source))?;
            file.flush()
                .map_err(|source| FeedError::io(&temp_path, source))?;
            fchmod(&file, mode_from_bits(mode)).map_err(|errno| io_error_at(&temp_path, errno))?;
            file.sync_all()
                .map_err(|source| FeedError::io(&temp_path, source))?;
            drop(file);
            renameat(&self.fd, &temp_name, &self.fd, name)
                .map_err(|errno| io_error_at(&path, errno))?;
            fsync(&self.fd).map_err(|errno| io_error_at(&path, errno))?;
            Ok(())
        })();
        if let Err(error) = write_result {
            let _ = unlinkat(&self.fd, &temp_name, AtFlags::empty());
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn remove_file_if_exists(&self, name: &str) -> Result<(), FeedError> {
        let path = self.child_path(name);
        match unlinkat(&self.fd, name, AtFlags::empty()) {
            Ok(()) => Ok(()),
            Err(Errno::NOENT) => Ok(()),
            Err(errno) => Err(io_error_at(&path, errno)),
        }
    }

    pub(crate) fn remove_empty_dir(&self, name: &str) -> Result<(), FeedError> {
        let path = self.child_path(name);
        match unlinkat(&self.fd, name, AtFlags::REMOVEDIR) {
            Ok(()) => Ok(()),
            Err(Errno::NOENT) => Ok(()),
            Err(Errno::NOTEMPTY) => Ok(()),
            Err(errno) => Err(io_error_at(&path, errno)),
        }
    }

    pub(crate) fn rename_child(&self, old_name: &str, new_name: &str) -> Result<(), FeedError> {
        let old_path = self.child_path(old_name);
        let new_path = self.child_path(new_name);
        renameat(&self.fd, old_name, &self.fd, new_name).map_err(|errno| {
            if errno == Errno::EXIST || errno == Errno::NOTEMPTY {
                FeedError::DestinationExists { path: new_path }
            } else {
                io_error_at(&old_path, errno)
            }
        })
    }

    /// Renames a child within this directory and fails rather than replacing
    /// an existing destination (`RENAME_NOREPLACE`).
    pub(crate) fn rename_child_noreplace(
        &self,
        old_name: &str,
        new_name: &str,
    ) -> Result<(), FeedError> {
        let old_path = self.child_path(old_name);
        let new_path = self.child_path(new_name);
        renameat_with(
            &self.fd,
            old_name,
            &self.fd,
            new_name,
            RenameFlags::NOREPLACE,
        )
        .map_err(|errno| match errno {
            Errno::EXIST => FeedError::DestinationExists { path: new_path },
            other => io_error_at(&old_path, other),
        })
    }

    pub(crate) fn sync(&self) -> Result<(), FeedError> {
        fsync(&self.fd).map_err(|errno| io_error_at(&self.path, errno))
    }

    /// Lists direct child names in this pinned directory.
    pub(crate) fn entry_names(&self) -> Result<Vec<CString>, FeedError> {
        let dir = Dir::read_from(&self.fd).map_err(|errno| io_error_at(&self.path, errno))?;
        let mut names = Vec::new();
        for entry in dir {
            let entry = entry.map_err(|errno| io_error_at(&self.path, errno))?;
            let name = entry.file_name();
            if name == C_DOT || name == C_DOT_DOT {
                continue;
            }
            names.push(name.to_owned());
        }
        Ok(names)
    }

    pub(crate) fn require_absent(&self, name: &str) -> Result<(), FeedError> {
        let path = self.child_path(name);
        match self.stat_child(name)? {
            Some(stat) if FileType::from_raw_mode(stat.st_mode).is_symlink() => {
                Err(FeedError::SymlinkRejected { path })
            }
            Some(_) => Err(FeedError::DestinationExists { path }),
            None => Ok(()),
        }
    }

    pub(crate) fn set_child_mode_no_follow(&self, name: &str, mode: u32) -> Result<(), FeedError> {
        let path = self.child_path(name);
        let fd = openat(
            &self.fd,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| match errno {
            Errno::LOOP => FeedError::SymlinkRejected { path: path.clone() },
            other => io_error_at(&path, other),
        })?;
        fchmod(&fd, mode_from_bits(mode)).map_err(|errno| io_error_at(&path, errno))
    }

    /// Verifies a regular non-symlink, non-hard-linked file by opening it via
    /// this pinned directory and hashing its contents.
    pub(crate) fn verify_regular_file(
        &self,
        name: &str,
        expected_size: u64,
        expected_sha256: &str,
    ) -> Result<(u64, String), FeedError> {
        let path = self.child_path(name);
        let stat = self
            .stat_child(name)?
            .ok_or_else(|| FeedError::io(&path, io::Error::from(io::ErrorKind::NotFound)))?;
        let file_type = FileType::from_raw_mode(stat.st_mode);
        if file_type.is_symlink() {
            return Err(FeedError::SymlinkRejected { path });
        }
        if !file_type.is_file() {
            return Err(FeedError::UnsafePath {
                path,
                reason: "expected a regular file".to_string(),
            });
        }
        if stat.st_nlink != 1 {
            return Err(FeedError::UnsafePath {
                path,
                reason: "hard links are rejected".to_string(),
            });
        }
        let fd = openat(
            &self.fd,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|errno| match errno {
            Errno::LOOP => FeedError::SymlinkRejected { path: path.clone() },
            other => io_error_at(&path, other),
        })?;
        let mut file = File::from(fd);
        let mut hasher = Sha256::new();
        let mut buffer = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let read = file
                .read(&mut buffer)
                .map_err(|source| FeedError::io(&path, source))?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
            total = total.saturating_add(read as u64);
        }
        if total != expected_size {
            return Err(FeedError::SizeMismatch {
                expected: expected_size,
                actual: total,
            });
        }
        let digest = encode_lower_hex(&hasher.finalize());
        if digest != expected_sha256 {
            return Err(FeedError::ChecksumMismatch {
                expected: expected_sha256.to_string(),
                actual: digest,
            });
        }
        Ok((total, digest))
    }
}

/// Creates/opens a persistent lock file in a pinned directory, acquires an
/// exclusive advisory `flock`, and holds it for the lifetime of the guard.
/// The lock file itself is never unlinked; the kernel releases the lock when
/// the file descriptor closes, including on crash.
pub(crate) struct AdvisoryFileLock {
    _file: File,
}

impl AdvisoryFileLock {
    pub(crate) fn acquire(dir: &PinnedDir, name: &str) -> Result<Self, FeedError> {
        let path = dir.child_path(name);
        let fd = openat(
            &dir.fd,
            name,
            OFlags::RDWR | OFlags::CREATE | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            mode_from_bits(0o600),
        )
        .map_err(|errno| match errno {
            Errno::LOOP => FeedError::SymlinkRejected { path: path.clone() },
            Errno::ISDIR => FeedError::UnsafePath {
                path: path.clone(),
                reason: "lock path is a directory".to_string(),
            },
            other => io_error_at(&path, other),
        })?;
        let stat = fstat(&fd).map_err(|errno| io_error_at(&path, errno))?;
        let file_type = FileType::from_raw_mode(stat.st_mode);
        if file_type.is_symlink() {
            return Err(FeedError::SymlinkRejected { path });
        }
        if !file_type.is_file() {
            return Err(FeedError::UnsafePath {
                path,
                reason: "lock path is not a regular file".to_string(),
            });
        }
        let file = File::from(fd);
        match flock(&file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(Self { _file: file }),
            Err(errno) if errno == Errno::WOULDBLOCK || errno == Errno::AGAIN => {
                Err(FeedError::FeedBusy { path })
            }
            Err(errno) => Err(io_error_at(&path, errno)),
        }
    }
}

/// Moves a regular file between pinned directories using `renameat`, falling
/// back to a verified copy on `EXDEV`, and verifies exact size/SHA-256 at the
/// destination.
pub(crate) fn move_verified_between(
    src: &PinnedDir,
    src_name: &str,
    dst: &PinnedDir,
    dst_name: &str,
    expected_size: u64,
    expected_sha256: &str,
) -> Result<(), FeedError> {
    let src_path = src.child_path(src_name);
    let dst_path = dst.child_path(dst_name);
    match renameat_with(&src.fd, src_name, &dst.fd, dst_name, RenameFlags::NOREPLACE) {
        Ok(()) => {
            dst.verify_regular_file(dst_name, expected_size, expected_sha256)?;
            Ok(())
        }
        Err(Errno::XDEV) => {
            let src_fd = openat(
                &src.fd,
                src_name,
                OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|errno| io_error_at(&src_path, errno))?;
            let dst_fd = openat(
                &dst.fd,
                dst_name,
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                mode_from_bits(0o600),
            )
            .map_err(|errno| match errno {
                Errno::EXIST => FeedError::DestinationExists {
                    path: dst_path.clone(),
                },
                other => io_error_at(&dst_path, other),
            })?;
            let mut input = File::from(src_fd);
            let mut output = File::from(dst_fd);
            let copy_result = (|| -> Result<(), FeedError> {
                io::copy(&mut input, &mut output)
                    .map_err(|source| FeedError::io(&dst_path, source))?;
                output
                    .flush()
                    .map_err(|source| FeedError::io(&dst_path, source))?;
                fchmod(&output, mode_from_bits(0o644))
                    .map_err(|errno| io_error_at(&dst_path, errno))?;
                output
                    .sync_all()
                    .map_err(|source| FeedError::io(&dst_path, source))?;
                Ok(())
            })();
            drop(input);
            drop(output);
            if let Err(error) = copy_result {
                let _ = unlinkat(&dst.fd, dst_name, AtFlags::empty());
                return Err(error);
            }
            if let Err(error) = dst.verify_regular_file(dst_name, expected_size, expected_sha256) {
                let _ = unlinkat(&dst.fd, dst_name, AtFlags::empty());
                return Err(error);
            }
            let _ = unlinkat(&src.fd, src_name, AtFlags::empty());
            Ok(())
        }
        Err(Errno::EXIST) => Err(FeedError::DestinationExists { path: dst_path }),
        Err(errno) => Err(io_error_at(&dst_path, errno)),
    }
}

/// Removes all direct children of a pinned directory without following
/// symlinks. Returns the number of direct children removed.
pub(crate) fn clear_dir_contents(dir: &PinnedDir) -> Result<usize, FeedError> {
    let dir_iter = Dir::read_from(&dir.fd).map_err(|errno| io_error_at(dir.path(), errno))?;
    let mut names = Vec::new();
    for entry in dir_iter {
        let entry = entry.map_err(|errno| io_error_at(dir.path(), errno))?;
        let name = entry.file_name();
        if name == C_DOT || name == C_DOT_DOT {
            continue;
        }
        names.push(name.to_owned());
    }
    let mut removed = 0usize;
    for name in names {
        let display = dir.path().join(name.to_string_lossy().as_ref());
        let stat = statat(&dir.fd, &name, AtFlags::SYMLINK_NOFOLLOW)
            .map_err(|errno| io_error_at(&display, errno))?;
        let file_type = FileType::from_raw_mode(stat.st_mode);
        if file_type.is_dir() {
            let child_fd = openat(
                &dir.fd,
                &name,
                OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|errno| match errno {
                Errno::LOOP => FeedError::SymlinkRejected {
                    path: display.clone(),
                },
                other => io_error_at(&display, other),
            })?;
            let child = PinnedDir {
                fd: child_fd,
                path: display.clone(),
            };
            let _ = clear_dir_contents(&child)?;
            unlinkat(&dir.fd, &name, AtFlags::REMOVEDIR)
                .map_err(|errno| io_error_at(&display, errno))?;
        } else {
            unlinkat(&dir.fd, &name, AtFlags::empty())
                .map_err(|errno| io_error_at(&display, errno))?;
        }
        removed += 1;
    }
    Ok(removed)
}
