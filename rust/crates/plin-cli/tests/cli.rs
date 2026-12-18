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
