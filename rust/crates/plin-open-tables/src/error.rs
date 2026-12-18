use std::io;
use std::path::PathBuf;

use thiserror::Error;

use plin_core::PlinError;

/// Errors produced by Open Tables manifest validation, signature checks,
/// download guards, and feed store operations.
#[derive(Debug, Error)]
pub enum FeedError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Core(#[from] PlinError),
    #[error("malformed feed manifest JSON: {message}")]
    MalformedJson { message: String },
    #[error("unsupported feed manifest schema {0} (expected 1)")]
    UnsupportedSchema(u32),
    #[error("invalid feed manifest field `{field}`: {message}")]
    ManifestInvalid { field: String, message: String },
    #[error("feed manifest exceeds the {limit}-byte limit (found {actual} bytes)")]
    ManifestTooLarge { limit: u64, actual: u64 },
    #[error("feed manifest has {actual} entries, exceeding the limit of {limit}")]
    TooManyEntries { limit: usize, actual: usize },
    #[error("duplicate feed entry id `{id}`")]
    DuplicateEntryId { id: String },
    #[error("unsupported feed id `{feed_id}` (expected `plin-open-tables` or a `test.` feed id)")]
    UnsupportedFeedId { feed_id: String },
    #[error("invalid URL in `{field}` (`{value}`): {reason}")]
    InvalidUrl {
        field: String,
        value: String,
        reason: String,
    },
    #[error("URL `{url}` rejected: {reason}")]
    UrlRejected { url: String, reason: String },
    #[error("URL `{url}` is not HTTPS; the production feed policy requires HTTPS")]
    NonHttpsUrl { url: String },
    #[error("URL scheme `{scheme}` is not allowed (only HTTPS is allowed)")]
    UnsupportedScheme { scheme: String },
    #[error("URL host `{host}` is on the denied host list: {reason}")]
    HostDenied { host: String, reason: String },
    #[error("host `{host}` resolved to non-public address `{address}`")]
    NonPublicAddress { host: String, address: String },
    #[error("could not resolve host `{host}`: {reason}")]
    DnsResolution { host: String, reason: String },
    #[error("payload filename `{name}` rejected: {reason}")]
    PayloadFilenameRejected { name: String, reason: String },
    #[error("too many redirects (limit {limit})")]
    RedirectLimitExceeded { limit: usize },
    #[error("HTTP redirect response is missing a Location header")]
    MissingLocation,
    #[error("HTTP request to `{url}` returned status {status}")]
    HttpStatus { url: String, status: u16 },
    #[error("malformed HTTP response header `{header}`: {reason}")]
    MalformedHeader { header: String, reason: String },
    #[error("transport error: {message}")]
    Transport { message: String },
    #[error("payload exceeds the configured limit of {limit} bytes (received {actual} bytes)")]
    OversizePayload { limit: u64, actual: u64 },
    #[error("payload size mismatch: expected {expected} bytes, found {actual}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("payload SHA-256 mismatch: expected {expected}, found {actual}")]
    ChecksumMismatch { expected: String, actual: String },
    #[error("refusing symlink path: {path}")]
    SymlinkRejected { path: PathBuf },
    #[error("unsafe path `{path}`: {reason}")]
    UnsafePath { path: PathBuf, reason: String },
    #[error("unsupported signature algorithm `{algorithm}`; only `ed25519` is supported")]
    UnsupportedAlgorithm { algorithm: String },
    #[error("invalid base64 in `{field}`: {reason}")]
    InvalidBase64 { field: String, reason: String },
    #[error("invalid key material for key_id `{key_id}`: {reason}")]
    InvalidKey { key_id: String, reason: String },
    #[error("duplicate trusted key id `{key_id}`")]
    DuplicateKeyId { key_id: String },
    #[error("private key material is only allowed in test key fixtures under feed/fixtures/keys/ and marked test_only: {path}")]
    PrivateKeyMaterialRejected { path: PathBuf },
    #[error(
        "test-only key `{key_id}` is not allowed to sign or verify production feed id `{feed_id}`"
    )]
    TestKeyNotAllowedForProduction { key_id: String, feed_id: String },
    #[error("test feed id `{feed_id}` must be signed by test-only test keys, not `{key_id}`")]
    NonTestKeyForTestFeed { key_id: String, feed_id: String },
    #[error("no trusted key among signature key ids {key_ids:?}")]
    UnknownKey { key_ids: Vec<String> },
    #[error("signature verification failed for trusted key(s) {key_ids:?}")]
    InvalidSignature { key_ids: Vec<String> },
    #[error("the Open Tables feed is disabled; run `plin feed enable --accept-policy` first")]
    FeedDisabled,
    #[error(
        "feed automation is disabled; run `plin feed enable --accept-policy --automation` first"
    )]
    AutomationDisabled,
    #[error("the Open Tables curation and automation policy must be explicitly accepted before enabling the feed")]
    PolicyNotAccepted,
    #[error("another feed operation holds the lock at {path}")]
    FeedBusy { path: PathBuf },
    #[error("installed destination already exists: {path}")]
    DestinationExists { path: PathBuf },
    #[error("feed entry `{id}` is not installed")]
    EntryNotInstalled { id: String },
    #[error("feed entry `{id}` not found in manifest")]
    EntryNotFound { id: String },
    #[error("feed version rollback rejected for `{feed_id}`: accepted version {accepted}, offered {offered}")]
    FeedVersionRollback {
        feed_id: String,
        accepted: u64,
        offered: u64,
    },
    #[error("feed version {version} for `{feed_id}` was already accepted with different manifest content")]
    FeedVersionConflict { feed_id: String, version: u64 },
    #[error("entry `{entry_id}` version {offered} must be strictly greater than installed version {installed}; uninstall first to downgrade or reinstall")]
    VersionNotGreater {
        entry_id: String,
        installed: String,
        offered: String,
    },
    #[error("invalid feed state: {message}")]
    InvalidState { message: String },
}

impl FeedError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }

    /// Stable machine-readable error kind for CLI JSON reports.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Io { .. } | Self::Core(_) => "io",
            Self::MalformedJson { .. } => "malformed_json",
            Self::UnsupportedSchema(_) => "unsupported_schema",
            Self::ManifestInvalid { .. } => "manifest_invalid",
            Self::ManifestTooLarge { .. } => "manifest_too_large",
            Self::TooManyEntries { .. } => "too_many_entries",
            Self::DuplicateEntryId { .. } => "duplicate_entry_id",
            Self::UnsupportedFeedId { .. } => "unsupported_feed_id",
            Self::InvalidUrl { .. } => "invalid_url",
            Self::UrlRejected { .. } => "url_rejected",
            Self::NonHttpsUrl { .. } => "non_https_url",
            Self::UnsupportedScheme { .. } => "unsupported_scheme",
            Self::HostDenied { .. } => "host_denied",
            Self::NonPublicAddress { .. } => "non_public_address",
            Self::DnsResolution { .. } => "dns_resolution",
            Self::PayloadFilenameRejected { .. } => "payload_filename_rejected",
            Self::RedirectLimitExceeded { .. } => "redirect_limit_exceeded",
            Self::MissingLocation => "missing_location",
            Self::HttpStatus { .. } => "http_status",
            Self::MalformedHeader { .. } => "malformed_header",
            Self::Transport { .. } => "transport",
            Self::OversizePayload { .. } => "oversize_payload",
            Self::SizeMismatch { .. } => "size_mismatch",
            Self::ChecksumMismatch { .. } => "checksum_mismatch",
            Self::SymlinkRejected { .. } => "symlink_rejected",
            Self::UnsafePath { .. } => "unsafe_path",
            Self::UnsupportedAlgorithm { .. } => "unsupported_algorithm",
            Self::InvalidBase64 { .. } => "invalid_base64",
            Self::InvalidKey { .. } => "invalid_key",
            Self::DuplicateKeyId { .. } => "duplicate_key_id",
            Self::PrivateKeyMaterialRejected { .. } => "private_key_material_rejected",
            Self::TestKeyNotAllowedForProduction { .. } => "test_key_not_allowed_for_production",
            Self::NonTestKeyForTestFeed { .. } => "non_test_key_for_test_feed",
            Self::UnknownKey { .. } => "unknown_key",
            Self::InvalidSignature { .. } => "invalid_signature",
            Self::FeedDisabled => "feed_disabled",
            Self::AutomationDisabled => "automation_disabled",
            Self::PolicyNotAccepted => "policy_not_accepted",
            Self::FeedBusy { .. } => "feed_busy",
            Self::DestinationExists { .. } => "destination_exists",
            Self::EntryNotInstalled { .. } => "entry_not_installed",
            Self::EntryNotFound { .. } => "entry_not_found",
            Self::FeedVersionRollback { .. } => "feed_version_rollback",
            Self::FeedVersionConflict { .. } => "feed_version_conflict",
            Self::VersionNotGreater { .. } => "version_not_greater",
            Self::InvalidState { .. } => "invalid_state",
        }
    }
}
