use std::io;
use std::path::PathBuf;

use thiserror::Error;

use plin_core::PlinError;

/// Errors produced by runtime manifest verification and storage operations.
#[derive(Debug, Error)]
pub enum RuntimeError {
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error(transparent)]
    Core(#[from] PlinError),
    #[error("malformed runtime manifest JSON: {message}")]
    MalformedJson { message: String },
    #[error("unsupported runtime manifest schema {0} (expected 1)")]
    UnsupportedSchema(u32),
    #[error("invalid manifest field `{field}`: {message}")]
    ManifestInvalid { field: String, message: String },
    #[error("duplicate file path in manifest: `{path}`")]
    DuplicatePath { path: String },
    #[error("invalid manifest file path `{path}`: {reason}")]
    InvalidFilePath { path: String, reason: String },
    #[error("unsupported signature algorithm `{algorithm}`; only `ed25519` is supported")]
    UnsupportedAlgorithm { algorithm: String },
    #[error("invalid hex in `{field}`: {reason}")]
    InvalidHex { field: String, reason: String },
    #[error("invalid public key for key_id `{key_id}`: {reason}")]
    InvalidPublicKey { key_id: String, reason: String },
    #[error("duplicate trusted key id `{key_id}`")]
    DuplicateKeyId { key_id: String },
    #[error("manifest policy rejected {field} `{value}`: {message}")]
    PolicyRejected {
        field: String,
        value: String,
        message: String,
    },
    #[error("manifest signature verification failed: no trusted key among signature key ids {key_ids:?}")]
    UnknownKey { key_ids: Vec<String> },
    #[error("manifest signature verification failed for trusted key(s) {key_ids:?}")]
    InvalidSignature { key_ids: Vec<String> },
    #[error("refusing symlink path: {path}")]
    SymlinkRejected { path: PathBuf },
    #[error("payload root is not a directory: {path}")]
    PayloadRootNotDirectory { path: PathBuf },
    #[error("payload entry name is not valid UTF-8: {path}")]
    InvalidPayloadPath { path: PathBuf },
    #[error("missing payload file: `{path}`")]
    MissingFile { path: String },
    #[error("unlisted payload entry: `{path}`")]
    UnlistedEntry { path: String },
    #[error("payload path `{path}` is a directory, expected a regular file")]
    DirectoryAtFilePath { path: String },
    #[error("payload file size mismatch for `{path}`: expected {expected}, found {actual}")]
    SizeMismatch {
        path: String,
        expected: u64,
        actual: u64,
    },
    #[error("payload file SHA-256 mismatch for `{path}`")]
    HashMismatch { path: String },
    #[error("runtime `{runtime_id}` is already installed with a different manifest")]
    RuntimeAlreadyExists { runtime_id: String },
    #[error("runtime `{runtime_id}` is not installed")]
    RuntimeNotInstalled { runtime_id: String },
    #[error("no active runtime is recorded")]
    NoActiveRuntime,
    #[error("no previous runtime is available for rollback")]
    NoPreviousRuntime,
    #[error("invalid runtime store state: {message}")]
    InvalidState { message: String },
}

impl RuntimeError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
