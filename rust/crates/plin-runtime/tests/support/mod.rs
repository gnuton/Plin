#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};

use ed25519_dalek::{Signer, SigningKey};
use plin_runtime::{
    GlibcVersion, RuntimeFile, RuntimeManifest, RuntimeSignature, SignedRuntime, TrustStore,
    VerifyPolicy,
};
use sha2::{Digest, Sha256};

pub const TARGET: &str = "linux-x86_64";
pub const VPX_COMMIT: &str = "01908a0fb";

pub struct TestSigner {
    pub key_id: String,
    key: SigningKey,
}

impl TestSigner {
    /// TEST ONLY: deterministic seed-derived ephemeral key, not a secret.
    pub fn new(seed: u8, key_id: &str) -> Self {
        Self {
            key_id: key_id.to_string(),
            key: SigningKey::from_bytes(&[seed; 32]),
        }
    }

    pub fn public_hex(&self) -> String {
        encode_hex(self.key.verifying_key().as_bytes())
    }

    pub fn sign(&self, manifest: &mut RuntimeManifest) {
        let signature = self.key.sign(&manifest.signed.canonical_bytes().unwrap());
        manifest.signatures.push(RuntimeSignature {
            key_id: self.key_id.clone(),
            algorithm: "ed25519".to_string(),
            signature: encode_hex(&signature.to_bytes()),
        });
    }

    pub fn trust(&self) -> TrustStore {
        TrustStore::new()
            .with_hex(self.key_id.clone(), &self.public_hex())
            .unwrap()
    }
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

pub fn sha256_hex(bytes: &[u8]) -> String {
    encode_hex(Sha256::digest(bytes).as_slice())
}

pub fn sample_files() -> Vec<(String, Vec<u8>, bool)> {
    vec![
        (
            "VPinballX_BGFX".to_string(),
            b"#!/bin/sh\necho fake vpx runtime\n".to_vec(),
            true,
        ),
        (
            "plugins/libb2s.so".to_string(),
            b"synthetic b2s plugin fixture".to_vec(),
            false,
        ),
        (
            "licenses/NOTICE.txt".to_string(),
            b"Plin synthetic runtime notice\n".to_vec(),
            false,
        ),
    ]
}

pub fn write_payload(dir: &Path, files: &[(String, Vec<u8>, bool)]) -> Vec<RuntimeFile> {
    fs::create_dir_all(dir).unwrap();
    let mut manifest_files = Vec::new();
    for (path, contents, executable) in files {
        let full = dir.join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(&full, contents).unwrap();
        manifest_files.push(RuntimeFile {
            path: path.clone(),
            sha256: sha256_hex(contents),
            size_bytes: contents.len() as u64,
            executable: *executable,
        });
    }
    manifest_files
}

pub fn manifest_from_files(
    runtime_id: &str,
    version: &str,
    files: Vec<RuntimeFile>,
    signer: &TestSigner,
) -> RuntimeManifest {
    let mut manifest = RuntimeManifest {
        schema: 1,
        signed: SignedRuntime {
            runtime_id: runtime_id.to_string(),
            version: version.to_string(),
            adapter: "vpx109".to_string(),
            target: TARGET.to_string(),
            vpx_commit: VPX_COMMIT.to_string(),
            glibc_floor: "2.35".to_string(),
            created_at: "2026-12-18T12:00:00Z".to_string(),
            files,
        },
        signatures: Vec::new(),
    };
    signer.sign(&mut manifest);
    manifest
}

pub fn policy() -> VerifyPolicy {
    VerifyPolicy::new(
        ["linux-x86_64", "linux-aarch64"],
        ["vpx109"],
        GlibcVersion::new(2, 35),
    )
}

pub fn build_runtime(
    workspace: &Path,
    runtime_id: &str,
    signer: &TestSigner,
) -> (RuntimeManifest, PathBuf) {
    let source = workspace.join(format!("source-{runtime_id}"));
    let files = write_payload(&source, &sample_files());
    let manifest = manifest_from_files(runtime_id, "10.9.0-7328", files, signer);
    (manifest, source)
}

pub fn fresh_payload() -> (tempfile::TempDir, RuntimeManifest, PathBuf, TrustStore) {
    let dir = tempfile::tempdir().unwrap();
    let signer = TestSigner::new(0x11, "test-key-1");
    let source = dir.path().join("payload");
    let files = write_payload(&source, &sample_files());
    let manifest = manifest_from_files("vpx-test-1", "10.9.0-7328", files, &signer);
    let trust = signer.trust();
    (dir, manifest, source, trust)
}
