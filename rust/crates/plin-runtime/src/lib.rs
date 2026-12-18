#![forbid(unsafe_code)]
//! Signed runtime manifests, verification, atomic staging/activation, and
//! rollback for Plin.
//!
//! * Manifest schema v1: [`RuntimeManifest`] with `schema`, `signed`, and
//!   `signatures`. Signatures are Ed25519 over the deterministic canonical
//!   payload defined in [`manifest`] (`signed` serialized compactly with
//!   files sorted by path; `signatures` excluded).
//! * Public keys are 32-byte lowercase hex values in a [`TrustStore`] keyed
//!   by `key_id`; signatures are 64-byte lowercase hex values. Verification
//!   requires at least one trusted valid signature and ignores unknown key
//!   IDs otherwise.
//! * [`VerifyPolicy`] enforces allowed targets/adapters and a numeric
//!   `glibc_floor <= max_glibc`.
//! * [`verify_payload`] checks an allowlist-only payload directory:
//!   regular files, sizes, SHA-256 hashes, no symlinks, no unlisted entries.
//! * [`RuntimeStore`] stages only listed files under a private temp directory,
//!   re-verifies the staged copy, writes `manifest.json`, atomically renames
//!   the runtime into place, updates the active pointer atomically, and
//!   supports activation and rollback while retaining previous runtimes.
//!
//! No private keys or committed key files exist in this crate; tests create
//! ephemeral in-process keys only.

mod error;
mod glibc;
mod manifest;
mod store;
mod trust;
mod verify;

pub use error::RuntimeError;
pub use glibc::GlibcVersion;
pub use manifest::{
    canonical_payload_bytes, validate_relative_manifest_path, validate_runtime_id, RuntimeFile,
    RuntimeManifest, RuntimeSignature, SignedRuntime, ED25519_ALGORITHM, RUNTIME_MANIFEST_SCHEMA,
};
pub use store::RuntimeStore;
pub use trust::TrustStore;
pub use verify::{
    verify_manifest, verify_payload, verify_policy, verify_signature, VerifiedRuntime, VerifyPolicy,
};
