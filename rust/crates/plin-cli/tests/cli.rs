use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use serde_json::Value;

fn plin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_plin"))
}

fn example_config() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../config/examples/cabinet.toml")
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn fixture_feed() -> PathBuf {
    repo_root().join("feed/fixtures/valid-feed.json")
}

fn fixture_keys_dir() -> PathBuf {
    repo_root().join("feed/fixtures/keys")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn version_flag_reports_package_version() {
    let output = plin().arg("--version").output().unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output).trim(), "plin 0.1.0-alpha.1");
}

#[test]
fn validate_config_accepts_example_fixture() {
    let fixture = example_config();
    assert!(fixture.is_file(), "missing fixture {}", fixture.display());

    let output = plin()
        .arg("validate-config")
        .arg(&fixture)
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Valid schema-1 configuration"), "{text}");
    assert!(text.contains("cabinet"), "{text}");
}

#[test]
fn validate_config_json_reports_valid_configuration() {
    let fixture = example_config();
    let output = plin()
        .arg("validate-config")
        .arg(&fixture)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(report["schema"], 1);
    assert_eq!(report["default_profile"], "cabinet");
    assert_eq!(report["profiles"], serde_json::json!(["cabinet"]));
    assert_eq!(report["errors"], serde_json::json!([]));
}

#[test]
fn validate_config_rejects_malformed_toml_with_nonzero_exit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.toml");
    fs::write(&path, "schema = 1\n[profiles.cabinet\n").unwrap();

    let output = plin().arg("validate-config").arg(&path).output().unwrap();
    assert!(!output.status.success());
    assert!(stderr(&output).contains("invalid configuration"));

    let json_output = plin()
        .arg("validate-config")
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!json_output.status.success());
    let report: Value = serde_json::from_str(&stdout(&json_output)).unwrap();
    assert_eq!(report["valid"], false);
    assert_eq!(report["errors"][0]["kind"], "toml");
    assert!(!report["errors"][0]["message"].as_str().unwrap().is_empty());
}

#[test]
fn validate_config_json_reports_validation_paths() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("invalid.toml");
    fs::write(
        &path,
        r#"
schema = 2

[runtime]
id = "vpx-10.9.0"
adapter = "vpx109"

[preferences]
default_profile = "missing"

[profiles.cabinet]
match_displays = ["not-an-edid"]
"#,
    )
    .unwrap();

    let output = plin()
        .arg("validate-config")
        .arg(&path)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], false);
    let errors = report["errors"].as_array().unwrap();
    let paths: Vec<&str> = errors
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect();
    assert!(paths.contains(&"schema"), "{paths:?}");
    assert!(paths.contains(&"preferences.default_profile"), "{paths:?}");
    assert!(paths
        .iter()
        .any(|path| path.ends_with(".match_displays[0]")));
    assert!(errors.iter().all(|entry| entry["kind"] == "validation"));
}

#[test]
fn detect_json_reports_deterministic_sorted_keys_and_environment() {
    let runtime = tempfile::tempdir().unwrap();
    let plin_runtime = runtime.path().join("plin");
    fs::create_dir(&plin_runtime).unwrap();

    let output = plin()
        .arg("detect")
        .arg("--json")
        .env_clear()
        .env("XDG_SESSION_TYPE", "x11")
        .env("DISPLAY", ":99")
        .env("XDG_RUNTIME_DIR", runtime.path())
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    let report: Value = serde_json::from_str(&text).unwrap();

    assert_eq!(report["os"], std::env::consts::OS);
    assert_eq!(report["arch"], std::env::consts::ARCH);
    assert_eq!(report["plin_version"], "0.1.0-alpha.1");
    assert!(report["rust_version"]
        .as_str()
        .unwrap()
        .contains("rustc 1.100.1"));
    assert_eq!(report["xdg_session_type"], "x11");
    assert_eq!(report["session_kind"], "x11");
    assert_eq!(report["display"], ":99");
    assert_eq!(report["wayland_display"], Value::Null);
    assert_eq!(report["runtime_dir_present"], true);
    assert_eq!(report["runtime_plin_dir_present"], true);
    assert_eq!(report["target"], "x86_64-unknown-linux-gnu");

    let keys: Vec<String> = text
        .lines()
        .filter_map(|line| {
            let line = line.strip_prefix("  \"")?;
            let (key, _) = line.split_once("\":")?;
            Some(key.to_string())
        })
        .collect();
    let mut sorted_keys = keys.clone();
    sorted_keys.sort();
    assert_eq!(
        keys, sorted_keys,
        "JSON keys should be deterministically sorted"
    );
}

#[test]
fn feed_validate_and_list_accept_fixture_with_keys_dir() {
    let feed = fixture_feed();
    let keys = fixture_keys_dir();

    let output = plin()
        .args(["feed", "validate"])
        .arg(&feed)
        .arg("--keys-dir")
        .arg(&keys)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(report["feed_id"], "test.open-tables");
    assert_eq!(report["feed_version"], 1);
    assert_eq!(report["entries"], 1);
    assert_eq!(report["signatures"][0]["key_id"], "test-feed-key-2026-01");
    assert_eq!(report["signatures"][0]["algorithm"], "ed25519");
    assert_eq!(report["errors"], serde_json::json!([]));
    assert!(!report["manifest_sha256"].as_str().unwrap().is_empty());

    let human = plin()
        .args(["feed", "validate"])
        .arg(&feed)
        .arg("--keys-dir")
        .arg(&keys)
        .output()
        .unwrap();
    assert!(human.status.success(), "stderr: {}", stderr(&human));
    assert!(stdout(&human).contains("Valid Open Tables feed test.open-tables"));
    assert!(stdout(&human).contains("1 entry/entries"));

    let output = plin()
        .args(["feed", "list"])
        .arg(&feed)
        .arg("--keys-dir")
        .arg(&keys)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(report["feed_id"], "test.open-tables");
    assert_eq!(report["entries"][0]["id"], "org.plin.demo-table");
    assert_eq!(report["entries"][0]["license"], "CC-BY-4.0");
    assert_eq!(
        report["entries"][0]["attribution"],
        "Plin Demo Table by Plin contributors, CC-BY-4.0"
    );

    let human = plin()
        .args(["feed", "list"])
        .arg(&feed)
        .arg("--keys-dir")
        .arg(&keys)
        .output()
        .unwrap();
    assert!(human.status.success(), "stderr: {}", stderr(&human));
    let text = stdout(&human);
    assert!(text.contains("test.open-tables version 1"), "{text}");
    assert!(text.contains("org.plin.demo-table"), "{text}");
    assert!(text.contains("Plin Demo Table"), "{text}");
    assert!(text.contains("CC-BY-4.0"), "{text}");
}

#[test]
fn feed_validate_rejects_tampering_and_default_production_keys_reject_test_feed() {
    let dir = tempfile::tempdir().unwrap();
    let original = fs::read_to_string(fixture_feed()).unwrap();
    let tampered = original.replace(
        "\"title\": \"Plin Demo Table\"",
        "\"title\": \"Tampered Table\"",
    );
    let tampered_path = dir.path().join("tampered.json");
    fs::write(&tampered_path, tampered).unwrap();

    let output = plin()
        .args(["feed", "validate"])
        .arg(&tampered_path)
        .arg("--keys-dir")
        .arg(fixture_keys_dir())
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], false);
    assert_eq!(report["errors"][0]["kind"], "invalid_signature");

    let human = plin()
        .args(["feed", "validate"])
        .arg(&tampered_path)
        .arg("--keys-dir")
        .arg(fixture_keys_dir())
        .output()
        .unwrap();
    assert!(!human.status.success());
    assert!(stderr(&human).contains("invalid Open Tables feed manifest"));

    // Default keys are production public keys; a test feed signed by a test
    // key must not validate with them.
    let output = plin()
        .args(["feed", "validate"])
        .arg(fixture_feed())
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["valid"], false);
    assert!(!report["errors"][0]["kind"].as_str().unwrap().is_empty());

    // Malformed/unknown fields are rejected on list too.
    let unknown = original.replace("\"schema\": 1,", "\"schema\": 1, \"extra\": true,");
    let unknown_path = dir.path().join("unknown.json");
    fs::write(&unknown_path, unknown).unwrap();
    let output = plin()
        .args(["feed", "list"])
        .arg(&unknown_path)
        .arg("--keys-dir")
        .arg(fixture_keys_dir())
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["kind"], "malformed_json");
}

#[test]
fn feed_status_is_read_only_and_disabled_by_default() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("plin-data");
    let output = plin()
        .args(["feed", "status", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["enabled"], false);
    assert_eq!(report["automation_enabled"], false);
    assert_eq!(report["installed"], serde_json::json!([]));
    assert_eq!(report["last_feed_versions"], serde_json::json!({}));
    let keys = report["trusted_keys"].as_array().unwrap();
    assert!(keys
        .iter()
        .any(|key| key["key_id"] == "plin-feed-2026-01" && key["test_only"] == false));
    assert!(
        !data_dir.exists(),
        "status must not create or modify the data directory"
    );

    let human = plin()
        .args(["feed", "status", "--data-dir"])
        .arg(&data_dir)
        .output()
        .unwrap();
    assert!(human.status.success(), "stderr: {}", stderr(&human));
    let text = stdout(&human);
    assert!(text.contains("enabled: false"), "{text}");
    assert!(text.contains("trusted_keys: plin-feed-2026-01"), "{text}");
    assert!(text.contains("installed: none"), "{text}");
    assert!(!data_dir.exists());
}

#[test]
fn feed_enable_disable_requires_policy_acceptance_and_updates_state() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("plin-data");

    let refused = plin()
        .args(["feed", "enable", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!refused.status.success());
    let report: Value = serde_json::from_str(&stdout(&refused)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["kind"], "policy_not_accepted");
    assert!(!data_dir.exists());

    let refused_human = plin()
        .args(["feed", "enable", "--data-dir"])
        .arg(&data_dir)
        .output()
        .unwrap();
    assert!(!refused_human.status.success());
    assert!(stderr(&refused_human).contains("policy must be explicitly accepted"));
    assert!(stderr(&refused_human).contains("hint:"));

    let enabled = plin()
        .args(["feed", "enable", "--accept-policy", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(enabled.status.success(), "stderr: {}", stderr(&enabled));
    let report: Value = serde_json::from_str(&stdout(&enabled)).unwrap();
    assert_eq!(report["enabled"], true);
    assert_eq!(report["automation_enabled"], false);
    assert_eq!(report["policy_accepted"], true);

    let status = plin()
        .args(["feed", "status", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(status.status.success(), "stderr: {}", stderr(&status));
    let report: Value = serde_json::from_str(&stdout(&status)).unwrap();
    assert_eq!(report["enabled"], true);
    assert_eq!(report["automation_enabled"], false);

    let disabled = plin()
        .args(["feed", "disable", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(disabled.status.success(), "stderr: {}", stderr(&disabled));
    let report: Value = serde_json::from_str(&stdout(&disabled)).unwrap();
    assert_eq!(report["enabled"], false);
    assert_eq!(report["automation_enabled"], false);

    let enabled_auto = plin()
        .args([
            "feed",
            "enable",
            "--accept-policy",
            "--automation",
            "--data-dir",
        ])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        enabled_auto.status.success(),
        "stderr: {}",
        stderr(&enabled_auto)
    );
    let report: Value = serde_json::from_str(&stdout(&enabled_auto)).unwrap();
    assert_eq!(report["enabled"], true);
    assert_eq!(report["automation_enabled"], true);
}

#[test]
fn feed_install_disabled_and_auto_refusals_do_not_touch_state_or_network() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("plin-data");

    let disabled = plin()
        .args(["feed", "install"])
        .arg(fixture_feed())
        .arg("org.plin.demo-table")
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--keys-dir")
        .arg(fixture_keys_dir())
        .arg("--json")
        .output()
        .unwrap();
    assert!(!disabled.status.success());
    let report: Value = serde_json::from_str(&stdout(&disabled)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["kind"], "feed_disabled");
    assert!(!data_dir.exists());

    let enabled = plin()
        .args(["feed", "enable", "--accept-policy", "--data-dir"])
        .arg(&data_dir)
        .output()
        .unwrap();
    assert!(enabled.status.success(), "stderr: {}", stderr(&enabled));

    // --auto requires automation_enabled; refusal happens before download.
    let auto = plin()
        .args(["feed", "install"])
        .arg(fixture_feed())
        .arg("org.plin.demo-table")
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--keys-dir")
        .arg(fixture_keys_dir())
        .arg("--auto")
        .arg("--json")
        .output()
        .unwrap();
    assert!(!auto.status.success());
    let report: Value = serde_json::from_str(&stdout(&auto)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["kind"], "automation_disabled");

    let status = plin()
        .args(["feed", "status", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(status.status.success());
    let report: Value = serde_json::from_str(&stdout(&status)).unwrap();
    assert_eq!(report["installed"], serde_json::json!([]));
    assert_eq!(report["last_feed_versions"], serde_json::json!({}));
    assert!(!data_dir.join("library").exists());
    assert!(!data_dir.join("feed/provenance").exists());
    assert!(!data_dir.join("feed/installed.json").exists());
}

#[test]
fn feed_commands_default_to_xdg_data_dir() {
    let dir = tempfile::tempdir().unwrap();
    let data_home = dir.path().join("xdg-data");
    let xdg_data = data_home.display().to_string();
    let home = dir.path().display().to_string();
    let enabled = plin()
        .args(["feed", "enable", "--accept-policy", "--json"])
        .env_clear()
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .output()
        .unwrap();
    assert!(enabled.status.success(), "stderr: {}", stderr(&enabled));
    let report: Value = serde_json::from_str(&stdout(&enabled)).unwrap();
    assert_eq!(report["enabled"], true);
    assert_eq!(
        PathBuf::from(report["data_dir"].as_str().unwrap()),
        data_home.join("plin")
    );
    assert!(data_home.join("plin/feed/state.json").is_file());

    let status = plin()
        .args(["feed", "status", "--json"])
        .env_clear()
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg_data)
        .output()
        .unwrap();
    assert!(status.status.success(), "stderr: {}", stderr(&status));
    let report: Value = serde_json::from_str(&stdout(&status)).unwrap();
    assert_eq!(report["enabled"], true);
    assert_eq!(
        PathBuf::from(report["data_dir"].as_str().unwrap()),
        data_home.join("plin")
    );
    let keys = report["trusted_keys"].as_array().unwrap();
    assert!(keys.iter().any(|key| key["key_id"] == "plin-feed-2026-01"));
}

#[test]
fn feed_uninstall_missing_entry_reports_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let data_dir = dir.path().join("plin-data");
    let output = plin()
        .args(["feed", "uninstall", "org.plin.missing", "--data-dir"])
        .arg(&data_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let report: Value = serde_json::from_str(&stdout(&output)).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["error"]["kind"], "entry_not_installed");
    assert!(!data_dir.exists());

    let human = plin()
        .args(["feed", "uninstall", "org.plin.missing", "--data-dir"])
        .arg(&data_dir)
        .output()
        .unwrap();
    assert!(!human.status.success());
    assert!(stderr(&human).contains("not installed"));
}

#[test]
fn detect_human_output_lists_environment_fields() {
    let output = plin()
        .arg("detect")
        .env_clear()
        .env("WAYLAND_DISPLAY", "wayland-0")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("os: linux"), "{text}");
    assert!(text.contains("session_kind: wayland"), "{text}");
    assert!(text.contains("wayland_display: wayland-0"), "{text}");
    assert!(text.contains("plin_version: 0.1.0-alpha.1"), "{text}");
    assert!(text.contains("runtime_dir_present: false"), "{text}");
}
