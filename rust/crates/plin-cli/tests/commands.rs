use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use ed25519_dalek::{Signer, SigningKey};
use flate2::read::GzDecoder;
use plin_config::{Config, ConfigStore};
use plin_runtime::{
    GlibcVersion, RuntimeFile, RuntimeManifest, RuntimeSignature, RuntimeStore, SignedRuntime,
    TrustStore, VerifyPolicy,
};
use plind::archive::{read_tar_gz, write_raw_tar_gz, ArchiveLimits};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn fixture_vpx() -> PathBuf {
    repo_root().join("rust/crates/plind/tests/fixtures/fake_vpx.py")
}

struct TestEnv {
    dir: tempfile::TempDir,
    home: PathBuf,
    config_home: PathBuf,
    data_home: PathBuf,
    runtime_dir: PathBuf,
}

impl TestEnv {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let config_home = dir.path().join("config");
        let data_home = dir.path().join("data");
        let runtime_dir = dir.path().join("run");
        for path in [&home, &config_home, &data_home, &runtime_dir] {
            fs::create_dir_all(path).unwrap();
        }
        Self {
            dir,
            home,
            config_home,
            data_home,
            runtime_dir,
        }
    }

    fn config_path(&self) -> PathBuf {
        self.config_home.join("plin/config.toml")
    }

    fn data_dir(&self) -> PathBuf {
        self.data_home.join("plin")
    }

    fn write_config(&self, config: &Config) -> PathBuf {
        let path = self.config_path();
        ConfigStore::save_atomic(&path, config).unwrap();
        path
    }

    fn write_config_raw(&self, text: &str) -> PathBuf {
        let path = self.config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_plin"));
        command
            .env_clear()
            .env("HOME", &self.home)
            .env("XDG_CONFIG_HOME", &self.config_home)
            .env("XDG_DATA_HOME", &self.data_home)
            .env("XDG_RUNTIME_DIR", &self.runtime_dir)
            .env(
                "PATH",
                std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
            );
        command
    }

    fn table(&self, name: &str, contents: &[u8]) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::write(&path, contents).unwrap();
        path
    }
}

fn parse_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout is not JSON ({error}); stdout={:?} stderr={:?}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn stdout_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn write_script(dir: &Path, name: &str, envs: &[(&str, String)], fixture: &Path) -> PathBuf {
    fn quote(value: &str) -> String {
        format!("'{}'", value.replace('\'', "'\"'\"'"))
    }
    let path = dir.join(name);
    let mut script = String::from("#!/bin/sh\n");
    for (key, value) in envs {
        script.push_str(&format!("export {key}={}\n", quote(value)));
    }
    script.push_str(&format!(
        "exec {} \"$@\"\n",
        quote(&fixture.to_string_lossy())
    ));
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut condition: F) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    condition()
}

fn proc_alive(pid: i32) -> bool {
    let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(_) => return false,
    };
    let state = stat.split_whitespace().nth(2).unwrap_or("");
    state != "Z" && !state.is_empty()
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::new();
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn config_with_fresh_ids(label: &str, sink: &str) -> Config {
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    for (index, display) in profile.displays.iter_mut().enumerate() {
        let digest = Sha256::digest(format!("{label}-display-{index}").as_bytes());
        display.id = format!("edid:sha256:{}", hex(&digest));
    }
    profile.match_displays = profile
        .displays
        .iter()
        .map(|display| display.id.clone())
        .collect();
    profile.audio.playfield_sink = sink.to_string();
    config
}

#[test]
fn launch_success_crash_timeout_cancel_and_large_output() {
    let env = TestEnv::new();
    env.write_config(&Config::example());
    let table = env.table("table.vpx", b"synthetic table fixture");
    let log_dir = env.dir.path().join("vpx-logs");
    fs::create_dir_all(&log_dir).unwrap();
    let fake_log = log_dir.join("fake.json");
    let normal_wrapper = write_script(
        &log_dir,
        "normal.sh",
        &[
            ("FAKE_VPX_LOG", fake_log.to_string_lossy().to_string()),
            ("FAKE_VPX_MODE", "normal".to_string()),
        ],
        &fixture_vpx(),
    );
    let info_sentinel = env.dir.path().join("table.info");
    fs::write(&info_sentinel, b"info-sentinel").unwrap();

    let output = env
        .command()
        .args(["launch", "--table-id", "vps:1", "--vpx-bin"])
        .arg(&normal_wrapper)
        .arg("--json")
        .arg(&table)
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let report = parse_json(&output);
    assert_eq!(report["state"], "RETURN");
    assert_eq!(report["success"], true);
    assert_eq!(report["exit_code"], 0);
    assert_eq!(report["table_id"], "vps:1");
    assert_eq!(report["profile"], "cabinet");
    assert_eq!(report["session"], "x11");
    assert_eq!(report["session_fallback"], true);
    let generated = PathBuf::from(report["generated_dir"].as_str().unwrap());
    for name in [
        "runtime.ini",
        "table.ini",
        "x11-layout.sh",
        "placement-notes.txt",
        "argv.json",
        "env.json",
        "validation-report.json",
    ] {
        assert!(generated.join(name).is_file(), "missing {name}");
    }
    let fake: Value = serde_json::from_slice(&fs::read(&fake_log).unwrap()).unwrap();
    let argv: Vec<&str> = fake["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(argv.contains(&"-Play"));
    assert!(argv.contains(&"-Ini"));
    assert!(argv.contains(&"-TableIni"));
    assert_eq!(fake["env"]["PLIN_TABLE_ID"], "vps:1");
    assert_eq!(fake["env"]["PLIN_PROFILE"], "cabinet");
    assert!(Path::new(report["report_path"].as_str().unwrap()).is_file());
    assert!(env.data_dir().join("logs/launch-history.jsonl").is_file());
    assert_eq!(fs::read(&info_sentinel).unwrap(), b"info-sentinel");
    assert!(!generated.join(".info").exists());

    // Human output and render rotation override.
    let human = env
        .command()
        .args([
            "launch",
            "--table-id",
            "vps:2",
            "--render-rotation",
            "180",
            "--vpx-bin",
        ])
        .arg(&normal_wrapper)
        .arg(&table)
        .output()
        .unwrap();
    assert!(human.status.success(), "stderr: {}", stderr_text(&human));
    let human_text = stdout_text(&human);
    assert!(human_text.contains("RETURN"), "{human_text}");
    assert!(human_text.contains("generated_dir:"), "{human_text}");
    assert!(human_text.contains("report_path:"), "{human_text}");
    // Latest generated validation report reflects the render rotation override.
    let generated_root = env.data_dir().join("generated");
    let mut reports: Vec<PathBuf> = fs::read_dir(&generated_root)
        .unwrap()
        .flatten()
        .map(|entry| entry.path().join("validation-report.json"))
        .filter(|path| path.is_file())
        .collect();
    reports.sort();
    let latest = reports.last().unwrap();
    let validation: Value = serde_json::from_slice(&fs::read(latest).unwrap()).unwrap();
    assert_eq!(validation["render_rotation"], 180);

    // Crash exits nonzero and reports the exit code.
    let crash_wrapper = write_script(
        &log_dir,
        "crash.sh",
        &[
            ("FAKE_VPX_MODE", "crash".to_string()),
            ("FAKE_VPX_EXIT", "11".to_string()),
        ],
        &fixture_vpx(),
    );
    let crash = env
        .command()
        .args(["launch", "--table-id", "vps:crash", "--vpx-bin"])
        .arg(&crash_wrapper)
        .args(["--json"])
        .arg(&table)
        .output()
        .unwrap();
    assert!(!crash.status.success());
    let crash_report = parse_json(&crash);
    assert_eq!(crash_report["state"], "FAILED");
    assert_eq!(crash_report["exit_code"], 11);
    assert_eq!(crash_report["success"], false);
    assert!(crash_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("code 11"));

    // Timeout kills a hanging process group and its child.
    let timeout_child = log_dir.join("timeout-child.pid");
    let timeout_wrapper = write_script(
        &log_dir,
        "timeout.sh",
        &[
            ("FAKE_VPX_MODE", "hang".to_string()),
            ("FAKE_VPX_SPAWN_CHILD", "1".to_string()),
            (
                "FAKE_VPX_CHILD_PID",
                timeout_child.to_string_lossy().to_string(),
            ),
        ],
        &fixture_vpx(),
    );
    let timeout = env
        .command()
        .args([
            "launch",
            "--table-id",
            "vps:timeout",
            "--timeout-ms",
            "120",
            "--grace-ms",
            "150",
            "--vpx-bin",
        ])
        .arg(&timeout_wrapper)
        .arg("--json")
        .arg(&table)
        .output()
        .unwrap();
    assert!(!timeout.status.success());
    let timeout_report = parse_json(&timeout);
    assert_eq!(timeout_report["state"], "TIMED_OUT");
    assert_eq!(timeout_report["timed_out"], true);
    let child_pid: i32 = fs::read_to_string(&timeout_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(wait_until(Duration::from_secs(4), || !proc_alive(
        child_pid
    )));
    assert!(wait_until(Duration::from_secs(4), || {
        !proc_alive(timeout_report["pid"].as_u64().unwrap_or(0) as i32)
    }));

    // Large output does not deadlock on pipes.
    let large_wrapper = write_script(
        &log_dir,
        "large.sh",
        &[
            ("FAKE_VPX_LARGE", "1".to_string()),
            ("FAKE_VPX_LARGE_BYTES", (3 * 1024 * 1024).to_string()),
        ],
        &fixture_vpx(),
    );
    let large = env
        .command()
        .args(["launch", "--table-id", "vps:large", "--vpx-bin"])
        .arg(&large_wrapper)
        .args(["--json"])
        .arg(&table)
        .output()
        .unwrap();
    assert!(large.status.success(), "stderr: {}", stderr_text(&large));
    let large_report = parse_json(&large);
    assert_eq!(large_report["state"], "RETURN");
    assert!(
        fs::metadata(large_report["stdout_log"].as_str().unwrap())
            .unwrap()
            .len()
            > 1024 * 1024
    );

    // SIGTERM cancels a running launch and reaps its process group.
    let cancel_child = log_dir.join("cancel-child.pid");
    let cancel_wrapper = write_script(
        &log_dir,
        "cancel.sh",
        &[
            ("FAKE_VPX_MODE", "hang".to_string()),
            ("FAKE_VPX_SPAWN_CHILD", "1".to_string()),
            (
                "FAKE_VPX_CHILD_PID",
                cancel_child.to_string_lossy().to_string(),
            ),
        ],
        &fixture_vpx(),
    );
    let child = env
        .command()
        .args([
            "launch",
            "--table-id",
            "vps:cancel",
            "--grace-ms",
            "150",
            "--vpx-bin",
        ])
        .arg(&cancel_wrapper)
        .arg("--json")
        .arg(&table)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let child_pid_file = cancel_child.clone();
    assert!(
        wait_until(Duration::from_secs(8), || {
            fs::read_to_string(&child_pid_file)
                .ok()
                .and_then(|text| text.trim().parse::<i32>().ok())
                .is_some_and(proc_alive)
        }),
        "fake child did not start"
    );
    std::thread::sleep(Duration::from_millis(100));
    let kill_status = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill_status.success());
    let output = child.wait_with_output().unwrap();
    assert!(!output.status.success());
    let cancelled = parse_json(&output);
    assert_eq!(cancelled["state"], "CANCELLED");
    assert_eq!(cancelled["cancelled"], true);
    let grandchild: i32 = fs::read_to_string(&cancel_child)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(wait_until(Duration::from_secs(4), || !proc_alive(
        grandchild
    )));
    assert!(wait_until(Duration::from_secs(4), || {
        !proc_alive(cancelled["pid"].as_u64().unwrap_or(0) as i32)
    }));

    // Missing runtime/vpx binary and unknown profile fail with actionable text.
    let no_vpx = env
        .command()
        .args(["launch", "--table-id", "vps:9", "--json"])
        .arg(&table)
        .output()
        .unwrap();
    assert!(!no_vpx.status.success());
    let no_vpx_report = parse_json(&no_vpx);
    assert_eq!(no_vpx_report["state"], "FAILED");
    assert!(no_vpx_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("runtime"));
    let bad_profile = env
        .command()
        .args(["launch", "--profile", "missing-profile", "--vpx-bin"])
        .arg(&normal_wrapper)
        .arg("--json")
        .arg(&table)
        .output()
        .unwrap();
    assert!(!bad_profile.status.success());
    let bad_profile_report = parse_json(&bad_profile);
    assert_eq!(bad_profile_report["state"], "FAILED");
    assert!(bad_profile_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("profile"));
    let _ = &env.runtime_dir;
}

#[test]
fn diagnostics_export_redacts_secrets_and_supports_output() {
    let env = TestEnv::new();
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.dof.config_dir = Some("/home/planteduser/secret".to_string());
    profile.audio.playfield_sink = "token=CONFIGPLANT123".to_string();
    env.write_config(&config);
    let log_dir = env.data_dir().join("logs");
    fs::create_dir_all(&log_dir).unwrap();
    let planted = format!(
        "Authorization: Bearer LOGSECRET789 token=QUERYSECRET123 serial=SN-7788 \
         mail=alice@example.org path=/home/planteduser/x data={} config={} session=planted-session \
         -----BEGIN PRIVATE KEY-----\nPRIVATEKEYDATA\n-----END PRIVATE KEY-----\n",
        env.data_dir().display(),
        env.config_path().display()
    );
    fs::write(log_dir.join("seed.log"), planted).unwrap();
    let output = env
        .command()
        .args(["diagnostics", "export", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let report = parse_json(&output);
    let path = PathBuf::from(report["path"].as_str().unwrap());
    assert!(path.is_file());
    assert!(path.starts_with(env.data_dir().join("exports")));
    assert_eq!(
        fs::symlink_metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let raw = fs::read(&path).unwrap();
    assert_eq!(report["size_bytes"], raw.len());
    assert_eq!(report["sha256"], hex(&Sha256::digest(&raw)));
    let data_dir_text = env.data_dir().to_string_lossy().to_string();
    let config_text = env.config_path().to_string_lossy().to_string();
    let sentinels = [
        "LOGSECRET789",
        "QUERYSECRET123",
        "SN-7788",
        "alice@example.org",
        "planteduser",
        "CONFIGPLANT123",
        "PRIVATEKEYDATA",
        "planted-session",
        data_dir_text.as_str(),
        config_text.as_str(),
    ];
    let raw_text = String::from_utf8_lossy(&raw);
    let mut decompressed = Vec::new();
    GzDecoder::new(&raw[..])
        .read_to_end(&mut decompressed)
        .unwrap();
    let decompressed_text = String::from_utf8_lossy(&decompressed);
    for sentinel in sentinels {
        assert!(
            !raw_text.contains(sentinel),
            "raw archive leaked {sentinel}"
        );
        assert!(
            !decompressed_text.contains(sentinel),
            "decompressed archive leaked {sentinel}"
        );
    }
    let entries = read_tar_gz(&raw, ArchiveLimits::default(), |name| {
        name == "manifest.json"
            || name == "versions.json"
            || name == "system.json"
            || name == "config.redacted.toml"
            || name == "launch-history.json"
            || name == "feed-status.json"
            || (name.starts_with("logs/") && name.ends_with(".log"))
    })
    .unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"logs/seed.log"));
    assert!(names.contains(&"config.redacted.toml"));
    assert!(names.contains(&"manifest.json"));
    for entry in &entries {
        let text = String::from_utf8_lossy(&entry.data);
        for sentinel in sentinels {
            assert!(!text.contains(sentinel), "{} leaked {sentinel}", entry.name);
        }
        assert!(!entry.name.contains("..") && !entry.name.starts_with('/'));
        assert!(!entry.name.contains(".info"));
    }
    let manifest: Value = serde_json::from_slice(
        &entries
            .iter()
            .find(|entry| entry.name == "manifest.json")
            .unwrap()
            .data,
    )
    .unwrap();
    assert_eq!(manifest["redacted"], true);

    // Explicit --output and human output.
    let custom = env.dir.path().join("custom-diagnostics.tar.gz");
    let human = env
        .command()
        .args(["diagnostics", "export", "--output"])
        .arg(&custom)
        .output()
        .unwrap();
    assert!(human.status.success(), "stderr: {}", stderr_text(&human));
    assert!(custom.is_file());
    assert!(stdout_text(&human).contains("diagnostics exported:"));
    assert!(stdout_text(&human).contains("sha256:"));
}

#[test]
fn profile_apply_updates_default_with_snapshot_and_rejects_unknown() {
    let env = TestEnv::new();
    let mut config = Config::example();
    let mut second = config.profiles.get("cabinet").unwrap().clone();
    for (index, display) in second.displays.iter_mut().enumerate() {
        let digest = Sha256::digest(format!("desk-display-{index}").as_bytes());
        display.id = format!("edid:sha256:{}", hex(&digest));
    }
    second.match_displays = second
        .displays
        .iter()
        .map(|display| display.id.clone())
        .collect();
    config.profiles.insert("desk".to_string(), second);
    let config_path = env.write_config(&config);

    let output = env
        .command()
        .args(["profile", "apply", "desk", "--json"])
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let report = parse_json(&output);
    assert_eq!(report["previous_default"], "cabinet");
    assert_eq!(report["new_default"], "desk");
    assert_eq!(report["changed"], true);
    let snapshot = PathBuf::from(report["snapshot_path"].as_str().unwrap());
    assert!(snapshot.is_file());
    assert_eq!(
        Config::load_strict(&config_path)
            .unwrap()
            .preferences
            .default_profile,
        "desk"
    );
    assert_eq!(
        Config::load_strict(&snapshot)
            .unwrap()
            .preferences
            .default_profile,
        "cabinet"
    );

    let same = env
        .command()
        .args(["profile", "apply", "desk", "--json"])
        .output()
        .unwrap();
    assert!(same.status.success());
    assert_eq!(parse_json(&same)["changed"], false);

    let missing = env
        .command()
        .args(["profile", "apply", "missing", "--json"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    let error = parse_json(&missing);
    assert_eq!(error["ok"], false);
    assert_eq!(error["error"]["kind"], "unknown_profile");

    let human = env
        .command()
        .args(["profile", "apply", "cabinet"])
        .output()
        .unwrap();
    assert!(human.status.success());
    assert!(stdout_text(&human).contains("desk -> cabinet"));
    let _ = env.write_config_raw("broken [[[");
    let invalid = env
        .command()
        .args(["profile", "apply", "cabinet", "--json"])
        .output()
        .unwrap();
    assert!(!invalid.status.success());
    assert_eq!(parse_json(&invalid)["error"]["kind"], "invalid_config");
}

fn make_runtime(
    root: &Path,
    key: &SigningKey,
    key_id: &str,
    runtime_id: &str,
    version: &str,
) -> (RuntimeManifest, PathBuf, PathBuf) {
    let payload = root.join(format!("payload-{runtime_id}"));
    fs::create_dir_all(payload.join("bin")).unwrap();
    let files_data = [
        ("bin/VPinballX_BGFX", b"#!/bin/sh\nexit 0\n".to_vec(), true),
        ("NOTICE.txt", b"synthetic runtime notice".to_vec(), false),
    ];
    let mut files = Vec::new();
    for (path, content, executable) in files_data {
        let full = payload.join(path);
        fs::write(&full, &content).unwrap();
        files.push(RuntimeFile {
            path: path.to_string(),
            sha256: hex(&Sha256::digest(&content)),
            size_bytes: content.len() as u64,
            executable,
        });
    }
    let signed = SignedRuntime {
        runtime_id: runtime_id.to_string(),
        version: version.to_string(),
        adapter: "vpx109".to_string(),
        target: "linux-x86_64".to_string(),
        vpx_commit: "01908a0fb".to_string(),
        glibc_floor: "2.35".to_string(),
        created_at: "2026-12-18T00:00:00Z".to_string(),
        files,
    };
    let signature = key.sign(&signed.canonical_bytes().unwrap());
    let manifest = RuntimeManifest {
        schema: 1,
        signed,
        signatures: vec![RuntimeSignature {
            key_id: key_id.to_string(),
            algorithm: "ed25519".to_string(),
            signature: hex(&signature.to_bytes()),
        }],
    };
    let manifest_path = root.join(format!("{runtime_id}.manifest.json"));
    fs::write(&manifest_path, manifest.to_json_pretty().unwrap()).unwrap();
    (manifest, manifest_path, payload)
}

#[test]
fn runtime_verify_and_rollback_commands() {
    let env = TestEnv::new();
    let fixtures = env.dir.path().join("runtime-fixtures");
    fs::create_dir_all(&fixtures).unwrap();
    let keys_dir = fixtures.join("keys");
    fs::create_dir_all(&keys_dir).unwrap();
    let key = SigningKey::from_bytes(&[0x33; 32]);
    let public = key.verifying_key().to_bytes();
    fs::write(
        keys_dir.join("test-key.json"),
        serde_json::to_vec(&json!({
            "key_id": "test-runtime-key",
            "algorithm": "ed25519",
            "public_key": hex(&public),
        }))
        .unwrap(),
    )
    .unwrap();
    let (_manifest_one, manifest_one_path, payload_one) = make_runtime(
        &fixtures,
        &key,
        "test-runtime-key",
        "vpx-test-1",
        "10.9.0-1",
    );
    let (_manifest_two, manifest_two_path, payload_two) = make_runtime(
        &fixtures,
        &key,
        "test-runtime-key",
        "vpx-test-2",
        "10.9.0-2",
    );

    let verify = env
        .command()
        .args(["runtime", "verify", "--manifest"])
        .arg(&manifest_one_path)
        .arg("--payload")
        .arg(&payload_one)
        .arg("--keys-dir")
        .arg(&keys_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(verify.status.success(), "stderr: {}", stderr_text(&verify));
    let report = parse_json(&verify);
    assert_eq!(report["valid"], true);
    assert_eq!(report["runtime_id"], "vpx-test-1");
    assert_eq!(report["version"], "10.9.0-1");
    assert_eq!(report["files"], 2);
    assert_eq!(report["adapter"], "vpx109");
    assert_eq!(report["trusted_key_ids"], json!(["test-runtime-key"]));

    // Tampered payload hash fails.
    let tampered_payload = fixtures.join("tampered-payload");
    fs::create_dir_all(tampered_payload.join("bin")).unwrap();
    fs::copy(
        payload_one.join("bin/VPinballX_BGFX"),
        tampered_payload.join("bin/VPinballX_BGFX"),
    )
    .unwrap();
    fs::write(tampered_payload.join("bin/VPinballX_BGFX"), b"tampered").unwrap();
    fs::copy(
        payload_one.join("NOTICE.txt"),
        tampered_payload.join("NOTICE.txt"),
    )
    .unwrap();
    let tampered = env
        .command()
        .args(["runtime", "verify", "--manifest"])
        .arg(&manifest_one_path)
        .arg("--payload")
        .arg(&tampered_payload)
        .arg("--keys-dir")
        .arg(&keys_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!tampered.status.success());
    let tampered_json = parse_json(&tampered);
    assert_eq!(tampered_json["valid"], false);
    assert!(tampered_json["error"]["message"].is_string());

    // Missing --keys-dir is refused (no embedded runtime trust keys).
    let no_keys = env
        .command()
        .args(["runtime", "verify", "--manifest"])
        .arg(&manifest_one_path)
        .arg("--payload")
        .arg(&payload_one)
        .arg("--json")
        .output()
        .unwrap();
    assert!(!no_keys.status.success());
    assert_eq!(parse_json(&no_keys)["error"]["kind"], "missing_keys_dir");

    let human = env
        .command()
        .args(["runtime", "verify", "--manifest"])
        .arg(&manifest_one_path)
        .arg("--payload")
        .arg(&payload_one)
        .arg("--keys-dir")
        .arg(&keys_dir)
        .output()
        .unwrap();
    assert!(human.status.success());
    assert!(stdout_text(&human).contains("runtime verified: vpx-test-1"));

    // Install two verified runtimes into the store, then rollback CLI.
    let store = RuntimeStore::new(env.data_dir().join("runtimes"));
    let trust = TrustStore::new()
        .with_hex("test-runtime-key", &hex(&public))
        .unwrap();
    let policy = VerifyPolicy::new(
        ["linux-x86_64", "linux-aarch64"],
        ["vpx109"],
        GlibcVersion::new(2, 35),
    );
    let manifest_one =
        RuntimeManifest::from_json_str(&fs::read_to_string(&manifest_one_path).unwrap()).unwrap();
    let manifest_two =
        RuntimeManifest::from_json_str(&fs::read_to_string(&manifest_two_path).unwrap()).unwrap();
    store
        .install_from_dir(&payload_one, &manifest_one, &trust, &policy)
        .unwrap();
    store
        .install_from_dir(&payload_two, &manifest_two, &trust, &policy)
        .unwrap();
    let mut config = Config::example();
    config.runtime.id = "vpx-test-2".to_string();
    let config_path = env.write_config(&config);

    let rollback = env.command().args(["rollback", "--json"]).output().unwrap();
    assert!(
        rollback.status.success(),
        "stderr: {}",
        stderr_text(&rollback)
    );
    let rollback_json = parse_json(&rollback);
    assert_eq!(rollback_json["previous_active"], "vpx-test-2");
    assert_eq!(rollback_json["new_active"], "vpx-test-1");
    assert_eq!(rollback_json["config"]["updated"], true);
    assert_eq!(
        Config::load_strict(&config_path).unwrap().runtime.id,
        "vpx-test-1"
    );
    assert_eq!(
        Config::load_strict(plin_config::snapshot_path(&config_path))
            .unwrap()
            .runtime
            .id,
        "vpx-test-2"
    );

    let rollback_again = env.command().args(["rollback", "--json"]).output().unwrap();
    assert!(rollback_again.status.success());
    let again_json = parse_json(&rollback_again);
    assert_eq!(again_json["previous_active"], "vpx-test-1");
    assert_eq!(again_json["new_active"], "vpx-test-2");
    assert_eq!(
        Config::load_strict(&config_path).unwrap().runtime.id,
        "vpx-test-2"
    );

    // Single runtime has no previous to roll back to; actionable failure.
    let single_env = TestEnv::new();
    let single_store = RuntimeStore::new(single_env.data_dir().join("runtimes"));
    single_store
        .install_from_dir(&payload_one, &manifest_one, &trust, &policy)
        .unwrap();
    let single = single_env
        .command()
        .args(["rollback", "--json"])
        .output()
        .unwrap();
    assert!(!single.status.success());
    let single_json = parse_json(&single);
    assert_eq!(single_json["ok"], false);
    assert_eq!(single_json["error"]["kind"], "rollback_unavailable");
    assert!(single_json["error"]["message"]
        .as_str()
        .unwrap()
        .contains("previous"));
    let single_human = single_env.command().args(["rollback"]).output().unwrap();
    assert!(!single_human.status.success());
    assert!(stderr_text(&single_human).contains("hint:"));
    let _ = env.runtime_dir;
}

fn setup_backup_env() -> (TestEnv, PathBuf) {
    let env = TestEnv::new();
    // Saving twice creates a valid config.toml.bak snapshot.
    let config_path = env.write_config(&Config::example());
    let config = Config::example();
    ConfigStore::save_atomic(&config_path, &config).unwrap();
    let feed_dir = env.data_dir().join("feed");
    fs::create_dir_all(feed_dir.join("provenance")).unwrap();
    fs::write(
        feed_dir.join("state.json"),
        br#"{"schema":1,"enabled":true,"automation_enabled":false,"policy_accepted":true,"accepted_policy_at":null,"feeds":{}}"#,
    )
    .unwrap();
    fs::write(
        feed_dir.join("installed.json"),
        br#"{"schema":1,"entries":{"org.plin.demo-table":{"entry_id":"org.plin.demo-table","title":"Demo","feed_id":"test.open-tables","feed_version":1,"manifest_sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","version":"1.2.0","filename":"demo.vpx","relative_path":"library/open-tables/org.plin.demo-table/demo.vpx","sha256":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef","size_bytes":10,"installed_at":"2026-12-18T00:00:00Z","attribution":"Demo","license":"CC-BY-4.0"}}}"#,
    )
    .unwrap();
    fs::write(
        feed_dir.join("provenance/org.plin.demo-table.json"),
        br#"{"schema":1,"entry_id":"org.plin.demo-table"}"#,
    )
    .unwrap();
    // Content and staging that must never be in the backup archive.
    let lib = env
        .data_dir()
        .join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&lib).unwrap();
    fs::write(lib.join("demo.vpx"), b"TABLEPAYLOADDO_NOT_INCLUDE").unwrap();
    fs::write(lib.join(".info"), b"INFO_DO_NOT_INCLUDE").unwrap();
    let staging = feed_dir.join("staging/tmp");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("blob.vpx"), b"STAGING_DO_NOT_INCLUDE").unwrap();
    fs::write(env.data_dir().join("logs/plind.log"), "LOGDO_NOT_INCLUDE").unwrap_or_else(|_| {
        fs::create_dir_all(env.data_dir().join("logs")).unwrap();
        fs::write(env.data_dir().join("logs/plind.log"), "LOGDO_NOT_INCLUDE").unwrap();
    });
    let backup = env.dir.path().join("backup.tar.gz");
    (env, backup)
}

#[test]
fn backup_restore_conflict_modes_and_traversal_rejection() {
    let (env, backup) = setup_backup_env();
    let output = env
        .command()
        .args(["backup", "--output"])
        .arg(&backup)
        .arg("--json")
        .output()
        .unwrap();
    assert!(output.status.success(), "stderr: {}", stderr_text(&output));
    let report = parse_json(&output);
    assert_eq!(report["config_included"], true);
    assert_eq!(report["config_snapshot_included"], true);
    assert_eq!(report["feed_state_included"], true);
    assert_eq!(report["installed_metadata_included"], true);
    assert_eq!(report["provenance_files"], json!(["org.plin.demo-table"]));
    assert_eq!(
        report["known_content_paths"],
        json!(["library/open-tables/org.plin.demo-table/demo.vpx"])
    );
    let raw = fs::read(&backup).unwrap();
    assert_eq!(report["sha256"], hex(&Sha256::digest(&raw)));
    let mut decompressed = Vec::new();
    GzDecoder::new(&raw[..])
        .read_to_end(&mut decompressed)
        .unwrap();
    let text = String::from_utf8_lossy(&decompressed);
    for forbidden in [
        "TABLEPAYLOADDO_NOT_INCLUDE",
        "INFO_DO_NOT_INCLUDE",
        "STAGING_DO_NOT_INCLUDE",
        "LOGDO_NOT_INCLUDE",
    ] {
        assert!(!text.contains(forbidden), "backup leaked {forbidden}");
    }
    let entries = read_tar_gz(&raw, ArchiveLimits::default(), |_| true).unwrap();
    let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
    assert!(names.contains(&"config.toml"));
    assert!(names.contains(&"config.toml.bak"));
    assert!(names.contains(&"feed/state.json"));
    assert!(names.contains(&"feed/installed.json"));
    assert!(names.contains(&"feed/provenance/org.plin.demo-table.json"));
    assert!(names.contains(&"manifest.json"));
    for name in &names {
        assert!(
            *name == "manifest.json"
                || *name == "config.toml"
                || *name == "config.toml.bak"
                || *name == "feed/state.json"
                || *name == "feed/installed.json"
                || name.starts_with("feed/provenance/"),
            "unexpected backup member {name}"
        );
        assert!(!name.contains("library") && !name.contains(".info") && !name.contains("staging"));
    }

    // Restore into fresh machine paths.
    let target_config = env.dir.path().join("target/cfg/config.toml");
    let target_data = env.dir.path().join("target/data");
    let restore = env
        .command()
        .args(["restore"])
        .arg(&backup)
        .arg("--config")
        .arg(&target_config)
        .arg("--data-dir")
        .arg(&target_data)
        .args(["--json"])
        .output()
        .unwrap();
    assert!(
        restore.status.success(),
        "stderr: {}",
        stderr_text(&restore)
    );
    let restore_json = parse_json(&restore);
    assert_eq!(restore_json["config"]["written"], true);
    assert_eq!(restore_json["config"]["snapshot_restored"], true);
    assert_eq!(
        restore_json["config"]["profiles_imported"],
        json!(["cabinet"])
    );
    assert_eq!(restore_json["config"]["default_profile_preserved"], false);
    assert_eq!(restore_json["feed"]["state_written"], true);
    assert_eq!(restore_json["feed"]["installed_written"], true);
    assert_eq!(
        restore_json["feed"]["provenance_written"],
        json!(["org.plin.demo-table"])
    );
    assert_eq!(
        restore_json["content_paths"]["missing"],
        json!(["library/open-tables/org.plin.demo-table/demo.vpx"])
    );
    assert_eq!(restore_json["info_files_modified"], false);
    assert!(Config::load_strict(&target_config).is_ok());
    assert!(target_config.with_file_name("config.toml.bak").is_file());
    assert!(target_data.join("feed/state.json").is_file());
    assert!(target_data.join("feed/installed.json").is_file());
    assert!(target_data
        .join("feed/provenance/org.plin.demo-table.json")
        .is_file());
    assert!(!target_data
        .join("library/open-tables/org.plin.demo-table/demo.vpx")
        .exists());
    assert!(!target_data
        .join("library/open-tables/org.plin.demo-table/.info")
        .exists());

    // Existing machine config/feed conflicts.
    let conflict_config = target_config.clone();
    let mut local = config_with_fresh_ids("local", "local-sink");
    let mut second = config_with_fresh_ids("local-default", "local-default-sink")
        .profiles
        .get("cabinet")
        .unwrap()
        .clone();
    second.match_displays = second
        .displays
        .iter()
        .map(|display| display.id.clone())
        .collect();
    local.profiles.insert("local-default".to_string(), second);
    let mut existing_restored = config_with_fresh_ids("existing-restored", "existing-sink")
        .profiles
        .get("cabinet")
        .unwrap()
        .clone();
    existing_restored.match_displays = existing_restored
        .displays
        .iter()
        .map(|display| display.id.clone())
        .collect();
    local
        .profiles
        .insert("cabinet-restored".to_string(), existing_restored);
    local.preferences.default_profile = "local-default".to_string();
    ConfigStore::save_atomic(&conflict_config, &local).unwrap();
    let target_data = restore_json["config"]["path"]
        .as_str()
        .map(|_| env.dir.path().join("target/data"))
        .unwrap();
    fs::write(target_data.join("feed/state.json"), b"{\"local\":true}").unwrap();
    let local_info = target_data.join("library/open-tables/org.plin.demo-table/.info");
    fs::create_dir_all(local_info.parent().unwrap()).unwrap();
    fs::write(&local_info, b"LOCAL_INFO_SENTINEL").unwrap();

    let fail = env
        .command()
        .args(["restore"])
        .arg(&backup)
        .arg("--config")
        .arg(&conflict_config)
        .arg("--data-dir")
        .arg(&target_data)
        .args(["--json"])
        .output()
        .unwrap();
    assert!(!fail.status.success());
    let fail_json = parse_json(&fail);
    assert_eq!(fail_json["error"]["kind"], "conflict");
    assert_eq!(
        Config::load_strict(&conflict_config)
            .unwrap()
            .preferences
            .default_profile,
        "local-default"
    );
    assert_eq!(
        fs::read_to_string(target_data.join("feed/state.json")).unwrap(),
        "{\"local\":true}"
    );
    assert_eq!(fs::read(&local_info).unwrap(), b"LOCAL_INFO_SENTINEL");

    let rename = env
        .command()
        .args(["restore"])
        .arg(&backup)
        .arg("--config")
        .arg(&conflict_config)
        .arg("--data-dir")
        .arg(&target_data)
        .args(["--conflict", "rename", "--json"])
        .output()
        .unwrap();
    assert!(rename.status.success(), "stderr: {}", stderr_text(&rename));
    let rename_json = parse_json(&rename);
    assert_eq!(rename_json["config"]["default_profile_preserved"], true);
    assert_eq!(rename_json["config"]["default_profile"], "local-default");
    assert_eq!(
        rename_json["config"]["profiles_renamed"],
        json!([{"from": "cabinet", "to": "cabinet-restored-2"}])
    );
    let merged = Config::load_strict(&conflict_config).unwrap();
    assert!(merged.profiles.contains_key("cabinet-restored-2"));
    assert!(merged.profiles.contains_key("cabinet-restored"));
    assert!(merged.profiles.contains_key("local-default"));
    assert_eq!(merged.preferences.default_profile, "local-default");
    assert_eq!(rename_json["feed"]["state_written"], false);
    assert!(rename_json["feed"]["skipped_conflicts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item == "feed/state.json"));
    assert_eq!(
        fs::read_to_string(target_data.join("feed/state.json")).unwrap(),
        "{\"local\":true}"
    );
    assert_eq!(fs::read(&local_info).unwrap(), b"LOCAL_INFO_SENTINEL");

    let overwrite = env
        .command()
        .args(["restore"])
        .arg(&backup)
        .arg("--config")
        .arg(&conflict_config)
        .arg("--data-dir")
        .arg(&target_data)
        .args(["--conflict", "overwrite", "--json"])
        .output()
        .unwrap();
    assert!(
        overwrite.status.success(),
        "stderr: {}",
        stderr_text(&overwrite)
    );
    let overwrite_json = parse_json(&overwrite);
    assert_eq!(overwrite_json["config"]["default_profile"], "cabinet");
    assert_eq!(overwrite_json["config"]["default_profile_preserved"], false);
    assert_eq!(overwrite_json["feed"]["state_written"], true);
    assert!(overwrite_json["feed"]["overwritten"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item == "feed/state.json"));
    assert_eq!(
        Config::load_strict(&conflict_config)
            .unwrap()
            .preferences
            .default_profile,
        "cabinet"
    );
    assert!(fs::read_to_string(target_data.join("feed/state.json"))
        .unwrap()
        .contains("policy_accepted"));
    assert_eq!(fs::read(&local_info).unwrap(), b"LOCAL_INFO_SENTINEL");

    // Invalid conflict flag and unsafe archive member rejection.
    let bad_flag = env
        .command()
        .args(["restore"])
        .arg(&backup)
        .args(["--conflict", "nonsense"])
        .output()
        .unwrap();
    assert!(!bad_flag.status.success());
    let traversal = write_raw_tar_gz(&[("../escape".to_string(), b"x".to_vec(), b'0')]).unwrap();
    let traversal_path = env.dir.path().join("traversal.tar.gz");
    fs::write(&traversal_path, traversal).unwrap();
    let rejected = env
        .command()
        .args(["restore"])
        .arg(&traversal_path)
        .arg("--config")
        .arg(env.dir.path().join("bad/target.toml"))
        .arg("--data-dir")
        .arg(env.dir.path().join("bad/data"))
        .arg("--json")
        .output()
        .unwrap();
    assert!(!rejected.status.success());
    let rejected_json = parse_json(&rejected);
    assert_eq!(rejected_json["ok"], false);
    assert_eq!(rejected_json["error"]["kind"], "archive");
    assert!(!env.dir.path().join("bad/target.toml").exists());

    // Human output.
    let human_out = env.dir.path().join("human.tar.gz");
    let backup_human = env
        .command()
        .args(["backup", "--output"])
        .arg(&human_out)
        .output()
        .unwrap();
    assert!(backup_human.status.success());
    assert!(stdout_text(&backup_human).contains("backup created:"));
    let restore_human = env
        .command()
        .args(["restore"])
        .arg(&human_out)
        .arg("--config")
        .arg(env.dir.path().join("human/config.toml"))
        .arg("--data-dir")
        .arg(env.dir.path().join("human/data"))
        .output()
        .unwrap();
    assert!(
        restore_human.status.success(),
        "stderr: {}",
        stderr_text(&restore_human)
    );
    assert!(stdout_text(&restore_human).contains("backup restored:"));
}

#[test]
fn repair_is_idempotent_and_reports_remaining_issues() {
    let env = TestEnv::new();
    let config_path = env.config_path();
    let config = Config::example();
    ConfigStore::save_atomic(&config_path, &config).unwrap();
    // Create a valid snapshot and then corrupt the active config.
    ConfigStore::save_atomic(&config_path, &config).unwrap();
    fs::write(&config_path, b"schema = 1\n[profiles.corrupt\n").unwrap();
    let staging = env.data_dir().join("feed/staging/stale");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("junk.vpx"), b"junk").unwrap();
    fs::create_dir_all(env.data_dir().join("runtimes")).unwrap();
    fs::write(
        env.data_dir().join("runtimes/.state.json"),
        br#"{"active":"vpx-missing","previous":null}"#,
    )
    .unwrap();

    let first = env.command().args(["repair", "--json"]).output().unwrap();
    assert!(first.status.success(), "stderr: {}", stderr_text(&first));
    let first_json = parse_json(&first);
    assert_eq!(first_json["changed"], true);
    assert_eq!(first_json["config_recovered"], true);
    assert_eq!(first_json["config_valid"], true);
    assert_eq!(first_json["feed_staging_cleaned"], 1);
    let action_kinds: Vec<&str> = first_json["actions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|action| action["kind"].as_str())
        .collect();
    assert!(action_kinds.contains(&"config_recovered_from_backup"));
    assert!(action_kinds.contains(&"cleaned_stale_feed_staging"));
    assert!(first_json["remaining_issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["code"] == "runtime_active_missing"));
    assert!(!staging.exists());
    assert!(Config::load_strict(&config_path).is_ok());

    let second = env.command().args(["repair", "--json"]).output().unwrap();
    assert!(second.status.success());
    let second_json = parse_json(&second);
    assert_eq!(second_json["changed"], false);
    assert_eq!(second_json["actions"], json!([]));
    assert_eq!(second_json["config_recovered"], false);
    assert_eq!(second_json["feed_staging_cleaned"], 0);
    assert!(second_json["remaining_issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["code"] == "runtime_active_missing"));

    // Unrecoverable invalid config and missing config are reported clearly.
    let bad_env = TestEnv::new();
    let bad_path = bad_env.write_config_raw("broken [[[");
    let bad = bad_env
        .command()
        .args(["repair", "--json"])
        .output()
        .unwrap();
    assert!(bad.status.success());
    let bad_json = parse_json(&bad);
    assert_eq!(bad_json["changed"], false);
    assert_eq!(bad_json["config_valid"], false);
    assert!(bad_json["remaining_issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["code"] == "config_invalid"));
    assert!(!fs::read_to_string(&bad_path).unwrap().is_empty());

    let missing_env = TestEnv::new();
    let missing = missing_env
        .command()
        .args(["repair", "--json"])
        .output()
        .unwrap();
    assert!(missing.status.success());
    assert!(parse_json(&missing)["remaining_issues"]
        .as_array()
        .unwrap()
        .iter()
        .any(|issue| issue["code"] == "config_missing"));

    let human = env.command().args(["repair"]).output().unwrap();
    assert!(human.status.success());
    assert!(stdout_text(&human).contains("repair changed: false"));
}

#[test]
fn host_plan_is_read_only_and_steam_shortcut_is_non_destructive() {
    let env = TestEnv::new();
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.input.controller_profile = "pinscape-pico-opd".to_string();
    profile.dof.enabled = true;
    env.write_config(&config);

    let plan = env
        .command()
        .env("XDG_SESSION_TYPE", "x11")
        .env("DISPLAY", ":99")
        .args(["host-plan", "--json"])
        .output()
        .unwrap();
    assert!(plan.status.success(), "stderr: {}", stderr_text(&plan));
    let plan_json = parse_json(&plan);
    assert_eq!(plan_json["read_only"], true);
    assert_eq!(plan_json["applied_changes"], json!([]));
    assert_eq!(plan_json["profile"], "cabinet");
    assert_eq!(plan_json["session"], "x11");
    assert_eq!(plan_json["controller_profile"], "pinscape-pico-opd");
    let actions = plan_json["actions"].as_array().unwrap();
    let udev = actions
        .iter()
        .find(|action| action["id"] == "udev-pinscape-pico")
        .unwrap();
    assert_eq!(udev["requires_root"], true);
    assert_eq!(
        udev["target_path"],
        "/etc/udev/rules.d/70-plin-pinscape-pico.rules"
    );
    let udev_content = udev["content"].as_str().unwrap();
    assert!(udev_content.contains("TAG+=\"uaccess\""));
    assert!(udev_content.contains("ACTION!=\"remove\""));
    assert!(!udev_content.contains("0666"));
    assert!(!udev_content.contains("MODE="));
    assert!(!udev_content.to_lowercase().contains("chmod"));
    let unit = actions
        .iter()
        .find(|action| action["id"] == "systemd-user-unit")
        .unwrap();
    assert_eq!(unit["requires_root"], false);
    assert!(unit["target_path"]
        .as_str()
        .unwrap()
        .ends_with("/systemd/user/plind.service"));
    assert!(unit["content"]
        .as_str()
        .unwrap()
        .contains("ExecStart=plind"));
    let kiosk = actions
        .iter()
        .find(|action| action["id"] == "kiosk-autostart")
        .unwrap();
    assert!(kiosk["target_path"]
        .as_str()
        .unwrap()
        .ends_with("/autostart/plin-daemon.desktop"));
    let kiosk_content = kiosk["content"].as_str().unwrap();
    assert!(kiosk_content.contains("Exec=plind --listen-port 0"));
    assert!(!kiosk_content.contains("--interactive"));
    assert!(actions
        .iter()
        .any(|action| action["id"] == "display-x11-layout"));
    assert!(actions.iter().all(|action| action["applied"] == false));
    // Read-only: no target paths or data host plan dirs were created.
    assert!(!env.config_home.join("systemd/user/plind.service").exists());
    assert!(!env
        .config_home
        .join("autostart/plin-daemon.desktop")
        .exists());
    assert!(!env.data_dir().join("host").exists());
    assert!(!Path::new("/etc/udev/rules.d/70-plin-pinscape-pico.rules").exists());

    // Headless host-plan falls back to X11 and stays read-only.
    let headless = env
        .command()
        .args(["host-plan", "--json"])
        .output()
        .unwrap();
    assert!(headless.status.success());
    let headless_json = parse_json(&headless);
    assert_eq!(headless_json["session"], "x11");
    assert_eq!(headless_json["session_fallback"], true);

    // Detected unsupported sessions (for example GNOME Wayland) must fail
    // instead of being mislabeled as X11.
    let gnome_wayland = env
        .command()
        .env("XDG_SESSION_TYPE", "wayland")
        .env("WAYLAND_DISPLAY", "wayland-0")
        .env("XDG_CURRENT_DESKTOP", "GNOME")
        .args(["host-plan", "--json"])
        .output()
        .unwrap();
    assert!(!gnome_wayland.status.success());
    let gnome_json = parse_json(&gnome_wayland);
    assert_eq!(gnome_json["ok"], false);
    assert_eq!(gnome_json["error"]["kind"], "unsupported_session");
    assert!(gnome_json["error"]["message"]
        .as_str()
        .unwrap()
        .contains("unsupported"));

    let missing = env
        .command()
        .args(["host-plan", "--profile", "nope", "--json"])
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert_eq!(parse_json(&missing)["error"]["kind"], "unknown_profile");
    let human = env
        .command()
        .args(["host-plan"])
        .env("XDG_SESSION_TYPE", "x11")
        .env("DISPLAY", ":99")
        .output()
        .unwrap();
    assert!(human.status.success());
    assert!(stdout_text(&human).contains("host plan (read-only)"));
    assert!(stdout_text(&human).contains("/etc/udev/rules.d/70-plin-pinscape-pico.rules"));

    // Steam shortcut helper writes files only under output-dir.
    let shortcut_dir = env.dir.path().join("shortcut-output");
    let shortcut = env
        .command()
        .args(["steam-shortcut", "--output-dir"])
        .arg(&shortcut_dir)
        .arg("--json")
        .output()
        .unwrap();
    assert!(
        shortcut.status.success(),
        "stderr: {}",
        stderr_text(&shortcut)
    );
    let shortcut_json = parse_json(&shortcut);
    assert_eq!(shortcut_json["steam_vdf_modified"], false);
    assert_eq!(shortcut_json["root_required"], false);
    let desktop = PathBuf::from(shortcut_json["desktop_file"].as_str().unwrap());
    let readme = PathBuf::from(shortcut_json["readme_file"].as_str().unwrap());
    assert!(desktop.starts_with(&shortcut_dir));
    assert!(readme.starts_with(&shortcut_dir));
    let desktop_text = fs::read_to_string(&desktop).unwrap();
    assert!(desktop_text.contains("[Desktop Entry]"));
    assert!(desktop_text.contains("Exec=plin"));
    let readme_text = fs::read_to_string(&readme).unwrap();
    assert!(readme_text.contains("Add a Non-Steam Game"));
    assert!(readme_text.contains("shortcuts.vdf"));
    assert!(!shortcut_dir.join("shortcuts.vdf").exists());

    let default_dir_shortcut = env.command().args(["steam-shortcut"]).output().unwrap();
    assert!(default_dir_shortcut.status.success());
    assert!(stdout_text(&default_dir_shortcut).contains("steam_vdf_modified: false"));
    assert!(env.data_dir().join("steam-shortcut/plin.desktop").is_file());
    assert!(env.data_dir().join("steam-shortcut/README.md").is_file());
}
