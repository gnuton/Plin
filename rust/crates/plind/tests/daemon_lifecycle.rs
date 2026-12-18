mod support;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use plin_config::Config;
use serde_json::{json, Value};

use support::*;

struct DaemonChild {
    child: Option<Child>,
    pid: u32,
}

impl DaemonChild {
    fn new(child: Child) -> Self {
        let pid = child.id();
        Self {
            child: Some(child),
            pid,
        }
    }

    fn wait_exit(&mut self, timeout: Duration) -> Option<std::process::ExitStatus> {
        let deadline = Instant::now() + timeout;
        loop {
            let child = self.child.as_mut()?;
            if let Some(status) = child.try_wait().expect("try_wait") {
                self.child = None;
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for DaemonChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn send_signal(pid: u32, signal: &str) -> bool {
    Command::new("kill")
        .args([signal, &pid.to_string()])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn kill_if_alive(pid: u32, signal: &str) {
    let _ = Command::new("kill")
        .args([signal, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn write_example_config(path: &Path) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, Config::example().to_toml_string().unwrap()).unwrap();
}

#[test]
fn binary_version_and_non_loopback_refusal() {
    let output = Command::new(env!("CARGO_BIN_EXE_plind"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "plind 0.1.0-alpha.1"
    );

    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("run");
    fs::create_dir_all(&runtime).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_plind"))
        .env_clear()
        .env("HOME", dir.path().join("home"))
        .env("XDG_RUNTIME_DIR", &runtime)
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .args(["--listen-addr", "0.0.0.0", "--listen-port", "0"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("loopback"), "{stderr}");
    assert!(!runtime.join("plin/plind.json").exists());
}

#[test]
fn binary_lifecycle_auth_launch_second_instance_and_sigterm_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let config_home = dir.path().join("config");
    let data_home = dir.path().join("data");
    let runtime = dir.path().join("run");
    let config_path = config_home.join("plin/config.toml");
    write_example_config(&config_path);
    let table_path = dir.path().join("table.vpx");
    fs::write(&table_path, b"synthetic table").unwrap();
    let fake_log = dir.path().join("fake.json");
    let stdout_path = dir.path().join("plind.stdout");
    let stderr_path = dir.path().join("plind.stderr");
    let web_dir = dir.path().join("web");
    fs::create_dir_all(web_dir.join("assets")).unwrap();
    fs::write(
        web_dir.join("index.html"),
        format!(
            "<!doctype html><html><head>{}<script type=\"module\" src=\"/assets/index-abc12345.js\"></script></head><body><div id=\"app\"></div></body></html>",
            plind::SESSION_PLACEHOLDER
        ),
    )
    .unwrap();
    fs::write(
        web_dir.join("assets/index-abc12345.js"),
        b"document.getElementById('app').textContent='ok';",
    )
    .unwrap();
    let repo = repo_root();

    let stdout_file = File::create(&stdout_path).unwrap();
    let stderr_file = File::create(&stderr_path).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_plind"))
        .env_clear()
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
        )
        .env("FAKE_VPX_MODE", "normal")
        .env("FAKE_VPX_LOG", &fake_log)
        .args(["--grace-ms", "150", "--web-dir"])
        .arg(&web_dir)
        .arg("--keys-dir")
        .arg(repo.join("feed/fixtures/keys"))
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .unwrap();
    let mut daemon = DaemonChild::new(child);
    let state_path = runtime.join("plin/plind.json");
    assert!(
        wait_until(Duration::from_secs(10), || state_path.is_file()),
        "state file was not published"
    );
    let state_meta = fs::symlink_metadata(&state_path).unwrap();
    assert_eq!(state_meta.permissions().mode() & 0o777, 0o600);
    let socket_path = runtime.join("plin/plind.sock");
    assert_eq!(
        fs::symlink_metadata(&socket_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(runtime.join("plin"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let state: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    assert_eq!(state["pid"], daemon.pid);
    assert!(state["http_port"].as_u64().unwrap() > 0);
    assert_eq!(
        state["unix_socket"].as_str().unwrap(),
        socket_path.to_string_lossy()
    );
    assert_eq!(state["token"].as_str().unwrap().len(), 64);
    assert!(state["token"]
        .as_str()
        .unwrap()
        .chars()
        .all(|character| character.is_ascii_hexdigit()));
    assert!(state["started_at"].is_string());
    let token = state["token"].as_str().unwrap().to_string();
    let port = state["http_port"].as_u64().unwrap() as u16;

    // stdout/stderr do not leak the token.
    let stdout_text = fs::read_to_string(&stdout_path).unwrap();
    let stderr_text = fs::read_to_string(&stderr_path).unwrap();
    assert!(stdout_text.contains("http: http://127.0.0.1:"));
    assert!(stdout_text.contains("unix_socket:"));
    assert!(!stdout_text.contains(&token), "stdout leaked token");
    assert!(!stderr_text.contains(&token), "stderr leaked token");

    let health = tcp_request(
        port,
        "GET",
        "/api/v1/health",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(health.status, 200);
    let auth_value = format!("Bearer {token}");
    let status = tcp_request(
        port,
        "GET",
        "/api/v1/status",
        RequestOptions {
            host: None,
            headers: vec![("Authorization", &auth_value)],
        },
        b"",
    );
    assert_eq!(status.status, 200);
    let status_json = status.json();
    assert_eq!(status_json["config"]["valid"], true);
    assert_eq!(status_json["web_ui"]["enabled"], true);
    assert_eq!(
        status_json["session"]["unix_socket"].as_str().unwrap(),
        socket_path.to_string_lossy()
    );
    assert!(!status.text().contains(&token));

    // The built web UI is served same-origin with the per-session token
    // injected into the index placeholder only.
    let root = tcp_request(port, "GET", "/", RequestOptions::default(), b"");
    assert_eq!(root.status, 200, "{}", root.text());
    assert_eq!(
        root.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(root.header("cache-control"), Some("no-store"));
    assert_eq!(root.header("x-frame-options"), Some("DENY"));
    assert_eq!(root.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(root.header("x-content-type-options"), Some("nosniff"));
    let csp = root.header("content-security-policy").unwrap();
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("frame-ancestors 'none'"));
    assert!(!csp.contains("unsafe-inline"));
    assert!(!csp.contains("unsafe-eval"));
    assert!(root
        .text()
        .contains(&format!(r#"<meta name="plin-session" content="{token}">"#)));
    assert!(!root.text().contains("__PLIN_TOKEN__"));
    assert!(root.header("access-control-allow-origin").is_none());
    let asset = tcp_request(
        port,
        "GET",
        "/assets/index-abc12345.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(asset.status, 200);
    assert_eq!(
        asset.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(
        asset.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    assert_eq!(asset.header("x-content-type-options"), Some("nosniff"));
    assert!(!asset.text().contains(&token));
    let missing = tcp_request(
        port,
        "GET",
        "/assets/missing-abc12345.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(missing.status, 404);
    assert!(!missing.text().contains(&token));
    // Static UI routes reject non-GET/HEAD and foreign origins.
    let post_root = tcp_request(port, "POST", "/", RequestOptions::default(), b"");
    assert_eq!(post_root.status, 405);
    assert_eq!(post_root.header("allow"), Some("GET, HEAD"));
    let foreign_origin = tcp_request(
        port,
        "GET",
        "/",
        RequestOptions {
            host: None,
            headers: vec![("Origin", "http://evil.example")],
        },
        b"",
    );
    assert_eq!(foreign_origin.status, 403);
    let bad_host = tcp_request(
        port,
        "GET",
        "/",
        RequestOptions {
            host: Some("evil.example"),
            headers: Vec::new(),
        },
        b"",
    );
    assert_eq!(bad_host.status, 403);
    assert!(!bad_host.text().contains(&token));

    // Unix socket serves the same API.
    let unix_status = unix_request(
        &socket_path,
        "GET",
        "/api/v1/status",
        RequestOptions {
            host: None,
            headers: vec![("Authorization", &auth_value)],
        },
        b"",
    );
    assert_eq!(unix_status.status, 200);
    let unix_noauth = unix_request(
        &socket_path,
        "GET",
        "/api/v1/status",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(unix_noauth.status, 401);

    // Feed validate uses configured test-only keys directory over the API.
    let feed_validate_body = serde_json::to_vec(&json!({
        "manifest_path": repo.join("feed/fixtures/valid-feed.json"),
    }))
    .unwrap();
    let feed_validate = tcp_request(
        port,
        "POST",
        "/api/v1/feed/validate",
        RequestOptions {
            host: None,
            headers: vec![
                ("Authorization", &auth_value),
                ("Content-Type", "application/json"),
                ("X-Plin-CSRF", "1"),
            ],
        },
        &feed_validate_body,
    );
    assert_eq!(feed_validate.status, 200, "{}", feed_validate.text());
    assert_eq!(feed_validate.json()["valid"], true);
    assert_eq!(feed_validate.json()["feed_id"], "test.open-tables");

    // Headless environment: launch succeeds using the explicit X11 fallback.
    let launch_body = serde_json::to_vec(&json!({
        "table_path": table_path,
        "table_id": "vps:1",
        "vpx_bin": fixture_vpx(),
    }))
    .unwrap();
    let launch = tcp_request(
        port,
        "POST",
        "/api/v1/launch",
        RequestOptions {
            host: None,
            headers: vec![
                ("Authorization", &auth_value),
                ("Content-Type", "application/json"),
                ("X-Plin-CSRF", "1"),
            ],
        },
        &launch_body,
    );
    assert_eq!(launch.status, 202, "{}", launch.text());
    let launch_id = launch.json()["launch_id"].as_str().unwrap().to_string();
    let mut report = Value::Null;
    assert!(
        wait_until(Duration::from_secs(10), || {
            let response = tcp_request(
                port,
                "GET",
                &format!("/api/v1/launch/{launch_id}"),
                RequestOptions {
                    host: None,
                    headers: vec![("Authorization", &auth_value)],
                },
                b"",
            );
            if response.status != 200 {
                return false;
            }
            let value = response.json();
            let terminal = matches!(
                value["state"].as_str().unwrap_or(""),
                "RETURN" | "FAILED" | "CANCELLED" | "TIMED_OUT"
            );
            report = value;
            terminal
        }),
        "daemon binary launch did not finish: {report}"
    );
    assert_eq!(report["state"], "RETURN", "{report}");
    assert_eq!(report["success"], true);
    assert_eq!(report["session"], "x11");
    assert_eq!(report["session_fallback"], true);
    let generated = PathBuf::from(report["generated_dir"].as_str().unwrap());
    assert!(generated.join("runtime.ini").is_file());
    assert!(generated.join("x11-layout.sh").is_file());
    let fake: Value = serde_json::from_slice(&fs::read(&fake_log).unwrap()).unwrap();
    assert_eq!(fake["env"]["PLIN_TABLE_ID"], "vps:1");

    // Second instances sharing runtime or data dirs are refused without
    // clobbering the running daemon's state file.
    for (case_name, runtime_override) in [
        ("same-runtime", runtime.clone()),
        ("same-data", dir.path().join("run-other")),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_plind"))
            .env_clear()
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &config_home)
            .env("XDG_DATA_HOME", &data_home)
            .env("XDG_RUNTIME_DIR", &runtime_override)
            .env(
                "PATH",
                std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
            )
            .output()
            .unwrap();
        assert!(!output.status.success(), "{case_name} should fail");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("already running"), "{case_name}: {stderr}");
        let state_after: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
        assert_eq!(state_after["pid"], daemon.pid);
        assert_eq!(state_after["token"], token);
        let health_after = tcp_request(
            port,
            "GET",
            "/api/v1/health",
            RequestOptions::default(),
            b"",
        );
        assert_eq!(health_after.status, 200);
    }

    // Graceful SIGTERM cleans socket/state and releases locks; token never in logs.
    let log_text = fs::read_to_string(data_home.join("plin/logs/plind.log")).unwrap_or_default();
    assert!(!log_text.contains(&token), "daemon log leaked token");
    assert!(send_signal(daemon.pid, "-TERM"));
    let status = daemon
        .wait_exit(Duration::from_secs(8))
        .expect("daemon did not shut down after SIGTERM");
    assert!(status.success(), "shutdown exit status: {status:?}");
    assert!(!state_path.exists());
    assert!(!socket_path.exists());
    assert!(runtime.join("plin/plind.lock").exists());
    let stdout_after = fs::read_to_string(&stdout_path).unwrap();
    let stderr_after = fs::read_to_string(&stderr_path).unwrap();
    assert!(!stdout_after.contains(&token));
    assert!(!stderr_after.contains(&token));
    let log_text = fs::read_to_string(data_home.join("plin/logs/plind.log")).unwrap_or_default();
    assert!(!log_text.contains(&token));
    kill_if_alive(daemon.pid, "-KILL");

    // Restart on the same dirs gets a fresh token; old token no longer works.
    let stdout_file2 = File::create(&stdout_path).unwrap();
    let stderr_file2 = File::create(&stderr_path).unwrap();
    let child2 = Command::new(env!("CARGO_BIN_EXE_plind"))
        .env_clear()
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", &config_home)
        .env("XDG_DATA_HOME", &data_home)
        .env("XDG_RUNTIME_DIR", &runtime)
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
        )
        .stdout(Stdio::from(stdout_file2))
        .stderr(Stdio::from(stderr_file2))
        .spawn()
        .unwrap();
    let mut daemon2 = DaemonChild::new(child2);
    assert!(wait_until(Duration::from_secs(10), || state_path.is_file()));
    let state2: Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    let token2 = state2["token"].as_str().unwrap().to_string();
    let port2 = state2["http_port"].as_u64().unwrap() as u16;
    assert_ne!(token2, token);
    // Persisted launch history is reloaded on daemon restart.
    let auth2 = format!("Bearer {token2}");
    let launch_list = tcp_request(
        port2,
        "GET",
        "/api/v1/launch",
        RequestOptions {
            host: None,
            headers: vec![("Authorization", &auth2)],
        },
        b"",
    );
    assert_eq!(launch_list.status, 200);
    assert!(launch_list.json()["history"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["launch_id"] == launch_id));
    let stale = tcp_request(
        port2,
        "GET",
        "/api/v1/status",
        RequestOptions {
            host: None,
            headers: vec![("Authorization", &auth_value)],
        },
        b"",
    );
    assert_eq!(stale.status, 401);
    assert!(send_signal(daemon2.pid, "-INT"));
    assert!(daemon2.wait_exit(Duration::from_secs(8)).is_some());
    assert!(!state_path.exists());
    assert!(!socket_path.exists());
}

#[test]
fn binary_runtime_dir_flag_sets_runtime_directory_directly() {
    let dir = tempfile::tempdir().unwrap();
    let runtime_dir = dir.path().join("explicit-runtime");
    let stdout_path = dir.path().join("out");
    let stderr_path = dir.path().join("err");
    let stdout_file = File::create(&stdout_path).unwrap();
    let stderr_file = File::create(&stderr_path).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_plind"))
        .env_clear()
        .env("HOME", dir.path().join("home"))
        .env("XDG_DATA_HOME", dir.path().join("data"))
        .env("XDG_CONFIG_HOME", dir.path().join("config"))
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
        )
        .arg("--runtime-dir")
        .arg(&runtime_dir)
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file))
        .spawn()
        .unwrap();
    let mut daemon = DaemonChild::new(child);
    let state_path = runtime_dir.join("plind.json");
    let socket_path = runtime_dir.join("plind.sock");
    assert!(
        wait_until(Duration::from_secs(10), || state_path.is_file()),
        "state file not created under explicit runtime dir"
    );
    assert!(socket_path.exists());
    assert_eq!(
        fs::symlink_metadata(&runtime_dir)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    assert_eq!(
        fs::symlink_metadata(&state_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert!(send_signal(daemon.pid, "-TERM"));
    assert!(daemon
        .wait_exit(Duration::from_secs(8))
        .is_some_and(|status| status.success()));
    assert!(!state_path.exists());
    assert!(!socket_path.exists());
}

#[test]
fn host_plan_autostart_uses_implemented_plind_command_and_help_flags() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    fs::write(&config_path, Config::example().to_toml_string().unwrap()).unwrap();
    let report = plind::build_host_plan(
        &config_path,
        Some("cabinet"),
        Some(plin_display::SessionKind::X11),
    )
    .unwrap();
    let autostart = report
        .actions
        .iter()
        .find(|action| action.id == "kiosk-autostart")
        .unwrap();
    assert!(!autostart.content.contains("--interactive"));
    let exec_line = autostart
        .content
        .lines()
        .find(|line| line.starts_with("Exec="))
        .expect("autostart Exec line");
    let tokens: Vec<&str> = exec_line["Exec=".len()..].split_whitespace().collect();
    assert_eq!(tokens.first().copied(), Some("plind"));
    assert!(tokens.contains(&"--listen-port"));
    let help = Command::new(env!("CARGO_BIN_EXE_plind"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    let help_text = String::from_utf8_lossy(&help.stdout);
    for token in tokens.iter().skip(1).filter(|token| token.starts_with('-')) {
        assert!(
            help_text.contains(token),
            "autostart flag {token} is not present in plind --help: {help_text}"
        );
    }
}
