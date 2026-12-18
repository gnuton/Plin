mod support;

use std::fs;
use std::os::unix::fs::symlink;

use plin_runtime::{
    canonical_payload_bytes, validate_relative_manifest_path, validate_runtime_id, verify_manifest,
    verify_payload, verify_policy, verify_signature, GlibcVersion, RuntimeError, RuntimeFile,
    RuntimeManifest, RuntimeSignature, SignedRuntime, TrustStore, VerifyPolicy,
};
use support::TestSigner;

fn fresh() -> (
    tempfile::TempDir,
    RuntimeManifest,
    std::path::PathBuf,
    TrustStore,
) {
    support::fresh_payload()
}

fn small_signed(path: &str, content: &[u8]) -> RuntimeFile {
    RuntimeFile {
        path: path.to_string(),
        sha256: support::sha256_hex(content),
        size_bytes: content.len() as u64,
        executable: false,
    }
}

#[test]
fn canonical_payload_is_sorted_compact_and_field_ordered() {
    let file_z = small_signed("z.txt", b"z");
    let file_a = RuntimeFile {
        path: "a/b.bin".to_string(),
        sha256: support::sha256_hex(b"a"),
        size_bytes: 1,
        executable: true,
    };
    let signed = SignedRuntime {
        runtime_id: "vpx-test".to_string(),
        version: "1.0.0".to_string(),
        adapter: "vpx109".to_string(),
        target: "linux-x86_64".to_string(),
        vpx_commit: "abc123".to_string(),
        glibc_floor: "2.35".to_string(),
        created_at: "2026-12-18T12:00:00Z".to_string(),
        files: vec![file_z, file_a],
    };
    let bytes = canonical_payload_bytes(&signed).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let expected = format!(
        concat!(
            "{{\"runtime_id\":\"vpx-test\",\"version\":\"1.0.0\",\"adapter\":\"vpx109\",",
            "\"target\":\"linux-x86_64\",\"vpx_commit\":\"abc123\",\"glibc_floor\":\"2.35\",",
            "\"created_at\":\"2026-12-18T12:00:00Z\",\"files\":[",
            "{{\"path\":\"a/b.bin\",\"sha256\":\"{}\",\"size_bytes\":1,\"executable\":true}},",
            "{{\"path\":\"z.txt\",\"sha256\":\"{}\",\"size_bytes\":1,\"executable\":false}}",
            "]}}"
        ),
        support::sha256_hex(b"a"),
        support::sha256_hex(b"z"),
    );
    assert_eq!(text, expected);
    assert!(!text.contains("signatures"));
}

#[test]
fn valid_manifest_roundtrips_and_verifies() {
    let (_dir, manifest, _source, trust) = fresh();
    manifest.validate_structure().unwrap();
    verify_manifest(&manifest, &trust, &support::policy()).unwrap();
    verify_signature(&manifest, &trust).unwrap();

    let json = String::from_utf8(manifest.to_json_pretty().unwrap()).unwrap();
    let parsed = RuntimeManifest::from_json_str(&json).unwrap();
    assert_eq!(parsed, manifest);
    assert_eq!(RuntimeManifest::parse_validated(&json).unwrap(), manifest);
    verify_manifest(&parsed, &trust, &support::policy()).unwrap();

    let compact = serde_json::to_string(&manifest).unwrap();
    assert_eq!(RuntimeManifest::from_json_str(&compact).unwrap(), manifest);
}

#[test]
fn strict_json_rejects_unknown_and_duplicate_fields() {
    let (_dir, manifest, _source, _trust) = fresh();
    let compact = serde_json::to_string(&manifest).unwrap();

    let unknown = compact.replacen("{", "{\"unexpected\":true,", 1);
    let error = RuntimeManifest::from_json_str(&unknown).unwrap_err();
    assert!(
        matches!(error, RuntimeError::MalformedJson { .. }),
        "{error:?}"
    );

    let duplicate = compact.replacen("{", "{\"schema\":1,", 1);
    let error = RuntimeManifest::from_json_str(&duplicate).unwrap_err();
    assert!(
        matches!(error, RuntimeError::MalformedJson { .. }),
        "{error:?}"
    );

    let duplicate_nested = compact.replacen(
        "\"runtime_id\":\"",
        "\"runtime_id\":\"x\",\"runtime_id\":\"",
        1,
    );
    let error = RuntimeManifest::from_json_str(&duplicate_nested).unwrap_err();
    assert!(
        matches!(error, RuntimeError::MalformedJson { .. }),
        "{error:?}"
    );
}

#[test]
fn unsupported_schema_algorithm_and_malformed_manifest_fields_are_rejected() {
    let (_dir, manifest, _source, trust) = fresh();

    let mut bad = manifest.clone();
    bad.schema = 2;
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::UnsupportedSchema(2)
    ));

    let mut bad = manifest.clone();
    bad.signatures[0].algorithm = "rsa".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::UnsupportedAlgorithm { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.version = "  ".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.files[0].sha256 = "ABCDEF".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.glibc_floor = "2.35.1".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.files.clear();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    let mut bad = manifest.clone();
    bad.signatures.clear();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    let mut bad = manifest.clone();
    bad.signatures[0].signature = bad.signatures[0].signature.to_uppercase();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::InvalidHex { .. }
    ));

    let mut bad = manifest.clone();
    bad.signatures[0].signature = "abcd".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::InvalidHex { .. }
    ));

    let mut bad = manifest.clone();
    bad.signatures.push(bad.signatures[0].clone());
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::ManifestInvalid { .. }
    ));

    // Sanity: the untouched manifest remains valid.
    verify_manifest(&manifest, &trust, &support::policy()).unwrap();
}

#[test]
fn runtime_id_validation_rejects_path_risks() {
    for valid in ["vpx-10.9.0-7328-plin.1", "A", "abc_def", "runtime_01"] {
        validate_runtime_id(valid).unwrap();
    }
    let long = "a".repeat(129);
    for invalid in [
        "",
        ".",
        "..",
        ".hidden",
        "../evil",
        "a/b",
        "a\\b",
        "a..b",
        "-leading",
        "has space",
        "runtime\n",
        &long,
    ] {
        assert!(
            validate_runtime_id(invalid).is_err(),
            "{invalid:?} should be rejected"
        );
    }
}

#[test]
fn manifest_paths_reject_traversal_absolute_and_duplicates() {
    for valid in ["VPinballX_BGFX", "plugins/libb2s.so", "licenses/NOTICE.txt"] {
        validate_relative_manifest_path(valid).unwrap();
    }
    for invalid in [
        "",
        "/etc/passwd",
        "../evil",
        "a/../b",
        "a//b",
        "./a",
        "a/./b",
        "a/",
        "a\\b",
        "a\nb",
    ] {
        assert!(
            validate_relative_manifest_path(invalid).is_err(),
            "{invalid:?} should be rejected"
        );
    }

    let (_dir, manifest, _source, _trust) = fresh();
    let mut bad = manifest.clone();
    bad.signed.files[0].path = "../evil".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::InvalidFilePath { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.files[1].path = bad.signed.files[0].path.clone();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::DuplicatePath { .. }
    ));

    let mut bad = manifest.clone();
    bad.signed.files[0].path = "/absolute".to_string();
    assert!(matches!(
        bad.validate_structure().unwrap_err(),
        RuntimeError::InvalidFilePath { .. }
    ));
}

#[test]
fn glibc_comparison_is_numeric_and_policy_checks_target_adapter() {
    assert!(GlibcVersion::new(2, 9) < GlibcVersion::new(2, 35));
    assert!(GlibcVersion::new(2, 35) < GlibcVersion::new(2, 36));
    assert_eq!(
        GlibcVersion::parse("2.35").unwrap(),
        GlibcVersion::new(2, 35)
    );
    for invalid in ["", "2", "2.", ".35", "2.35.1", "2.x", " 2.35", "2.35 "] {
        assert!(GlibcVersion::parse(invalid).is_err(), "{invalid:?}");
    }

    let (_dir, manifest, _source, trust) = fresh();

    let with_floor = |floor: &str, max: (u32, u32)| -> Result<(), RuntimeError> {
        let mut copy = manifest.clone();
        copy.signed.glibc_floor = floor.to_string();
        let signer = TestSigner::new(0x22, "resign");
        copy.signatures.clear();
        signer.sign(&mut copy);
        let trust = signer.trust();
        verify_manifest(
            &copy,
            &trust,
            &VerifyPolicy::new(
                ["linux-x86_64"],
                ["vpx109"],
                GlibcVersion::new(max.0, max.1),
            ),
        )
    };
    with_floor("2.35", (2, 35)).unwrap();
    with_floor("2.9", (2, 35)).unwrap();
    with_floor("2.36", (2, 35)).unwrap_err();
    with_floor("2.9", (2, 36)).unwrap();
    let error = with_floor("2.36", (2, 35)).unwrap_err();
    assert!(matches!(
        error,
        RuntimeError::PolicyRejected { ref field, .. } if field == "glibc_floor"
    ));

    let bad_target = VerifyPolicy::new(["windows-x64"], ["vpx109"], GlibcVersion::new(2, 35));
    let error = verify_policy(&manifest, &bad_target).unwrap_err();
    assert!(matches!(
        error,
        RuntimeError::PolicyRejected { ref field, .. } if field == "target"
    ));
    let bad_adapter = VerifyPolicy::new(["linux-x86_64"], ["vpx108"], GlibcVersion::new(2, 35));
    let error = verify_policy(&manifest, &bad_adapter).unwrap_err();
    assert!(matches!(
        error,
        RuntimeError::PolicyRejected { ref field, .. } if field == "adapter"
    ));
    verify_manifest(&manifest, &trust, &support::policy()).unwrap();
}

#[test]
fn signer_rotation_unknown_keys_bad_signatures_and_encoded_keys() {
    let (_dir, mut manifest, _source, _trust) = fresh();
    let old_key = TestSigner::new(0x11, "old-key");
    let new_key = TestSigner::new(0x22, "new-key");
    let trust_both = old_key
        .trust()
        .with_hex("new-key", &new_key.public_hex())
        .unwrap();

    // Re-sign with the rotated key and verify a trust store containing both.
    manifest.signatures.clear();
    new_key.sign(&mut manifest);
    verify_manifest(&manifest, &trust_both, &support::policy()).unwrap();

    // Unknown key id is ignored if another trusted signature validates.
    let mut with_unknown = manifest.clone();
    with_unknown.signatures.insert(
        0,
        RuntimeSignature {
            key_id: "retired-key".to_string(),
            algorithm: "ed25519".to_string(),
            signature: "00".repeat(64),
        },
    );
    verify_manifest(&with_unknown, &trust_both, &support::policy()).unwrap();

    // Unknown key only -> UnknownKey.
    let trust_old = old_key.trust();
    let error = verify_manifest(&manifest, &trust_old, &support::policy()).unwrap_err();
    match error {
        RuntimeError::UnknownKey { key_ids } => assert_eq!(key_ids, vec!["new-key".to_string()]),
        other => panic!("unexpected error: {other:?}"),
    }

    // Tampered signature with trusted key -> InvalidSignature.
    let mut tampered = manifest.clone();
    let original = tampered.signatures[0].signature.clone();
    let first = if original.starts_with('0') { '1' } else { '0' };
    tampered.signatures[0].signature = format!("{first}{}", &original[1..]);
    let error = verify_manifest(&tampered, &trust_both, &support::policy()).unwrap_err();
    match error {
        RuntimeError::InvalidSignature { key_ids } => {
            assert_eq!(key_ids, vec!["new-key".to_string()]);
        }
        other => panic!("unexpected error: {other:?}"),
    }

    // One bad trusted signature plus one valid trusted signature still verifies.
    let mut mixed = manifest.clone();
    let bad_signature = mixed.signatures[0].signature.clone();
    let flip = if bad_signature.starts_with('0') {
        '1'
    } else {
        '0'
    };
    mixed.signatures.insert(
        0,
        RuntimeSignature {
            key_id: "old-key".to_string(),
            algorithm: "ed25519".to_string(),
            signature: format!("{flip}{}", &bad_signature[1..]),
        },
    );
    verify_manifest(&mixed, &trust_both, &support::policy()).unwrap();

    // TrustStore encoding validation: 32-byte lowercase pubkey hex, 64-byte sig hex.
    let pub_hex = old_key.public_hex();
    assert_eq!(pub_hex.len(), 64);
    let mut store = TrustStore::new();
    assert!(store.add_hex("bad-upper", &pub_hex.to_uppercase()).is_err());
    assert!(store.add_hex("bad-short", &pub_hex[..62]).is_err());
    assert!(store.add_hex("", &pub_hex).is_err());
    store.add_hex("ok", &pub_hex).unwrap();
    assert!(matches!(
        store.add_hex("ok", &pub_hex).unwrap_err(),
        RuntimeError::DuplicateKeyId { .. }
    ));
    assert!(store.contains_key("ok"));
    assert_eq!(store.len(), 1);
    assert!(!store.is_empty());
}

#[test]
fn verify_payload_accepts_valid_and_rejects_tampering_and_extra_entries() {
    let (_dir, manifest, source, trust) = fresh();
    let verified = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap();
    assert_eq!(verified.root, source);
    assert_eq!(verified.manifest, manifest);

    // Same-length tamper -> hash mismatch.
    {
        let (_dir, manifest, source, trust) = fresh();
        let file = source.join("plugins/libb2s.so");
        let mut bytes = fs::read(&file).unwrap();
        bytes[0] ^= 0xff;
        fs::write(&file, bytes).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        assert!(
            matches!(error, RuntimeError::HashMismatch { .. }),
            "{error:?}"
        );
    }

    // Wrong size -> size mismatch.
    {
        let (_dir, manifest, source, trust) = fresh();
        fs::write(source.join("plugins/libb2s.so"), b"short").unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        assert!(
            matches!(error, RuntimeError::SizeMismatch { .. }),
            "{error:?}"
        );
    }

    // Missing file -> MissingFile.
    {
        let (_dir, manifest, source, trust) = fresh();
        fs::remove_file(source.join("VPinballX_BGFX")).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        match error {
            RuntimeError::MissingFile { path } => assert_eq!(path, "VPinballX_BGFX"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    // Extra unlisted file -> UnlistedEntry.
    {
        let (_dir, manifest, source, trust) = fresh();
        fs::write(source.join("hidden.bin"), b"smuggled").unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        match error {
            RuntimeError::UnlistedEntry { path } => assert_eq!(path, "hidden.bin"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    // Extra unlisted empty directory -> UnlistedEntry.
    {
        let (_dir, manifest, source, trust) = fresh();
        fs::create_dir(source.join("extra")).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        match error {
            RuntimeError::UnlistedEntry { path } => assert_eq!(path, "extra"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    // Directory where a listed file is expected -> DirectoryAtFilePath.
    {
        let (_dir, manifest, source, trust) = fresh();
        fs::remove_file(source.join("VPinballX_BGFX")).unwrap();
        fs::create_dir(source.join("VPinballX_BGFX")).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        match error {
            RuntimeError::DirectoryAtFilePath { path } => assert_eq!(path, "VPinballX_BGFX"),
            other => panic!("unexpected error: {other:?}"),
        }
    }

    // Listed file replaced with symlink to an outside file -> SymlinkRejected.
    {
        let (_dir, manifest, source, trust) = fresh();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim");
        fs::write(&victim, fs::read(source.join("VPinballX_BGFX")).unwrap()).unwrap();
        fs::remove_file(source.join("VPinballX_BGFX")).unwrap();
        symlink(&victim, source.join("VPinballX_BGFX")).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        assert!(
            matches!(error, RuntimeError::SymlinkRejected { .. }),
            "{error:?}"
        );
        assert!(victim.is_file());
    }

    // Unlisted symlink -> SymlinkRejected.
    {
        let (_dir, manifest, source, trust) = fresh();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim");
        fs::write(&victim, b"x").unwrap();
        symlink(&victim, source.join("linked")).unwrap();
        let error = verify_payload(&source, &manifest, &trust, &support::policy()).unwrap_err();
        assert!(
            matches!(error, RuntimeError::SymlinkRejected { .. }),
            "{error:?}"
        );
    }

    // Symlink root -> SymlinkRejected.
    {
        let (_dir, manifest, source, trust) = fresh();
        let outside = tempfile::tempdir().unwrap();
        let link = outside.path().join("payload-link");
        symlink(&source, &link).unwrap();
        let error = verify_payload(&link, &manifest, &trust, &support::policy()).unwrap_err();
        assert!(
            matches!(error, RuntimeError::SymlinkRejected { .. }),
            "{error:?}"
        );
    }
}
