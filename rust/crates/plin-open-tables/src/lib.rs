#![forbid(unsafe_code)]
//! Open Tables feed for Plin: strict signed manifest parsing (schema 1),
//! RFC 8785 JCS canonicalization and Ed25519 verification, curation policy and
//! license allowlist, guarded HTTPS downloads (host denylist, DNS/public-IP
//! checks, redirect revalidation, payload allowlist, streaming caps, SHA-256),
//! and locked staged atomic install with provenance and attribution.
//!
//! The feed is off by default and never installs on startup. Plin never writes
//! `.info`; VPinFE imports activated tables and owns `.info` writes.

mod dirfs;
pub mod download;
pub mod encoding;
pub mod error;
pub mod install;
pub mod jcs;
pub mod keys;
pub mod limits;
pub mod manifest;
pub mod policy;
pub mod transport;

pub use download::{verify_regular_file, DownloadContext, DownloadedPayload};
pub use ed25519_dalek::SigningKey;
pub use encoding::{
    decode_base64_standard, decode_lower_hex, encode_base64_standard, encode_lower_hex, sha256_hex,
};
pub use error::FeedError;
pub use install::{
    FeedCursor, FeedState, FeedStatus, FeedStore, InstallOutcome, InstalledEntry, InstalledState,
    ProvenanceFile, ProvenanceRecord, UninstallOutcome,
};
pub use keys::{
    validate_key_id, KeyInfo, SignerKey, TrustStore, ED25519_ALGORITHM,
    EMBEDDED_PRODUCTION_KEY_FILES,
};
pub use limits::{
    Limits, DEFAULT_MANIFEST_MAX_BYTES, DEFAULT_MAX_ENTRIES, DEFAULT_MAX_REDIRECTS,
    DEFAULT_SIDECAR_MAX_BYTES, DEFAULT_SIDECAR_TOTAL_MAX_BYTES, MAX_TABLE_PAYLOAD_BYTES,
};
pub use manifest::{
    classify_feed_id, load_verified_manifest, read_manifest_bytes, sign_feed, validate_entry_id,
    verify_manifest_bytes, Compatibility, Feed, FeedClass, FeedEntry, FeedSignature, VerifiedFeed,
    VerifiedSignatures, ALLOWED_LICENSES, ENTRY_ID_MAX_LEN, FEED_SCHEMA, PRODUCTION_FEED_ID,
    SUPPORTED_RUNTIME, TEST_FEED_ID_PREFIX,
};
pub use policy::{
    denied_host_reason, download_filename_from_url, is_public_ip, normalize_host,
    resolve_and_validate_url, sidecar_filename_from_url, validate_download_url,
    validate_http_scheme, validate_payload_filename, validate_redirect_url, validate_reference_url,
    validate_sidecar_url, validate_url_syntax, HostResolver, NetworkPolicy, PayloadKind,
    StaticResolver, SystemResolver, UrlRole, DENIED_HOST_LABELS, DENIED_HOST_SUFFIXES,
};
pub use transport::{
    FixtureReply, FixtureTransport, HttpsTransport, TestLoopbackTransport, Transport,
    TransportRequest, TransportResponse,
};
