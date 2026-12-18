mod support;

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;

use plin_runtime::{verify_payload, RuntimeError, RuntimeManifest, RuntimeStore, TrustStore};
use support::TestSigner;

fn assert_no_staging(base: &Path) {
    if !base.exists() {
        return;
    }
    for entry in fs::read_dir(base).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        assert!(
            !name.starts_with(".staging-"),
            "staging directory left behind: {name}"
        );
    }
}

fn build_two_runtimes(
    workspace: &Path,
) -> (
    TestSigner,
    TrustStore,
    (RuntimeManifest, std::path::PathBuf),
    (RuntimeManifest, std::path::PathBuf),
) {
    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let first = support::build_runtime(workspace, "vpx-runtime-a", &signer);
    let second = support::build_runtime(workspace, "vpx-runtime-b", &signer);
    (signer, trust, first, second)
}

#[test]
fn install_activates_verifies_and_sets_modes() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    assert_eq!(store.active().unwrap(), None);
    assert!(store.list_installed().unwrap().is_empty());

    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let (manifest, source) = support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);

    let installed = store
        .install_from_dir(&source, &manifest, &trust, &support::policy())
        .unwrap();
    assert_eq!(installed.root, base.join("vpx-runtime-a").join("payload"));
    assert_eq!(installed.manifest, manifest);
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_no_staging(&base);

    let runtime_dir = base.join("vpx-runtime-a");
    let stored_manifest = fs::read_to_string(runtime_dir.join("manifest.json")).unwrap();
    assert_eq!(
        RuntimeManifest::from_json_str(&stored_manifest).unwrap(),
        manifest
    );
    verify_payload(
        &runtime_dir.join("payload"),
        &manifest,
        &trust,
        &support::policy(),
    )
    .unwrap();

    let executable = runtime_dir.join("payload/VPinballX_BGFX");
    let nested = runtime_dir.join("payload/plugins/libb2s.so");
    let notice = runtime_dir.join("payload/licenses/NOTICE.txt");
    assert_eq!(
        fs::metadata(&executable).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(
        fs::metadata(&nested).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(
        fs::metadata(&notice).unwrap().permissions().mode() & 0o777,
        0o644
    );
    assert_eq!(
        fs::read_to_string(&executable).unwrap(),
        "#!/bin/sh\necho fake vpx runtime\n"
    );

    // A new store handle sees the same persisted state.
    let reopened = RuntimeStore::new(&base);
    assert_eq!(
        reopened.active().unwrap(),
        Some("vpx-runtime-a".to_string())
    );
    assert_eq!(reopened.list_installed().unwrap(), vec!["vpx-runtime-a"]);
}

#[test]
fn install_second_then_rollback_switches_to_first() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let (_signer, trust, (first_manifest, first_source), (second_manifest, second_source)) =
        build_two_runtimes(workspace.path());
    let policy = support::policy();

    store
        .install_from_dir(&first_source, &first_manifest, &trust, &policy)
        .unwrap();
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap();
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-b".to_string()));
    assert_eq!(
        store.list_installed().unwrap(),
        vec!["vpx-runtime-a", "vpx-runtime-b"]
    );
    assert!(base.join("vpx-runtime-a/payload/VPinballX_BGFX").is_file());
    assert!(base.join("vpx-runtime-b/payload/VPinballX_BGFX").is_file());

    assert_eq!(store.rollback().unwrap(), "vpx-runtime-a");
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(
        store.list_installed().unwrap(),
        vec!["vpx-runtime-a", "vpx-runtime-b"]
    );
    // Rollback is a toggle between active and previous.
    assert_eq!(store.rollback().unwrap(), "vpx-runtime-b");
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-b".to_string()));
    assert_no_staging(&base);
}

#[test]
fn activate_switches_between_installed_and_rejects_unknown() {
    let workspace = tempfile::tempdir().unwrap();
    let store = RuntimeStore::new(workspace.path().join("runtimes"));
    let (_signer, trust, (first_manifest, first_source), (second_manifest, second_source)) =
        build_two_runtimes(workspace.path());
    let policy = support::policy();
    store
        .install_from_dir(&first_source, &first_manifest, &trust, &policy)
        .unwrap();
    store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap();

    store.activate("vpx-runtime-a").unwrap();
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    store.activate("vpx-runtime-a").unwrap();
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));

    let error = store.activate("missing-runtime").unwrap_err();
    assert!(matches!(
        error,
        RuntimeError::RuntimeNotInstalled { ref runtime_id } if runtime_id == "missing-runtime"
    ));
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert!(store.activate("../escape").is_err());
}

#[test]
fn failed_install_of_tampered_source_leaves_active_unchanged() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let policy = support::policy();
    let (first_manifest, first_source) =
        support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);
    store
        .install_from_dir(&first_source, &first_manifest, &trust, &policy)
        .unwrap();

    let (second_manifest, second_source) =
        support::build_runtime(workspace.path(), "vpx-runtime-b", &signer);
    let payload_file = second_source.join("plugins/libb2s.so");
    let mut bytes = fs::read(&payload_file).unwrap();
    bytes.push(b'!');
    fs::write(&payload_file, bytes).unwrap();

    let error = store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::SizeMismatch { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert!(!base.join("vpx-runtime-b").exists());
    assert_no_staging(&base);

    // Deletion of a listed source file also fails cleanly.
    fs::remove_file(&payload_file).unwrap();
    let error = store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::MissingFile { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_no_staging(&base);
}

#[test]
fn reinstall_same_signed_payload_is_idempotent_and_different_manifest_conflicts() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let policy = support::policy();
    let (manifest, source) = support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);

    store
        .install_from_dir(&source, &manifest, &trust, &policy)
        .unwrap();
    let first_files: Vec<_> = store.list_installed().unwrap().into_iter().collect();
    assert_eq!(first_files, vec!["vpx-runtime-a"]);

    // Same runtime id + same signed payload -> accepted idempotently.
    store
        .install_from_dir(&source, &manifest, &trust, &policy)
        .unwrap();
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_no_staging(&base);

    // Same runtime id + different signed payload -> conflict, active unchanged.
    let other_source = workspace.path().join("source-vpx-runtime-a-v2");
    let files = support::write_payload(&other_source, &support::sample_files());
    let other_manifest =
        support::manifest_from_files("vpx-runtime-a", "10.9.1-9999", files, &signer);
    let error = store
        .install_from_dir(&other_source, &other_manifest, &trust, &policy)
        .unwrap_err();
    assert!(matches!(
        error,
        RuntimeError::RuntimeAlreadyExists { ref runtime_id } if runtime_id == "vpx-runtime-a"
    ));
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_eq!(
        fs::read_to_string(base.join("vpx-runtime-a/manifest.json")).unwrap(),
        String::from_utf8(manifest.to_json_pretty().unwrap()).unwrap()
    );
    assert_no_staging(&base);

    // A corrupted installed payload is reported rather than silently overwritten.
    let installed_plugin = base.join("vpx-runtime-a/payload/plugins/libb2s.so");
    let mut tampered = fs::read(&installed_plugin).unwrap();
    tampered[0] ^= 0xff;
    fs::write(&installed_plugin, tampered).unwrap();
    let error = store
        .install_from_dir(&source, &manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::HashMismatch { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
}

#[test]
fn failed_install_of_wrong_signature_installs_nothing() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let signer = TestSigner::new(0x33, "test-key-1");
    let other = TestSigner::new(0x44, "test-key-2");
    let (manifest, source) = support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);

    let error = store
        .install_from_dir(&source, &manifest, &other.trust(), &support::policy())
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::UnknownKey { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), None);
    assert!(store.list_installed().unwrap().is_empty());
    assert!(!base.exists() || base.read_dir().unwrap().next().is_none());
}

#[test]
fn rollback_errors_when_no_active_or_previous_runtime() {
    let workspace = tempfile::tempdir().unwrap();
    let store = RuntimeStore::new(workspace.path().join("runtimes"));
    let error = store.rollback().unwrap_err();
    assert!(matches!(error, RuntimeError::NoActiveRuntime), "{error:?}");

    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let (manifest, source) = support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);
    store
        .install_from_dir(&source, &manifest, &trust, &support::policy())
        .unwrap();
    let error = store.rollback().unwrap_err();
    assert!(
        matches!(error, RuntimeError::NoPreviousRuntime),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
}

#[test]
fn traversal_manifests_are_rejected_before_any_copy() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let policy = support::policy();

    let source = workspace.path().join("source-evil");
    fs::create_dir(&source).unwrap();
    // Build a signed manifest for ../evil even if the source has no file.
    let mut manifest = RuntimeManifest {
        schema: 1,
        signed: plin_runtime::SignedRuntime {
            runtime_id: "evil-runtime".to_string(),
            version: "1.0.0".to_string(),
            adapter: "vpx109".to_string(),
            target: support::TARGET.to_string(),
            vpx_commit: support::VPX_COMMIT.to_string(),
            glibc_floor: "2.35".to_string(),
            created_at: "2026-12-18T12:00:00Z".to_string(),
            files: vec![plin_runtime::RuntimeFile {
                path: "../evil".to_string(),
                sha256: support::sha256_hex(b"evil"),
                size_bytes: 4,
                executable: false,
            }],
        },
        signatures: Vec::new(),
    };
    signer.sign(&mut manifest);

    let error = store
        .install_from_dir(&source, &manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::InvalidFilePath { .. }),
        "{error:?}"
    );
    assert!(!base.exists(), "failed traversal manifest created base dir");
    assert!(!workspace.path().join("evil").exists());

    let mut absolute = manifest.clone();
    absolute.signed.runtime_id = "evil-absolute".to_string();
    absolute.signed.files[0].path = "/tmp/evil".to_string();
    absolute.signatures.clear();
    signer.sign(&mut absolute);
    let error = store
        .install_from_dir(&source, &absolute, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::InvalidFilePath { .. }),
        "{error:?}"
    );
    assert!(!base.exists());
}

#[test]
fn symlink_in_source_and_unlisted_entries_leave_active_untouched() {
    let workspace = tempfile::tempdir().unwrap();
    let base = workspace.path().join("runtimes");
    let store = RuntimeStore::new(&base);
    let signer = TestSigner::new(0x33, "test-key-1");
    let trust = signer.trust();
    let policy = support::policy();
    let (first_manifest, first_source) =
        support::build_runtime(workspace.path(), "vpx-runtime-a", &signer);
    store
        .install_from_dir(&first_source, &first_manifest, &trust, &policy)
        .unwrap();

    // Symlink listed file in a second source.
    let (second_manifest, second_source) =
        support::build_runtime(workspace.path(), "vpx-runtime-b", &signer);
    let outside = workspace.path().join("outside-binary");
    fs::write(&outside, b"outside").unwrap();
    let listed = second_source.join("VPinballX_BGFX");
    fs::remove_file(&listed).unwrap();
    symlink(&outside, &listed).unwrap();
    let error = store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::SymlinkRejected { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_no_staging(&base);

    // Extra hidden file in source.
    fs::remove_file(&listed).unwrap();
    fs::write(&listed, b"#!/bin/sh\necho fake vpx runtime\n").unwrap();
    fs::write(second_source.join("extra.dat"), b"hidden").unwrap();
    let error = store
        .install_from_dir(&second_source, &second_manifest, &trust, &policy)
        .unwrap_err();
    assert!(
        matches!(error, RuntimeError::UnlistedEntry { .. }),
        "{error:?}"
    );
    assert_eq!(store.active().unwrap(), Some("vpx-runtime-a".to_string()));
    assert_eq!(store.list_installed().unwrap(), vec!["vpx-runtime-a"]);
    assert_no_staging(&base);
}
