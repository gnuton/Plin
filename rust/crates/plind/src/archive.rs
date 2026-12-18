//! Deterministic, traversal-safe `.tar.gz` archive helpers built on pure Rust
//! `tar` and `flate2` crates.

use std::collections::BTreeSet;
use std::io::{Cursor, Read, Write};

use flate2::read::GzDecoder;
use flate2::{Compression, GzBuilder};
use tar::{Archive, Builder, EntryType, Header};

use crate::error::DaemonError;
use crate::util::{is_safe_archive_name, validate_relative_path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    pub max_members: usize,
    pub max_member_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            max_members: 256,
            max_member_bytes: 16 * 1024 * 1024,
            max_total_bytes: 32 * 1024 * 1024,
        }
    }
}

/// Writes deterministic regular-file-only entries into a gzip-compressed tar
/// archive. Entries are sorted by name, modes are 0644, uid/gid and mtimes are
/// zero, and no directory/symlink/hardlink entries are emitted.
pub fn write_tar_gz(entries: &[ArchiveEntry]) -> Result<Vec<u8>, DaemonError> {
    let mut sorted: Vec<&ArchiveEntry> = entries.iter().collect();
    sorted.sort_by(|left, right| left.name.cmp(&right.name));
    let mut names = BTreeSet::new();
    for entry in &sorted {
        validate_relative_path(&entry.name)?;
        if !names.insert(entry.name.as_str()) {
            return Err(DaemonError::Archive {
                message: format!("duplicate archive entry `{}`", entry.name),
            });
        }
    }

    let gz = GzBuilder::new()
        .mtime(0)
        .operating_system(255)
        .write(Vec::new(), Compression::default());
    let mut builder = Builder::new(gz);
    for entry in sorted {
        let mut header = Header::new_gnu();
        header.set_entry_type(EntryType::Regular);
        header.set_mode(0o644);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(0);
        header.set_size(entry.data.len() as u64);
        builder
            .append_data(&mut header, &entry.name, entry.data.as_slice())
            .map_err(|source| DaemonError::Archive {
                message: format!("failed to append archive entry {}: {source}", entry.name),
            })?;
    }
    let gz = builder
        .into_inner()
        .map_err(|source| DaemonError::Archive {
            message: format!("failed to finish tar stream: {source}"),
        })?;
    let bytes = gz.finish().map_err(|source| DaemonError::Archive {
        message: format!("failed to finish gzip stream: {source}"),
    })?;
    Ok(bytes)
}

/// Reads a `.tar.gz` archive, accepting only regular files whose exact names
/// pass `allowed` and size/count limits. Path traversal, absolute paths,
/// symlinks, hard links, duplicates, and unknown entries are rejected.
pub fn read_tar_gz(
    bytes: &[u8],
    limits: ArchiveLimits,
    allowed: impl Fn(&str) -> bool,
) -> Result<Vec<ArchiveEntry>, DaemonError> {
    let decoder = GzDecoder::new(Cursor::new(bytes));
    let mut archive = Archive::new(decoder);
    let entries = archive.entries().map_err(|source| DaemonError::Archive {
        message: format!("failed to read gzip/tar archive: {source}"),
    })?;
    let mut seen = BTreeSet::new();
    let mut total: u64 = 0;
    let mut output = Vec::new();
    for entry in entries {
        let mut entry = entry.map_err(|source| DaemonError::Archive {
            message: format!("invalid archive entry: {source}"),
        })?;
        let entry_type = entry.header().entry_type();
        if entry_type != EntryType::Regular {
            return Err(DaemonError::Archive {
                message: format!(
                    "archive entry is not a regular file (type {:?})",
                    entry_type.as_byte() as char
                ),
            });
        }
        let path_bytes = entry.path_bytes().into_owned();
        let name = String::from_utf8(path_bytes).map_err(|_| DaemonError::Archive {
            message: "archive entry name is not valid UTF-8".to_string(),
        })?;
        if validate_relative_path(&name).is_err() || !is_safe_archive_name(&name) {
            return Err(DaemonError::Archive {
                message: format!("unsafe archive entry name `{name}`"),
            });
        }
        if !allowed(&name) {
            return Err(DaemonError::Archive {
                message: format!("archive entry `{name}` is not on the allowlist"),
            });
        }
        if !seen.insert(name.clone()) {
            return Err(DaemonError::Archive {
                message: format!("duplicate archive entry `{name}`"),
            });
        }
        if output.len() >= limits.max_members {
            return Err(DaemonError::Archive {
                message: format!("archive has more than {} entries", limits.max_members),
            });
        }
        let header_size = entry.size();
        if header_size > limits.max_member_bytes {
            return Err(DaemonError::Archive {
                message: format!(
                    "archive entry `{name}` exceeds the {}-byte limit",
                    limits.max_member_bytes
                ),
            });
        }
        total = total
            .checked_add(header_size)
            .ok_or_else(|| DaemonError::Archive {
                message: "archive size overflow".to_string(),
            })?;
        if total > limits.max_total_bytes {
            return Err(DaemonError::Archive {
                message: format!(
                    "archive exceeds the {}-byte total limit",
                    limits.max_total_bytes
                ),
            });
        }
        let mut data = Vec::new();
        let mut limited = entry.by_ref().take(header_size.saturating_add(1));
        limited
            .read_to_end(&mut data)
            .map_err(|source| DaemonError::Archive {
                message: format!("failed to read archive entry `{name}`: {source}"),
            })?;
        if data.len() as u64 != header_size {
            return Err(DaemonError::Archive {
                message: format!(
                    "archive entry `{name}` size mismatch (header {header_size}, read {})",
                    data.len()
                ),
            });
        }
        output.push(ArchiveEntry { name, data });
    }
    Ok(output)
}

/// Reads an archive from a filesystem path with a size cap before decompression.
pub fn read_tar_gz_file(
    path: &std::path::Path,
    compressed_max_bytes: u64,
    limits: ArchiveLimits,
    allowed: impl Fn(&str) -> bool,
) -> Result<Vec<ArchiveEntry>, DaemonError> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|source| DaemonError::io(path, source))?;
    if metadata.file_type().is_symlink() {
        return Err(DaemonError::forbidden(format!(
            "refusing symlink archive {}",
            path.display()
        )));
    }
    if !metadata.file_type().is_file() {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("{} is not a regular file", path.display()),
        ));
    }
    let archive_size = metadata.len();
    if archive_size > compressed_max_bytes {
        return Err(DaemonError::Archive {
            message: format!(
                "archive {} exceeds the {compressed_max_bytes}-byte compressed size limit",
                path.display()
            ),
        });
    }
    let bytes = crate::util::read_file_strict(path)?;
    read_tar_gz(&bytes, limits, allowed)
}

/// Writes an archive file atomically with mode 0600 after symlink checks.
pub fn write_tar_gz_file(
    path: &std::path::Path,
    entries: &[ArchiveEntry],
) -> Result<(), DaemonError> {
    let bytes = write_tar_gz(entries)?;
    crate::util::write_file_atomic(path, &bytes, 0o600)
}

/// Helper used by tests/fixtures to produce a deliberately unsafe archive.
/// Builds raw tar headers so traversal/absolute names and symlink entries can
/// be exercised against the reader.
pub fn write_raw_tar_gz(entries: &[(String, Vec<u8>, u8)]) -> Result<Vec<u8>, DaemonError> {
    fn write_octal(field: &mut [u8], value: u64) {
        let width = field.len() - 1;
        let text = format!("{value:0width$o}", width = width);
        field[..width].copy_from_slice(&text.as_bytes()[..width.min(text.len())]);
        field[width] = 0;
    }
    let mut tar_bytes: Vec<u8> = Vec::new();
    for (name, data, type_byte) in entries {
        let mut header = [0u8; 512];
        let name_bytes = name.as_bytes();
        let copy_len = name_bytes.len().min(100);
        header[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
        header[100..108].copy_from_slice(b"0000644\0");
        header[108..116].copy_from_slice(b"0000000\0");
        header[116..124].copy_from_slice(b"0000000\0");
        write_octal(
            &mut header[124..136],
            if *type_byte == b'2' {
                0
            } else {
                data.len() as u64
            },
        );
        write_octal(&mut header[136..148], 0);
        header[148..156].copy_from_slice(b"        ");
        header[156] = *type_byte;
        if *type_byte == b'2' {
            header[157..163].copy_from_slice(b"target");
        }
        header[257..263].copy_from_slice(b"ustar\0");
        header[263..265].copy_from_slice(b"00");
        let checksum: u64 = header.iter().map(|byte| u64::from(*byte)).sum();
        let checksum_text = format!("{checksum:06o}\0 ");
        header[148..156].copy_from_slice(checksum_text.as_bytes());
        tar_bytes.extend_from_slice(&header);
        if *type_byte != b'2' {
            tar_bytes.extend_from_slice(data);
            let padding = (512 - (data.len() % 512)) % 512;
            tar_bytes.extend(std::iter::repeat_n(0u8, padding));
        }
    }
    tar_bytes.extend(std::iter::repeat_n(0u8, 1024));
    let mut gz = GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), Compression::default());
    gz.write_all(&tar_bytes)
        .map_err(|source| DaemonError::Archive {
            message: source.to_string(),
        })?;
    gz.finish().map_err(|source| DaemonError::Archive {
        message: source.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn round_trips_deterministically() {
        let entries = vec![
            ArchiveEntry {
                name: "b.txt".to_string(),
                data: b"second".to_vec(),
            },
            ArchiveEntry {
                name: "a.txt".to_string(),
                data: b"first".to_vec(),
            },
        ];
        let first = write_tar_gz(&entries).unwrap();
        let second = write_tar_gz(&entries).unwrap();
        assert_eq!(Sha256::digest(&first), Sha256::digest(&second));
        let read = read_tar_gz(&first, ArchiveLimits::default(), |name| {
            matches!(name, "a.txt" | "b.txt")
        })
        .unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].name, "a.txt");
        assert_eq!(read[0].data, b"first");
        assert_eq!(read[1].name, "b.txt");
    }

    #[test]
    fn rejects_unknown_and_non_regular_entries() {
        let entries = vec![ArchiveEntry {
            name: "config.toml".to_string(),
            data: b"x".to_vec(),
        }];
        let bytes = write_tar_gz(&entries).unwrap();
        let err = read_tar_gz(&bytes, ArchiveLimits::default(), |_| false).unwrap_err();
        assert!(err.to_string().contains("allowlist"), "{err}");

        let symlink = write_raw_tar_gz(&[("config.toml".to_string(), Vec::new(), b'2')]).unwrap();
        let err = read_tar_gz(&symlink, ArchiveLimits::default(), |_| true).unwrap_err();
        assert!(err.to_string().contains("regular file"), "{err}");
    }

    #[test]
    fn rejects_traversal_names_even_if_allowed() {
        let bytes = write_raw_tar_gz(&[("../escape".to_string(), b"x".to_vec(), b'0')]).unwrap();
        let err = read_tar_gz(&bytes, ArchiveLimits::default(), |_| true).unwrap_err();
        assert!(
            err.to_string().contains("unsafe archive entry name"),
            "{err}"
        );
    }
}
