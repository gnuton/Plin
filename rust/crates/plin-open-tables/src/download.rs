//! Guarded streaming downloads to staging with redirect revalidation, DNS/IP
//! checks, content-length and hard byte caps, size verification, and SHA-256
//! verification.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use url::Url;

use crate::encoding::encode_lower_hex;
use crate::error::FeedError;
use crate::limits::Limits;
use crate::manifest::FeedEntry;
use crate::policy::{
    download_filename_from_url, resolve_and_validate_url, sidecar_filename_from_url,
    validate_download_url, validate_http_scheme, validate_redirect_url, validate_sidecar_url,
    HostResolver, NetworkPolicy,
};
use crate::transport::{Transport, TransportRequest};

const IO_BUFFER_BYTES: usize = 64 * 1024;

/// Result of a verified guarded download.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadedPayload {
    pub filename: String,
    pub final_url: Url,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub sha256: String,
}

/// Guarded download context combining policy, limits, resolver, and transport.
pub struct DownloadContext<'a> {
    pub policy: &'a NetworkPolicy,
    pub limits: &'a Limits,
    pub resolver: &'a dyn HostResolver,
    pub transport: &'a dyn Transport,
}

impl<'a> DownloadContext<'a> {
    pub fn new(
        policy: &'a NetworkPolicy,
        limits: &'a Limits,
        resolver: &'a dyn HostResolver,
        transport: &'a dyn Transport,
    ) -> Self {
        Self {
            policy,
            limits,
            resolver,
            transport,
        }
    }

    /// Downloads and verifies the `.vpx` payload for a manifest entry.
    pub fn download_entry(
        &self,
        entry: &FeedEntry,
        destination: &Path,
    ) -> Result<DownloadedPayload, FeedError> {
        let url = validate_download_url(&entry.download_url, self.policy)?;
        let filename = download_filename_from_url(&entry.download_url)?;
        let max_bytes = entry.size_bytes.min(self.limits.payload_max_bytes);
        if entry.size_bytes == 0 || entry.size_bytes > max_bytes {
            return Err(FeedError::OversizePayload {
                limit: max_bytes,
                actual: entry.size_bytes,
            });
        }
        let payload = self.download_guarded(
            url,
            destination,
            Some(entry.size_bytes),
            Some(entry.sha256.as_str()),
            max_bytes,
        )?;
        Ok(DownloadedPayload {
            filename,
            ..payload
        })
    }

    /// Downloads a `.vpx` URL with explicit expected size/hash (for guard
    /// tests and internal callers).
    pub fn download_vpx_url(
        &self,
        raw_url: &str,
        destination: &Path,
        expected_size: u64,
        expected_sha256: &str,
        max_bytes: u64,
    ) -> Result<DownloadedPayload, FeedError> {
        let url = validate_download_url(raw_url, self.policy)?;
        let filename = download_filename_from_url(raw_url)?;
        if expected_size == 0 {
            return Err(FeedError::SizeMismatch {
                expected: 0,
                actual: 0,
            });
        }
        if expected_size > max_bytes {
            return Err(FeedError::OversizePayload {
                limit: max_bytes,
                actual: expected_size,
            });
        }
        let payload = self.download_guarded(
            url,
            destination,
            Some(expected_size),
            Some(expected_sha256),
            max_bytes,
        )?;
        Ok(DownloadedPayload {
            filename,
            ..payload
        })
    }

    /// Downloads a text/metadata sidecar with per-file and cumulative limits.
    pub fn download_sidecar_url(
        &self,
        raw_url: &str,
        destination: &Path,
        expected_size: Option<u64>,
        expected_sha256: Option<&str>,
        total_sidecar_bytes: &mut u64,
    ) -> Result<DownloadedPayload, FeedError> {
        let url = validate_sidecar_url(raw_url, self.policy)?;
        let filename = sidecar_filename_from_url(raw_url)?;
        let remaining = self
            .limits
            .sidecar_total_max_bytes
            .saturating_sub(*total_sidecar_bytes);
        let max_bytes = self.limits.sidecar_max_bytes.min(remaining);
        if max_bytes == 0 || expected_size.is_some_and(|size| size == 0 || size > max_bytes) {
            return Err(FeedError::OversizePayload {
                limit: max_bytes,
                actual: expected_size.unwrap_or(0),
            });
        }
        let payload =
            self.download_guarded(url, destination, expected_size, expected_sha256, max_bytes)?;
        *total_sidecar_bytes = total_sidecar_bytes.saturating_add(payload.size_bytes);
        if *total_sidecar_bytes > self.limits.sidecar_total_max_bytes {
            let _ = fs::remove_file(destination);
            return Err(FeedError::OversizePayload {
                limit: self.limits.sidecar_total_max_bytes,
                actual: *total_sidecar_bytes,
            });
        }
        Ok(DownloadedPayload {
            filename,
            ..payload
        })
    }

    fn download_guarded(
        &self,
        mut current: Url,
        destination: &Path,
        expected_size: Option<u64>,
        expected_sha256: Option<&str>,
        max_bytes: u64,
    ) -> Result<DownloadedPayload, FeedError> {
        let mut redirects_followed = 0usize;
        let final_response = loop {
            validate_http_scheme(current.as_str())?;
            let resolved = resolve_and_validate_url(&current, self.policy, self.resolver)?;
            let request = TransportRequest {
                url: current.clone(),
                resolved_addrs: resolved,
            };
            let response = self.transport.fetch(&request)?;
            if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
                if redirects_followed >= self.limits.max_redirects {
                    return Err(FeedError::RedirectLimitExceeded {
                        limit: self.limits.max_redirects,
                    });
                }
                let Some(location) = response.location else {
                    return Err(FeedError::MissingLocation);
                };
                if location
                    .chars()
                    .any(|character| character.is_control() || character.is_whitespace())
                {
                    return Err(FeedError::UrlRejected {
                        url: location,
                        reason: "redirect Location contains whitespace or control characters"
                            .to_string(),
                    });
                }
                let joined = current
                    .join(&location)
                    .map_err(|error| FeedError::UrlRejected {
                        url: location.clone(),
                        reason: format!("invalid redirect Location: {error}"),
                    })?;
                validate_http_scheme(joined.as_str())?;
                let next = validate_redirect_url(joined.as_str(), self.policy)?;
                redirects_followed += 1;
                current = next;
                continue;
            }
            if (200..=299).contains(&response.status) {
                break response;
            }
            return Err(FeedError::HttpStatus {
                url: current.to_string(),
                status: response.status,
            });
        };

        let hard_cap = match expected_size {
            Some(expected) => max_bytes.min(expected),
            None => max_bytes,
        };
        if hard_cap == 0 {
            return Err(FeedError::SizeMismatch {
                expected: expected_size.unwrap_or(0),
                actual: 0,
            });
        }
        if let Some(content_length) = final_response.content_length {
            if content_length > hard_cap {
                return Err(FeedError::OversizePayload {
                    limit: hard_cap,
                    actual: content_length,
                });
            }
            if let Some(expected) = expected_size {
                if content_length != expected {
                    return Err(FeedError::SizeMismatch {
                        expected,
                        actual: content_length,
                    });
                }
            }
        }

        let mut cleanup = FileCleanupGuard::new();
        let mut file = open_new_private_file(destination)?;
        cleanup.arm(destination.to_path_buf());
        let mut hasher = Sha256::new();
        let mut reader = final_response.body;
        let mut buffer = vec![0u8; IO_BUFFER_BYTES];
        let mut total = 0u64;
        loop {
            let read = reader
                .read(&mut buffer)
                .map_err(|source| FeedError::Transport {
                    message: format!("failed reading response body: {source}"),
                })?;
            if read == 0 {
                break;
            }
            let read_u64 = read as u64;
            total = total.saturating_add(read_u64);
            if total > hard_cap {
                return Err(FeedError::OversizePayload {
                    limit: hard_cap,
                    actual: total,
                });
            }
            file.write_all(&buffer[..read])
                .map_err(|source| FeedError::io(destination, source))?;
            hasher.update(&buffer[..read]);
        }
        file.flush()
            .map_err(|source| FeedError::io(destination, source))?;
        file.sync_all()
            .map_err(|source| FeedError::io(destination, source))?;
        drop(file);

        if let Some(expected) = expected_size {
            if total != expected {
                return Err(FeedError::SizeMismatch {
                    expected,
                    actual: total,
                });
            }
        }
        let streamed_sha256 = encode_lower_hex(&hasher.finalize());
        if let Some(expected) = expected_sha256 {
            if streamed_sha256 != expected {
                return Err(FeedError::ChecksumMismatch {
                    expected: expected.to_string(),
                    actual: streamed_sha256,
                });
            }
        }
        let (disk_size, disk_sha256) = verify_regular_file(destination)?;
        if let Some(expected) = expected_size {
            if disk_size != expected {
                return Err(FeedError::SizeMismatch {
                    expected,
                    actual: disk_size,
                });
            }
        }
        if let Some(expected) = expected_sha256 {
            if disk_sha256 != expected {
                return Err(FeedError::ChecksumMismatch {
                    expected: expected.to_string(),
                    actual: disk_sha256,
                });
            }
        }
        cleanup.disarm();
        Ok(DownloadedPayload {
            filename: String::new(),
            final_url: current,
            path: destination.to_path_buf(),
            size_bytes: disk_size,
            sha256: disk_sha256,
        })
    }
}

struct FileCleanupGuard {
    path: Option<PathBuf>,
}

impl FileCleanupGuard {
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

impl Drop for FileCleanupGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_file(path);
        }
    }
}

fn open_new_private_file(path: &Path) -> Result<File, FeedError> {
    use std::os::unix::fs::OpenOptionsExt;
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(file) => Ok(file),
        Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(FeedError::DestinationExists {
                path: path.to_path_buf(),
            })
        }
        Err(source) => Err(FeedError::io(path, source)),
    }
}

/// Verifies that `path` is a regular, non-symlink, non-hard-linked file and
/// returns its size and SHA-256.
pub fn verify_regular_file(path: &Path) -> Result<(u64, String), FeedError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| FeedError::io(path, source))?;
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
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.nlink() != 1 {
            return Err(FeedError::UnsafePath {
                path: path.to_path_buf(),
                reason: "hard links are rejected".to_string(),
            });
        }
    }
    let mut file = File::open(path).map_err(|source| FeedError::io(path, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; IO_BUFFER_BYTES];
    let mut total = 0u64;
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|source| FeedError::io(path, source))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total = total.saturating_add(read as u64);
    }
    if total != metadata.len() {
        return Err(FeedError::SizeMismatch {
            expected: metadata.len(),
            actual: total,
        });
    }
    Ok((total, encode_lower_hex(&hasher.finalize())))
}
