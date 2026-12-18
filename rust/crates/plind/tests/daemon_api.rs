mod support;

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::net::IpAddr;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use flate2::read::GzDecoder;
use plin_config::Config;
use plind::archive::{read_tar_gz, ArchiveLimits};
use plind::{Daemon, DaemonOptions, RestoreConflictMode, LAUNCH_SCHEMA};
use serde_json::{json, Value};

use support::*;

fn auth(token: &str) -> String {
    format!("Bearer {token}")
}

fn get_with_host(port: u16, path: &str, host: &str) -> TestResponse {
    tcp_request(
        port,
        "GET",
        path,
        RequestOptions {
            host: Some(host),
            headers: Vec::new(),
        },
        b"",
    )
}

fn get_with_headers(port: u16, path: &str, headers: &[(&str, &str)]) -> TestResponse {
    tcp_request(
        port,
        "GET",
        path,
        RequestOptions {
            host: None,
            headers: headers.to_vec(),
        },
        b"",
    )
}

fn post_with_headers(port: u16, path: &str, headers: &[(&str, &str)], body: &[u8]) -> TestResponse {
    tcp_request(
        port,
        "POST",
        path,
        RequestOptions {
            host: None,
            headers: headers.to_vec(),
        },
        body,
    )
}

fn post_json_raw(daemon: &TestDaemon, path: &str, body: &Value) -> TestResponse {
    let bytes = serde_json::to_vec(body).unwrap();
    let auth_value = auth(&daemon.token);
    post_with_headers(
        daemon.port,
        path,
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
        ],
        &bytes,
    )
}

fn wait_for_terminal(daemon: &TestDaemon, launch_id: &str, timeout: Duration) -> Value {
    let path = format!("/api/v1/launch/{launch_id}");
    let mut last = Value::Null;
    let found = wait_until(timeout, || {
        let response = daemon.get(&path);
        if response.status != 200 {
            return false;
        }
        let value = response.json();
        let terminal = matches!(
            value["state"].as_str().unwrap_or(""),
            "RETURN" | "FAILED" | "CANCELLED" | "TIMED_OUT"
        );
        last = value;
        terminal
    });
    assert!(found, "launch did not reach terminal state; last: {last}");
    last
}

fn wait_for_state(
    daemon: &TestDaemon,
    launch_id: &str,
    expected: &str,
    timeout: Duration,
) -> Value {
    let path = format!("/api/v1/launch/{launch_id}");
    let mut last = Value::Null;
    let found = wait_until(timeout, || {
        let response = daemon.get(&path);
        if response.status != 200 {
            return false;
        }
        let value = response.json();
        last = value.clone();
        value["state"].as_str() == Some(expected)
    });
    assert!(found, "launch never entered {expected}; last: {last}");
    last
}

#[test]
fn auth_host_origin_guards_and_profiles_status() {
    let daemon = TestDaemon::start(|options| {
        options.session = Some(plin_display::SessionKind::X11);
    });

    // Health is liveness-only and unauthenticated, but still loopback-host guarded.
    let health = tcp_request(
        daemon.port,
        "GET",
        "/api/v1/health",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(health.status, 200);
    assert_eq!(health.json(), json!({"status": "ok"}));
    assert!(health.header("access-control-allow-origin").is_none());

    // Every other /api/v1/* route requires the per-session bearer token.
    let missing = tcp_request(
        daemon.port,
        "GET",
        "/api/v1/status",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(missing.status, 401);
    assert_eq!(missing.json()["error"]["code"], "unauthorized");
    assert!(!missing.text().contains(&daemon.token));

    let wrong = get_with_headers(
        daemon.port,
        "/api/v1/status",
        &[("Authorization", "Bearer not-the-token")],
    );
    assert_eq!(wrong.status, 401);
    assert_eq!(wrong.json()["error"]["code"], "unauthorized");

    let unknown_without_auth = tcp_request(
        daemon.port,
        "GET",
        "/api/v1/does-not-exist",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(unknown_without_auth.status, 401);

    let status = daemon.get("/api/v1/status");
    assert_eq!(status.status, 200, "{}", status.text());
    assert!(status.header("access-control-allow-origin").is_none());
    let status_json = status.json();
    assert_eq!(status_json["version"], "0.1.0-alpha.1");
    assert_eq!(status_json["pid"], std::process::id());
    assert!(status_json["uptime_seconds"].is_u64());
    assert_eq!(status_json["config"]["valid"], true);
    assert_eq!(status_json["config"]["default_profile"], "cabinet");
    assert_eq!(
        status_json["config"]["path"].as_str().unwrap(),
        daemon.config_path.to_string_lossy()
    );
    assert_eq!(status_json["profiles"][0]["name"], "cabinet");
    assert_eq!(status_json["profiles"][0]["default"], true);
    assert_eq!(
        status_json["session"]["unix_socket"].as_str().unwrap(),
        daemon.socket().to_string_lossy()
    );
    assert_eq!(status_json["session"]["http_port"], daemon.port);
    assert_eq!(status_json["session"]["auth"], "bearer");
    assert_eq!(
        status_json["runtime"]["configured_id"],
        "vpx-10.9.0-7328-plin.1"
    );
    assert_eq!(status_json["feed"]["enabled"], false);
    assert!(status_json["launch"]["active"].is_null());
    let status_text = status.text();
    assert!(!status_text.contains(&daemon.token), "status leaked token");
    assert!(!status_text.contains("token"), "status leaked token field");
    assert!(status_json["session"].get("token").is_none());

    let profiles = daemon.get("/api/v1/profiles");
    assert_eq!(profiles.status, 200);
    let profiles_json = profiles.json();
    assert_eq!(profiles_json["valid"], true);
    assert_eq!(profiles_json["default_profile"], "cabinet");
    let profile = &profiles_json["profiles"][0];
    assert_eq!(profile["name"], "cabinet");
    assert_eq!(profile["default"], true);
    assert_eq!(profile["match_displays_count"], 3);
    assert_eq!(profile["display_count"], 3);
    let displays = profile["displays"].as_array().unwrap();
    let roles: Vec<&str> = displays
        .iter()
        .map(|display| display["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, vec!["playfield", "backglass", "dmd"]);
    assert_eq!(displays[0]["connector_hint"], "DP-1");
    assert_eq!(displays[1]["connector_hint"], "HDMI-A-1");
    assert_eq!(displays[2]["connector_hint"], "DP-2");
    assert_eq!(displays[0]["mode"]["width"], 1080);
    assert_eq!(profile["audio"]["playfield_mode"], "ssf");
    assert_eq!(profile["input"]["controller_profile"], "standard-gamepad");
    assert!(profile.get("token").is_none());
    assert!(!profiles.text().contains(&daemon.token));

    // Host header must be a loopback literal with matching port (if present).
    assert_eq!(
        get_with_host(daemon.port, "/api/v1/health", "evil.example").status,
        403
    );
    assert_eq!(
        get_with_host(daemon.port, "/api/v1/health", "evil.example").json()["error"]["code"],
        "forbidden_host"
    );
    assert_eq!(
        get_with_host(
            daemon.port,
            "/api/v1/health",
            &format!("127.0.0.1:{}", daemon.port + 1)
        )
        .status,
        403
    );
    assert_eq!(
        get_with_host(
            daemon.port,
            "/api/v1/health",
            &format!("127.0.0.1:{}", daemon.port)
        )
        .status,
        200
    );
    assert_eq!(
        get_with_host(
            daemon.port,
            "/api/v1/health",
            &format!("localhost:{}", daemon.port)
        )
        .status,
        200
    );
    assert_eq!(
        get_with_host(
            daemon.port,
            "/api/v1/health",
            &format!("[::1]:{}", daemon.port)
        )
        .status,
        200
    );

    // Origin, when present, must match a local daemon HTTP origin.
    let auth_value = auth(&daemon.token);
    assert_eq!(
        get_with_headers(
            daemon.port,
            "/api/v1/health",
            &[("Origin", "http://evil.example")]
        )
        .status,
        403
    );
    assert_eq!(
        get_with_headers(daemon.port, "/api/v1/health", &[("Origin", "null")]).status,
        403
    );
    let good_origin = format!("http://localhost:{}", daemon.port);
    let good_origin_resp = get_with_headers(
        daemon.port,
        "/api/v1/status",
        &[("Authorization", &auth_value), ("Origin", &good_origin)],
    );
    assert_eq!(good_origin_resp.status, 200);
    let good_ip_origin = format!("http://127.0.0.1:{}", daemon.port);
    assert_eq!(
        get_with_headers(
            daemon.port,
            "/api/v1/status",
            &[("Authorization", &auth_value), ("Origin", &good_ip_origin)]
        )
        .status,
        200
    );
    assert_eq!(
        get_with_headers(
            daemon.port,
            "/api/v1/status",
            &[
                ("Authorization", &auth_value),
                ("Origin", &format!("https://localhost:{}", daemon.port))
            ]
        )
        .status,
        403
    );

    // State-changing request guards: Content-Type, CSRF, Origin, unknown fields.
    let valid_body = serde_json::to_vec(&json!({
        "table_path": daemon.table_path,
        "table_id": "vps:1",
        "vpx_bin": fixture_vpx(),
    }))
    .unwrap();
    let missing_type = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[("Authorization", &auth_value), ("X-Plin-CSRF", "1")],
        &valid_body,
    );
    assert_eq!(missing_type.status, 415);
    assert_eq!(
        missing_type.json()["error"]["code"],
        "unsupported_media_type"
    );
    let text_type = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "text/plain"),
            ("X-Plin-CSRF", "1"),
        ],
        &valid_body,
    );
    assert_eq!(text_type.status, 415);
    let missing_csrf = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
        ],
        &valid_body,
    );
    assert_eq!(missing_csrf.status, 403);
    assert_eq!(missing_csrf.json()["error"]["code"], "csrf_required");
    let wrong_csrf = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "yes"),
        ],
        &valid_body,
    );
    assert_eq!(wrong_csrf.status, 403);
    let bad_origin = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
            ("Origin", "http://evil.example"),
        ],
        &valid_body,
    );
    assert_eq!(bad_origin.status, 403);
    assert_eq!(bad_origin.json()["error"]["code"], "forbidden_origin");

    let unknown_field = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "vpx_bin": fixture_vpx(),
            "unexpected": true
        }),
    );
    assert_eq!(unknown_field.status, 400);
    assert_eq!(unknown_field.json()["error"]["code"], "invalid_request");
    for bad_body in [
        json!({"table_path": daemon.table_path, "table_id": "bad id!"}),
        json!({"table_path": daemon.table_path, "timeout_ms": 0}),
        json!({"table_path": daemon.table_path, "render_rotation": 45}),
    ] {
        let response = post_json_raw(&daemon, "/api/v1/launch", &bad_body);
        assert_eq!(response.status, 400, "{}", response.text());
    }
    let malformed = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
        ],
        b"{not json",
    );
    assert_eq!(malformed.status, 400);
    let empty = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
        ],
        b"",
    );
    assert_eq!(empty.status, 400);

    // Body limit: 64 KiB for normal JSON endpoints; 1 MiB for diagnostics.
    let too_large = post_with_headers(
        daemon.port,
        "/api/v1/launch",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
            ("Content-Length", "70000"),
        ],
        b"",
    );
    assert_eq!(too_large.status, 413);
    assert_eq!(too_large.json()["error"]["code"], "payload_too_large");
    let diagnostic_body = vec![b' '; 70 * 1024];
    let diag_ok = post_with_headers(
        daemon.port,
        "/api/v1/diagnostics/export",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
        ],
        &diagnostic_body,
    );
    assert_eq!(diag_ok.status, 200, "{}", diag_ok.text());
    let diag_too_large = post_with_headers(
        daemon.port,
        "/api/v1/diagnostics/export",
        &[
            ("Authorization", &auth_value),
            ("Content-Type", "application/json"),
            ("X-Plin-CSRF", "1"),
            ("Content-Length", "2000000"),
        ],
        b"",
    );
    assert_eq!(diag_too_large.status, 413);

    // PUT/PATCH/DELETE are state-changing and require the same JSON+CSRF guard.
    for (method, path) in [
        ("PUT", "/api/v1/launch"),
        ("PATCH", "/api/v1/status"),
        ("DELETE", "/api/v1/launch"),
    ] {
        let response = tcp_request(
            daemon.port,
            method,
            path,
            RequestOptions {
                host: None,
                headers: vec![("Authorization", &auth_value)],
            },
            b"",
        );
        assert_eq!(response.status, 415, "{method} {path}");
        let response = tcp_request(
            daemon.port,
            method,
            path,
            RequestOptions {
                host: None,
                headers: vec![
                    ("Authorization", &auth_value),
                    ("Content-Type", "application/json"),
                    ("X-Plin-CSRF", "1"),
                ],
            },
            b"{}",
        );
        assert_eq!(response.status, 405, "{method} {path}");
    }

    let unknown_authed = daemon.get("/api/v1/does-not-exist");
    assert_eq!(unknown_authed.status, 404);
    assert_eq!(unknown_authed.json()["error"]["code"], "not_found");
    let options = tcp_request(
        daemon.port,
        "OPTIONS",
        "/api/v1/status",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(options.status, 405);
    assert!(options.header("access-control-allow-origin").is_none());

    // Unix socket serves the same API with the same auth/host checks.
    let socket = daemon.socket();
    let metadata = fs::symlink_metadata(&socket).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    assert_eq!(
        fs::metadata(daemon.runtime_dir.join("plin"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let state_metadata = fs::symlink_metadata(daemon.runtime_dir.join("plin/plind.json")).unwrap();
    assert_eq!(state_metadata.permissions().mode() & 0o777, 0o600);
    let unix_health = unix_request(
        &socket,
        "GET",
        "/api/v1/health",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(unix_health.status, 200);
    let unix_status = unix_request(
        &socket,
        "GET",
        "/api/v1/status",
        RequestOptions {
            host: None,
            headers: vec![("Authorization", &auth_value)],
        },
        b"",
    );
    assert_eq!(unix_status.status, 200);
    let unix_no_auth = unix_request(
        &socket,
        "GET",
        "/api/v1/status",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(unix_no_auth.status, 401);
    let unix_bad_host = unix_request(
        &socket,
        "GET",
        "/api/v1/health",
        RequestOptions {
            host: Some("evil.example"),
            headers: Vec::new(),
        },
        b"",
    );
    assert_eq!(unix_bad_host.status, 403);

    let diagnostics = daemon.get("/api/v1/diagnostics");
    assert_eq!(diagnostics.status, 200);
    let diag_json = diagnostics.json();
    assert_eq!(diag_json["config_valid"], true);
    assert_eq!(diag_json["redaction"], true);
    assert!(!diagnostics.text().contains(&daemon.token));
}

#[test]
fn launch_success_artifacts_history_and_sse_events() {
    let log_dir = tempfile::tempdir().unwrap();
    let fake_log = log_dir.path().join("fake.json");
    let wrapper = write_wrapper(
        log_dir.path(),
        "vpx-normal.sh",
        &[
            ("FAKE_VPX_LOG", fake_log.to_string_lossy().to_string()),
            ("FAKE_VPX_MODE", "normal".to_string()),
        ],
        &fixture_vpx(),
    );
    let daemon = TestDaemon::start(|options| {
        options.session = Some(plin_display::SessionKind::X11);
        options.grace_period = Duration::from_millis(150);
    });
    // Sentinel `.info` files must never be touched by launch.
    let info_sentinel = daemon.dir.path().join("table.info");
    fs::write(&info_sentinel, b"info-sentinel-unchanged").unwrap();
    let dot_info_sentinel = daemon.dir.path().join(".info");
    fs::write(&dot_info_sentinel, b"dot-info-sentinel").unwrap();

    let mut sse = SseStream::connect(daemon.port, Some(&daemon.token), None, None);
    assert_eq!(sse.status, 200);
    assert_eq!(
        sse.headers.get("content-type").map(String::as_str),
        Some("text/event-stream")
    );
    let hello = sse.next_event().expect("hello event");
    assert_eq!(hello.id, 0);
    assert_eq!(hello.event, "hello");
    assert_eq!(hello.data["type"], "hello");
    assert_eq!(hello.data["data"]["plin_version"], "0.1.0-alpha.1");
    assert!(!hello.data.to_string().contains(&daemon.token));

    let request = json!({
        "table_path": daemon.table_path,
        "table_id": "vps:1",
        "profile": "cabinet",
        "vpx_bin": wrapper,
    });
    let response = post_json_raw(&daemon, "/api/v1/launch", &request);
    assert_eq!(response.status, 202, "{}", response.text());
    let accepted = response.json();
    let launch_id = accepted["launch_id"].as_str().unwrap().to_string();
    assert!(launch_id.starts_with("launch-"));
    assert_eq!(accepted["state"], "PREFLIGHT");

    let report = wait_for_terminal(&daemon, &launch_id, Duration::from_secs(10));
    assert_eq!(report["state"], "RETURN", "{report}");
    assert_eq!(report["schema"], LAUNCH_SCHEMA);
    assert_eq!(report["success"], true);
    assert_eq!(report["cancelled"], false);
    assert_eq!(report["timed_out"], false);
    assert_eq!(report["table_id"], "vps:1");
    assert_eq!(report["profile"], "cabinet");
    assert_eq!(report["runtime_id"], "vpx-10.9.0-7328-plin.1");
    assert_eq!(report["adapter"], "vpx109");
    assert_eq!(report["session"], "x11");
    assert_eq!(report["session_fallback"], false);
    assert_eq!(report["exit_code"], 0);
    assert!(report["signal"].is_null());
    assert!(report["error_summary"].is_null());
    let pid = report["pid"].as_u64().unwrap();
    assert!(pid > 0);

    let generated_dir = Path::new(report["generated_dir"].as_str().unwrap()).to_path_buf();
    assert_eq!(
        fs::metadata(&generated_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    for name in [
        "runtime.ini",
        "table.ini",
        "x11-layout.sh",
        "placement-notes.txt",
        "argv.json",
        "env.json",
        "validation-report.json",
    ] {
        let path = generated_dir.join(name);
        assert!(
            path.is_file(),
            "missing generated artifact {}",
            path.display()
        );
        assert!(!path.to_string_lossy().ends_with(".info"));
    }
    assert_ne!(
        fs::metadata(generated_dir.join("x11-layout.sh"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
    let runtime_ini = fs::read_to_string(generated_dir.join("runtime.ini")).unwrap();
    assert!(runtime_ini.contains("[Player]"));
    assert!(runtime_ini.contains("ViewCabRotation"));
    let table_ini = fs::read_to_string(generated_dir.join("table.ini")).unwrap();
    assert!(table_ini.contains("Generated by Plin"));
    let argv: Value =
        serde_json::from_slice(&fs::read(generated_dir.join("argv.json")).unwrap()).unwrap();
    let argv_items = argv.as_array().unwrap();
    let argv_strings: Vec<&str> = argv_items.iter().filter_map(Value::as_str).collect();
    assert!(argv_strings.contains(&"-Play"));
    assert!(argv_strings.contains(&"-Ini"));
    assert!(argv_strings.contains(&"-TableIni"));
    assert!(argv_strings.contains(&daemon.table_path.to_string_lossy().as_ref()));
    assert!(argv_strings.contains(&generated_dir.join("runtime.ini").to_string_lossy().as_ref()));
    assert!(argv_strings.contains(&generated_dir.join("table.ini").to_string_lossy().as_ref()));
    let env_json: Value =
        serde_json::from_slice(&fs::read(generated_dir.join("env.json")).unwrap()).unwrap();
    assert_eq!(env_json["PLIN_TABLE_ID"], "vps:1");
    assert_eq!(env_json["PLIN_PROFILE"], "cabinet");
    assert_eq!(env_json["PLIN_SESSION"], "x11");
    assert_eq!(
        env_json["PLIN_LAUNCH_ID"].as_str().unwrap(),
        launch_id.as_str()
    );

    let fake: Value = serde_json::from_slice(&fs::read(&fake_log).unwrap()).unwrap();
    let fake_argv: Vec<&str> = fake["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(fake_argv.contains(&"-Play"));
    assert!(fake_argv.contains(&"-Ini"));
    assert!(fake_argv.contains(&"-TableIni"));
    assert_eq!(fake["env"]["PLIN_TABLE_ID"], "vps:1");
    assert_eq!(fake["env"]["PLIN_PROFILE"], "cabinet");
    assert_eq!(fake["env"]["PLIN_LAUNCH_ID"], launch_id);
    assert_eq!(
        Path::new(fake["cwd"].as_str().unwrap()),
        generated_dir.as_path()
    );

    let report_path = Path::new(report["report_path"].as_str().unwrap());
    assert!(report_path.is_file());
    let persisted: Value = serde_json::from_slice(&fs::read(report_path).unwrap()).unwrap();
    assert_eq!(persisted["launch_id"], launch_id);
    assert_eq!(persisted["state"], "RETURN");
    assert!(persisted["transitions"].as_array().unwrap().len() >= 6);
    let history_path = daemon.data_dir.join("logs/launch-history.jsonl");
    assert!(history_path.is_file());
    let history = fs::read_to_string(&history_path).unwrap();
    assert!(history.contains(&launch_id));
    let stdout_log = Path::new(report["stdout_log"].as_str().unwrap());
    let stderr_log = Path::new(report["stderr_log"].as_str().unwrap());
    assert!(stdout_log.is_file());
    assert!(stderr_log.is_file());

    assert_eq!(
        fs::read(&info_sentinel).unwrap(),
        b"info-sentinel-unchanged"
    );
    assert_eq!(fs::read(&dot_info_sentinel).unwrap(), b"dot-info-sentinel");
    assert!(!generated_dir.join(".info").exists());

    // SSE order: hello, state transitions, then launch.completed.
    let mut sse_events = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let Some(event) = sse.next_event_with_timeout(Duration::from_secs(2)) else {
            break;
        };
        sse_events.push(event);
        if sse_events
            .last()
            .is_some_and(|event| event.event == "launch.completed")
        {
            break;
        }
    }
    let mut states = Vec::new();
    let mut completed = None;
    for event in &sse_events {
        assert!(!event.data.to_string().contains(&daemon.token));
        if event.event == "launch.state" {
            assert_eq!(event.data["type"], "launch.state");
            assert_eq!(event.data["data"]["launch_id"], launch_id);
            states.push(
                event.data["data"]["state_code"]
                    .as_str()
                    .unwrap_or("")
                    .to_string(),
            );
        }
        if event.event == "launch.completed" {
            completed = Some(event.data.clone());
        }
    }
    assert_eq!(
        states,
        vec![
            "PREFLIGHT",
            "PREPARE",
            "LAUNCH",
            "RUNNING",
            "CLEANUP",
            "RETURN"
        ]
    );
    let completed = completed.expect("launch.completed event");
    assert_eq!(completed["data"]["launch_id"], launch_id);
    assert_eq!(completed["data"]["success"], true);
    assert_eq!(completed["data"]["state"], "RETURN");
    assert!(sse_events.last().unwrap().event == "launch.completed");

    let list = daemon.get("/api/v1/launch");
    assert_eq!(list.status, 200);
    let list_json = list.json();
    assert!(list_json["active"].is_null());
    assert_eq!(list_json["history"].as_array().unwrap().len(), 1);
    assert_eq!(list_json["history"][0]["launch_id"], launch_id);
    assert_eq!(list_json["last_report"]["launch_id"], launch_id);
    assert_eq!(list_json["history_count"], 1);

    let missing = daemon.get("/api/v1/launch/launch-does-not-exist");
    assert_eq!(missing.status, 404);
    assert_eq!(missing.json()["error"]["code"], "launch_not_found");

    // Active state is clear and a subsequent launch can start.
    let second = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "table_id": "vps:2",
            "vpx_bin": wrapper,
        }),
    );
    assert_eq!(second.status, 202, "{}", second.text());
    let second_id = second.json()["launch_id"].as_str().unwrap().to_string();
    let second_report = wait_for_terminal(&daemon, &second_id, Duration::from_secs(10));
    assert_eq!(second_report["state"], "RETURN");
}

#[test]
fn launch_concurrent_cancel_timeout_crash_large_output_and_child_cleanup() {
    let scratch = tempfile::tempdir().unwrap();
    let daemon = TestDaemon::start(|options| {
        options.session = Some(plin_display::SessionKind::X11);
        options.grace_period = Duration::from_millis(180);
    });

    // Cancel while running: concurrency lock, child group cleanup.
    let child_pid_file = scratch.path().join("hang-child.pid");
    let hang_wrapper = write_wrapper(
        scratch.path(),
        "vpx-hang.sh",
        &[
            ("FAKE_VPX_MODE", "hang".to_string()),
            ("FAKE_VPX_SPAWN_CHILD", "1".to_string()),
            (
                "FAKE_VPX_CHILD_PID",
                child_pid_file.to_string_lossy().to_string(),
            ),
        ],
        &fixture_vpx(),
    );
    let request = json!({
        "table_path": daemon.table_path,
        "table_id": "vps:hang",
        "vpx_bin": hang_wrapper,
    });
    let accepted = post_json_raw(&daemon, "/api/v1/launch", &request);
    assert_eq!(accepted.status, 202, "{}", accepted.text());
    let launch_id = accepted.json()["launch_id"].as_str().unwrap().to_string();
    let running = wait_for_state(&daemon, &launch_id, "RUNNING", Duration::from_secs(5));
    let leader_pid = running["pid"].as_u64().unwrap() as i32;
    assert!(
        wait_until(Duration::from_secs(5), || {
            fs::read_to_string(&child_pid_file).is_ok()
        }),
        "fake child pid file not written"
    );
    let child_pid: i32 = fs::read_to_string(&child_pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(proc_alive(child_pid));

    let busy = post_json_raw(&daemon, "/api/v1/launch", &request);
    assert_eq!(busy.status, 409);
    assert_eq!(busy.json()["error"]["code"], "launch_busy");
    let active = daemon.get("/api/v1/launch").json();
    assert_eq!(active["active"]["launch_id"], launch_id);
    assert_eq!(active["active"]["state"], "RUNNING");

    let cancel = daemon.post_empty(&format!("/api/v1/launch/{launch_id}/cancel"));
    assert_eq!(cancel.status, 200, "{}", cancel.text());
    assert_eq!(cancel.json()["launch_id"], launch_id);
    assert_eq!(cancel.json()["cancel_requested"], true);
    let cancelled = wait_for_terminal(&daemon, &launch_id, Duration::from_secs(5));
    assert_eq!(cancelled["state"], "CANCELLED");
    assert_eq!(cancelled["cancelled"], true);
    assert_eq!(cancelled["success"], false);
    assert_eq!(cancelled["cancel_requested"], true);
    assert!(wait_until(Duration::from_secs(4), || !proc_alive(
        child_pid
    )));
    assert!(
        wait_until(Duration::from_secs(4), || !proc_alive(leader_pid)),
        "hung engine leader was not reaped"
    );
    let no_active = daemon.post_empty("/api/v1/launch/cancel");
    assert_eq!(no_active.status, 409);
    assert_eq!(no_active.json()["error"]["code"], "no_active_launch");

    // Timeout kills a process group that ignores SIGTERM and spawns a child.
    let timeout_child_file = scratch.path().join("timeout-child.pid");
    let timeout_wrapper = write_wrapper(
        scratch.path(),
        "vpx-timeout.sh",
        &[
            ("FAKE_VPX_MODE", "hang".to_string()),
            ("FAKE_VPX_SPAWN_CHILD", "1".to_string()),
            (
                "FAKE_VPX_CHILD_PID",
                timeout_child_file.to_string_lossy().to_string(),
            ),
        ],
        &fixture_vpx(),
    );
    let timeout_response = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "table_id": "vps:timeout",
            "vpx_bin": timeout_wrapper,
            "timeout_ms": 120,
        }),
    );
    assert_eq!(timeout_response.status, 202);
    let timeout_id = timeout_response.json()["launch_id"]
        .as_str()
        .unwrap()
        .to_string();
    let timed_out = wait_for_terminal(&daemon, &timeout_id, Duration::from_secs(6));
    assert_eq!(timed_out["state"], "TIMED_OUT", "{timed_out}");
    assert_eq!(timed_out["timed_out"], true);
    assert_eq!(timed_out["success"], false);
    assert!(timed_out["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("timed out"));
    let timeout_child_pid: i32 = fs::read_to_string(&timeout_child_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(
        wait_until(Duration::from_secs(4), || !proc_alive(timeout_child_pid)),
        "timeout grandchild survived"
    );
    assert!(wait_until(Duration::from_secs(4), || {
        !proc_alive(timed_out["pid"].as_u64().unwrap_or(0) as i32)
    }));

    // Crash: nonzero exit code and failure report.
    let crash_wrapper = write_wrapper(
        scratch.path(),
        "vpx-crash.sh",
        &[
            ("FAKE_VPX_MODE", "crash".to_string()),
            ("FAKE_VPX_EXIT", "9".to_string()),
        ],
        &fixture_vpx(),
    );
    let crash_response = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "table_id": "vps:crash",
            "vpx_bin": crash_wrapper,
        }),
    );
    assert_eq!(crash_response.status, 202);
    let crash_id = crash_response.json()["launch_id"]
        .as_str()
        .unwrap()
        .to_string();
    let crashed = wait_for_terminal(&daemon, &crash_id, Duration::from_secs(6));
    assert_eq!(crashed["state"], "FAILED");
    assert_eq!(crashed["success"], false);
    assert_eq!(crashed["exit_code"], 9);
    assert!(crashed["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("code 9"));

    // Pipe-flood protection: large stdout/stderr redirected to files, and a
    // stray child is reaped even on normal exit.
    let large_child_file = scratch.path().join("large-child.pid");
    let large_wrapper = write_wrapper(
        scratch.path(),
        "vpx-large.sh",
        &[
            ("FAKE_VPX_LARGE", "1".to_string()),
            ("FAKE_VPX_LARGE_BYTES", (4 * 1024 * 1024).to_string()),
            ("FAKE_VPX_SPAWN_CHILD", "1".to_string()),
            (
                "FAKE_VPX_CHILD_PID",
                large_child_file.to_string_lossy().to_string(),
            ),
        ],
        &fixture_vpx(),
    );
    let large_response = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "table_id": "vps:large",
            "vpx_bin": large_wrapper,
        }),
    );
    assert_eq!(large_response.status, 202);
    let large_id = large_response.json()["launch_id"]
        .as_str()
        .unwrap()
        .to_string();
    let large_report = wait_for_terminal(&daemon, &large_id, Duration::from_secs(15));
    assert_eq!(large_report["state"], "RETURN", "{large_report}");
    assert_eq!(large_report["success"], true);
    let stdout_size = fs::metadata(large_report["stdout_log"].as_str().unwrap())
        .unwrap()
        .len();
    let stderr_size = fs::metadata(large_report["stderr_log"].as_str().unwrap())
        .unwrap()
        .len();
    assert!(stdout_size > 2 * 1024 * 1024, "stdout {stdout_size}");
    assert!(stderr_size > 2 * 1024 * 1024, "stderr {stderr_size}");
    let large_child_pid: i32 = fs::read_to_string(&large_child_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(wait_until(Duration::from_secs(4), || !proc_alive(
        large_child_pid
    )));

    // Preflight failures still produce failed reports with actionable errors.
    let missing_table = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.dir.path().join("missing.vpx"),
            "vpx_bin": fixture_vpx(),
        }),
    );
    assert_eq!(missing_table.status, 202);
    let missing_id = missing_table.json()["launch_id"]
        .as_str()
        .unwrap()
        .to_string();
    let missing_report = wait_for_terminal(&daemon, &missing_id, Duration::from_secs(5));
    assert_eq!(missing_report["state"], "FAILED");
    assert!(missing_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("does not exist"));

    let missing_vpx = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "vpx_bin": daemon.dir.path().join("missing-engine"),
        }),
    );
    assert_eq!(missing_vpx.status, 202);
    let missing_vpx_id = missing_vpx.json()["launch_id"]
        .as_str()
        .unwrap()
        .to_string();
    let missing_vpx_report = wait_for_terminal(&daemon, &missing_vpx_id, Duration::from_secs(5));
    assert_eq!(missing_vpx_report["state"], "FAILED");
    assert!(missing_vpx_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("was not found"));

    fs::write(&daemon.config_path, b"schema = 1\n[profiles.broken\n").unwrap();
    let bad_config = post_json_raw(
        &daemon,
        "/api/v1/launch",
        &json!({
            "table_path": daemon.table_path,
            "vpx_bin": fixture_vpx(),
        }),
    );
    assert_eq!(bad_config.status, 202);
    let bad_config_id = bad_config.json()["launch_id"].as_str().unwrap().to_string();
    let bad_config_report = wait_for_terminal(&daemon, &bad_config_id, Duration::from_secs(5));
    assert_eq!(bad_config_report["state"], "FAILED");
    assert!(bad_config_report["error_summary"]
        .as_str()
        .unwrap_or("")
        .contains("failed to load configuration"));
    fs::write(
        &daemon.config_path,
        Config::example().to_toml_string().unwrap(),
    )
    .unwrap();

    let list = daemon.get("/api/v1/launch").json();
    assert!(list["history"].as_array().unwrap().len() >= 7);
    assert!(list["active"].is_null());
}

#[test]
fn sse_requires_auth_and_rejects_hostile_origins() {
    let daemon = TestDaemon::start(|options| {
        options.session = Some(plin_display::SessionKind::X11);
    });
    let no_auth = SseStream::connect(daemon.port, None, None, None);
    assert_eq!(no_auth.status, 401);
    let bad_origin = SseStream::connect(
        daemon.port,
        Some(&daemon.token),
        Some("http://evil.example"),
        None,
    );
    assert_eq!(bad_origin.status, 403);
    let bad_host = SseStream::connect(daemon.port, Some(&daemon.token), None, Some("evil.example"));
    assert_eq!(bad_host.status, 403);
    let mut good = SseStream::connect(daemon.port, Some(&daemon.token), None, None);
    assert_eq!(good.status, 200);
    let hello = good.next_event().unwrap();
    assert_eq!(hello.event, "hello");
}

#[test]
fn feed_api_enable_validate_install_events_and_info_preserved() {
    use plin_open_tables::{
        encode_base64_standard, encode_lower_hex, sign_feed, Compatibility, Feed, FeedEntry,
        FixtureReply, FixtureTransport, SigningKey, StaticResolver,
    };
    use sha2::{Digest, Sha256};

    let setup = tempfile::tempdir().unwrap();
    let keys_dir = setup.path().join("keys");
    fs::create_dir_all(&keys_dir).unwrap();
    let key = SigningKey::from_bytes(&[0x5a; 32]);
    let public = key.verifying_key().to_bytes();
    fs::write(
        keys_dir.join("test-key.json"),
        serde_json::to_vec(&json!({
            "key_id": "test-feed-key",
            "algorithm": "ed25519",
            "public_key": encode_base64_standard(&public),
            "test_only": true,
        }))
        .unwrap(),
    )
    .unwrap();

    let payload = vec![0x41u8; 4096];
    let payload_sha = encode_lower_hex(&Sha256::digest(&payload));
    let download_url = "https://fixtures.example/demo-table-1.2.0.vpx";
    let entry = FeedEntry {
        id: "org.plin.demo-table".to_string(),
        title: "Plin Demo Table".to_string(),
        authors: vec!["Plin contributors".to_string()],
        license: "CC-BY-4.0".to_string(),
        license_url: "https://fixtures.example/license".to_string(),
        evidence_url: "https://fixtures.example/evidence".to_string(),
        source_url: "https://fixtures.example/source".to_string(),
        download_url: download_url.to_string(),
        sha256: payload_sha.clone(),
        size_bytes: payload.len() as u64,
        version: "1.2.0".to_string(),
        rom_free: true,
        automation_allowed: true,
        redistribution_allowed: true,
        third_party_assets_cleared: true,
        attribution: "Plin Demo Table by Plin contributors, CC-BY-4.0".to_string(),
        compatibility: Compatibility {
            runtime: "vpx109".to_string(),
            min_runtime_version: "10.9.0".to_string(),
            required_plugins: Vec::new(),
        },
    };
    let mut feed = Feed {
        schema: 1,
        feed_id: "test.open-tables".to_string(),
        feed_version: 1,
        generated_at: "2026-12-18T12:00:00Z".to_string(),
        entries: vec![entry],
        signatures: Vec::new(),
    };
    sign_feed(&mut feed, &key, "test-feed-key").unwrap();
    let manifest_path = setup.path().join("feed.json");
    fs::write(&manifest_path, feed.to_json_pretty().unwrap()).unwrap();
    let text = fs::read_to_string(&manifest_path).unwrap();
    let tampered_path = setup.path().join("tampered-feed.json");
    fs::write(
        &tampered_path,
        text.replace("Plin Demo Table", "Tampered Demo Table"),
    )
    .unwrap();
    let symlink_path = setup.path().join("symlink-feed.json");
    std::os::unix::fs::symlink(&manifest_path, &symlink_path).unwrap();

    let resolver = StaticResolver::new().with_host(
        "fixtures.example",
        [IpAddr::V4(std::net::Ipv4Addr::new(93, 184, 216, 34))],
    );
    let transport = FixtureTransport::new()
        .with_reply(download_url, FixtureReply::ok(payload.clone()))
        .with_reply(
            "https://fixtures.example/license",
            FixtureReply::ok(b"license text").with_status(200),
        );
    let keys_dir_for_options = keys_dir.clone();
    let daemon = TestDaemon::start(move |options| {
        options.session = Some(plin_display::SessionKind::X11);
        options.keys_dir = Some(keys_dir_for_options);
        options.feed_transport = Some(Arc::new(transport));
        options.feed_resolver = Some(Arc::new(resolver));
    });
    // Pre-existing .info sentinel in the target entry directory must be
    // preserved and never rewritten by Plin.
    let entry_dir = daemon
        .data_dir
        .join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&entry_dir).unwrap();
    fs::write(entry_dir.join(".info"), b"vpinfe-info-sentinel").unwrap();

    let mut sse = SseStream::connect(daemon.port, Some(&daemon.token), None, None);
    assert_eq!(sse.status, 200);
    assert_eq!(sse.next_event().unwrap().event, "hello");
    let mut seen_events = Vec::new();

    let initial = daemon.get("/api/v1/feed");
    assert_eq!(initial.status, 200);
    let initial_json = initial.json();
    assert_eq!(initial_json["enabled"], false);
    assert_eq!(initial_json["automation_enabled"], false);
    assert_eq!(initial_json["installed_count"], 0);
    assert_eq!(initial_json["keys_source"], "configured-keys-dir");
    assert!(initial_json["trusted_keys"]
        .as_array()
        .unwrap()
        .iter()
        .any(|key| key["key_id"] == "test-feed-key" && key["test_only"] == true));
    assert!(!initial.text().contains(&daemon.token));

    // Install before opt-in is refused and does not touch state or network.
    let disabled = post_json_raw(
        &daemon,
        "/api/v1/feed/install",
        &json!({"manifest_path": manifest_path, "entry_id": "org.plin.demo-table"}),
    );
    assert_eq!(disabled.status, 409);
    assert_eq!(disabled.json()["error"]["code"], "feed_disabled");
    assert!(!daemon.data_dir.join("feed/state.json").exists());

    // Policy must be explicitly accepted; unknown fields rejected.
    let policy_missing = post_json_raw(
        &daemon,
        "/api/v1/feed/enable",
        &json!({"accept_policy": false, "automation": false}),
    );
    assert_eq!(policy_missing.status, 400);
    assert_eq!(
        policy_missing.json()["error"]["code"],
        "policy_not_accepted"
    );
    let unknown = post_json_raw(
        &daemon,
        "/api/v1/feed/enable",
        &json!({"accept_policy": true, "extra": 1}),
    );
    assert_eq!(unknown.status, 400);

    let enabled = post_json_raw(
        &daemon,
        "/api/v1/feed/enable",
        &json!({"accept_policy": true, "automation": false}),
    );
    assert_eq!(enabled.status, 200, "{}", enabled.text());
    assert_eq!(enabled.json()["enabled"], true);
    assert_eq!(enabled.json()["automation_enabled"], false);
    assert_eq!(enabled.json()["policy_accepted"], true);

    let auto_refused = post_json_raw(
        &daemon,
        "/api/v1/feed/install",
        &json!({
            "manifest_path": manifest_path,
            "entry_id": "org.plin.demo-table",
            "auto": true
        }),
    );
    assert_eq!(auto_refused.status, 409);
    assert_eq!(auto_refused.json()["error"]["code"], "automation_disabled");
    assert!(!entry_dir.join("demo-table-1.2.0.vpx").exists());

    let tampered = post_json_raw(
        &daemon,
        "/api/v1/feed/validate",
        &json!({"manifest_path": tampered_path}),
    );
    assert_eq!(tampered.status, 400);
    assert_eq!(tampered.json()["error"]["code"], "invalid_signature");
    let symlinked = post_json_raw(
        &daemon,
        "/api/v1/feed/validate",
        &json!({"manifest_path": symlink_path}),
    );
    assert_eq!(symlinked.status, 400);
    let validated = post_json_raw(
        &daemon,
        "/api/v1/feed/validate",
        &json!({"manifest_path": manifest_path}),
    );
    assert_eq!(validated.status, 200, "{}", validated.text());
    let validated_json = validated.json();
    assert_eq!(validated_json["valid"], true);
    assert_eq!(validated_json["feed_id"], "test.open-tables");
    assert_eq!(validated_json["feed_version"], 1);
    assert_eq!(validated_json["entries"], 1);
    assert_eq!(validated_json["signatures"][0]["key_id"], "test-feed-key");
    let summary = &validated_json["entry_summaries"][0];
    assert_eq!(summary["id"], "org.plin.demo-table");
    assert_eq!(summary["title"], "Plin Demo Table");
    assert_eq!(summary["version"], "1.2.0");
    assert_eq!(summary["license"], "CC-BY-4.0");
    assert_eq!(summary["license_url"], "https://fixtures.example/license");
    assert_eq!(summary["evidence_url"], "https://fixtures.example/evidence");
    assert_eq!(summary["source_url"], "https://fixtures.example/source");
    assert_eq!(summary["size_bytes"], 4096);
    assert_eq!(
        summary["attribution"],
        "Plin Demo Table by Plin contributors, CC-BY-4.0"
    );
    assert_eq!(summary["installed"], false);
    assert!(summary["installed_version"].is_null());
    assert!(!tampered.text().contains("Tampered"));
    // Validation must not install anything.
    assert!(!entry_dir.join("demo-table-1.2.0.vpx").exists());

    let installed = post_json_raw(
        &daemon,
        "/api/v1/feed/install",
        &json!({"manifest_path": manifest_path, "entry_id": "org.plin.demo-table"}),
    );
    assert_eq!(installed.status, 200, "{}", installed.text());
    let installed_json = installed.json();
    assert_eq!(installed_json["installed"], true);
    assert_eq!(installed_json["entry_id"], "org.plin.demo-table");
    assert_eq!(installed_json["version"], "1.2.0");
    assert_eq!(installed_json["license"], "CC-BY-4.0");
    assert_eq!(
        installed_json["attribution"],
        "Plin Demo Table by Plin contributors, CC-BY-4.0"
    );
    assert_eq!(installed_json["sha256"], payload_sha);
    let installed_path = entry_dir.join("demo-table-1.2.0.vpx");
    assert_eq!(fs::read(&installed_path).unwrap(), payload);
    assert_eq!(
        fs::read(entry_dir.join(".info")).unwrap(),
        b"vpinfe-info-sentinel"
    );
    // No other .info file is created anywhere in the data directory.
    let mut info_count = 0;
    fn count_info(path: &Path, count: &mut usize) {
        if let Ok(entries) = fs::read_dir(path) {
            for entry in entries.flatten() {
                let entry_path = entry.path();
                if entry.file_name() == ".info" {
                    *count += 1;
                }
                if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                    count_info(&entry_path, count);
                }
            }
        }
    }
    count_info(&daemon.data_dir, &mut info_count);
    assert_eq!(info_count, 1);
    assert!(daemon
        .data_dir
        .join("feed/provenance/org.plin.demo-table.json")
        .is_file());

    let feed_status = daemon.get("/api/v1/feed");
    assert_eq!(feed_status.status, 200);
    let status_json = feed_status.json();
    assert_eq!(status_json["installed_count"], 1);
    assert_eq!(
        status_json["installed"][0]["entry_id"],
        "org.plin.demo-table"
    );
    assert_eq!(
        status_json["installed"][0]["license_url"],
        "https://fixtures.example/license"
    );
    assert_eq!(
        status_json["installed"][0]["evidence_url"],
        "https://fixtures.example/evidence"
    );
    assert_eq!(
        status_json["installed"][0]["source_url"],
        "https://fixtures.example/source"
    );
    assert_eq!(status_json["installed"][0]["download_url"], download_url);
    assert_eq!(
        status_json["installed"][0]["authors"][0],
        "Plin contributors"
    );
    assert_eq!(status_json["installed"][0]["rom_free"], true);
    assert_eq!(status_json["installed"][0]["automation_allowed"], true);
    assert_eq!(
        status_json["installed"][0]["provenance_path"],
        daemon
            .data_dir
            .join("feed/provenance/org.plin.demo-table.json")
            .to_string_lossy()
            .as_ref()
    );
    assert!(status_json["installed"][0]["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|file| file["filename"] == "demo-table-1.2.0.vpx"));
    assert_eq!(
        status_json["accepted_feed_versions"]["test.open-tables"]["feed_version"],
        1
    );
    assert!(!feed_status.text().contains(&daemon.token));
    // Validation now reports the installed state/version for the entry.
    let validated_after = post_json_raw(
        &daemon,
        "/api/v1/feed/validate",
        &json!({"manifest_path": manifest_path}),
    );
    assert_eq!(validated_after.status, 200);
    assert_eq!(
        validated_after.json()["entry_summaries"][0]["installed"],
        true
    );
    assert_eq!(
        validated_after.json()["entry_summaries"][0]["installed_version"],
        "1.2.0"
    );

    let disabled_response = daemon.post_empty("/api/v1/feed/disable");
    assert_eq!(disabled_response.status, 200);
    assert_eq!(disabled_response.json()["enabled"], false);
    let disabled_after = post_json_raw(
        &daemon,
        "/api/v1/feed/install",
        &json!({"manifest_path": manifest_path, "entry_id": "org.plin.demo-table"}),
    );
    assert_eq!(disabled_after.status, 409);
    assert_eq!(disabled_after.json()["error"]["code"], "feed_disabled");

    // Collect SSE feed events emitted by enable/install/disable.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while std::time::Instant::now() < deadline {
        let Some(event) = sse.next_event_with_timeout(Duration::from_millis(500)) else {
            break;
        };
        assert!(!event.data.to_string().contains(&daemon.token));
        seen_events.push(event.event.clone());
        if seen_events.contains(&"feed.disabled".to_string())
            && seen_events.contains(&"feed.installed".to_string())
            && seen_events.contains(&"feed.enabled".to_string())
        {
            break;
        }
    }
    assert!(
        seen_events.contains(&"feed.enabled".to_string()),
        "{seen_events:?}"
    );
    assert!(
        seen_events.contains(&"feed.installed".to_string()),
        "{seen_events:?}"
    );
    assert!(
        seen_events.contains(&"feed.disabled".to_string()),
        "{seen_events:?}"
    );
}

#[test]
fn diagnostics_api_redaction_archive_and_summary() {
    let daemon = TestDaemon::start(|options| {
        options.session = Some(plin_display::SessionKind::X11);
    });
    // Plant sentinel secrets in config and a log file.
    let mut config = Config::example();
    let profile = config.profiles.get_mut("cabinet").unwrap();
    profile.dof.config_dir = Some("/home/planteduser/secret-path".to_string());
    profile.audio.playfield_sink = "token=CONFIGPLANT678".to_string();
    fs::write(&daemon.config_path, config.to_toml_string().unwrap()).unwrap();
    let log_dir = daemon.data_dir.join("logs");
    fs::create_dir_all(&log_dir).unwrap();
    let planted = format!(
        "Authorization: Bearer LOGTOKEN987\n\
         token=QUERYSECRET456 serial=SN-424242 email=planted@example.org\n\
         home=/home/planteduser/private data_path={} config_path={}\n\
         config_token=CONFIGPLANT678 session_token={}\n\
         -----BEGIN PRIVATE KEY-----\nPRIVATEKEYPLANT\n-----END PRIVATE KEY-----\n",
        daemon.data_dir.display(),
        daemon.config_path.display(),
        daemon.token
    );
    fs::write(log_dir.join("seed.log"), planted).unwrap();

    let export_response = daemon.post_empty("/api/v1/diagnostics/export");
    assert_eq!(export_response.status, 200, "{}", export_response.text());
    let export_json = export_response.json();
    let export_path = Path::new(export_json["path"].as_str().unwrap()).to_path_buf();
    assert!(export_path.is_file());
    assert!(export_path.starts_with(daemon.data_dir.join("exports")));
    assert_eq!(
        fs::symlink_metadata(&export_path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    let raw = fs::read(&export_path).unwrap();
    assert_eq!(export_json["size_bytes"], raw.len());
    let digest = encode_hex_bytes(&Sha256Digest::digest(&raw));
    assert_eq!(export_json["sha256"], digest);
    for entry in export_json["entries"].as_array().unwrap() {
        let name = entry.as_str().unwrap();
        assert!(
            name == "manifest.json"
                || name == "versions.json"
                || name == "system.json"
                || name == "config.redacted.toml"
                || name == "launch-history.json"
                || name == "feed-status.json"
                || (name.starts_with("logs/") && name.ends_with(".log")),
            "unexpected diagnostics entry {name}"
        );
        assert!(!name.contains("..") && !name.starts_with('/'));
    }

    let config_path_text = daemon.config_path.to_string_lossy().to_string();
    let data_dir_text = daemon.data_dir.to_string_lossy().to_string();
    let sentinels = [
        "LOGTOKEN987",
        "QUERYSECRET456",
        "SN-424242",
        "planted@example.org",
        "planteduser",
        "CONFIGPLANT678",
        "PRIVATEKEYPLANT",
        daemon.token.as_str(),
        config_path_text.as_str(),
        data_dir_text.as_str(),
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
    for entry in &entries {
        let text = String::from_utf8_lossy(&entry.data);
        for sentinel in sentinels {
            assert!(
                !text.contains(sentinel),
                "member {} leaked {sentinel}: {text}",
                entry.name
            );
        }
    }
    let config_entry = entries
        .iter()
        .find(|entry| entry.name == "config.redacted.toml")
        .unwrap();
    let config_text = String::from_utf8_lossy(&config_entry.data);
    assert!(config_text.contains("$HOME") || config_text.contains("[REDACTED]"));
    let manifest: Value = serde_json::from_slice(
        &entries
            .iter()
            .find(|entry| entry.name == "manifest.json")
            .unwrap()
            .data,
    )
    .unwrap();
    assert_eq!(manifest["redacted"], true);
    assert!(manifest["created_at"].is_string());

    let summary = daemon.get("/api/v1/diagnostics");
    assert_eq!(summary.status, 200);
    let summary_json = summary.json();
    assert_eq!(summary_json["redaction"], true);
    assert_eq!(summary_json["config_valid"], true);
    assert_eq!(summary_json["exports_count"], 1);
    assert!(summary_json["exports_dir"]
        .as_str()
        .unwrap()
        .ends_with("exports"));
    assert!(summary_json["logs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|log| log["name"] == "seed.log"));
    let summary_text = summary.text();
    for sentinel in sentinels {
        assert!(
            !summary_text.contains(sentinel),
            "summary leaked {sentinel}"
        );
    }
    // Daemon logs never contain the session token.
    let daemon_log = fs::read_to_string(log_dir.join("plind.log")).unwrap();
    assert!(!daemon_log.contains(&daemon.token));
}

fn encode_hex_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

struct Sha256Digest;

impl Sha256Digest {
    fn digest(bytes: &[u8]) -> Vec<u8> {
        use sha2::Digest;
        sha2::Sha256::digest(bytes).to_vec()
    }
}

#[test]
fn daemon_rejects_non_loopback_bind_and_single_instance_shared_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("run");
    let data = dir.path().join("data");
    let config = dir.path().join("config.toml");
    fs::write(&config, Config::example().to_toml_string().unwrap()).unwrap();
    let options = || DaemonOptions {
        config_path: Some(config.clone()),
        data_dir: Some(data.clone()),
        runtime_dir: Some(runtime.join("plin")),
        session: Some(plin_display::SessionKind::X11),
        ..DaemonOptions::default()
    };
    let mut lan = options();
    lan.listen_addr = "0.0.0.0".to_string();
    let error = match Daemon::start(lan) {
        Ok(_) => panic!("non-loopback bind must fail"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), "forbidden");
    assert!(error.to_string().contains("loopback"));
    assert!(!runtime.join("plin/plind.json").exists());

    let mut bad = options();
    bad.listen_addr = "192.168.1.10".to_string();
    assert!(Daemon::start(bad).is_err());
    let mut hostname = options();
    hostname.listen_addr = "localhost".to_string();
    assert!(Daemon::start(hostname).is_err());

    let first = Daemon::start(options()).expect("first daemon");
    let first_token = first.session_token().to_string();
    assert_eq!(first.info().http_host, "127.0.0.1");
    let duplicate_runtime = match Daemon::start(options()) {
        Ok(_) => panic!("second daemon on same runtime dir must fail"),
        Err(error) => error,
    };
    assert_eq!(duplicate_runtime.kind(), "conflict");
    assert!(duplicate_runtime.to_string().contains("already running"));

    // Different runtime dir, same data dir: data lock refuses.
    let mut other_runtime = options();
    other_runtime.runtime_dir = Some(dir.path().join("run2/plin"));
    let duplicate_data = match Daemon::start(other_runtime) {
        Ok(_) => panic!("second daemon on same data dir must fail"),
        Err(error) => error,
    };
    assert_eq!(duplicate_data.kind(), "conflict");
    assert!(duplicate_data.to_string().contains("already running"));

    // First daemon still serves after rejected duplicates.
    let health = tcp_request(
        first.info().http_port,
        "GET",
        "/api/v1/health",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(health.status, 200);
    first.shutdown();
    // Idempotent shutdown.
    first.shutdown();
    let socket = first.info().unix_socket.clone();
    let state = first.info().state_path.clone();
    assert!(!socket.exists());
    assert!(!state.exists());
    // A new daemon can start after release and gets a fresh random token.
    let second = Daemon::start(options()).expect("restart after shutdown");
    assert_ne!(second.session_token(), first_token);
    let auth_value = auth(&first_token);
    let stale_token = get_with_headers(
        second.info().http_port,
        "/api/v1/status",
        &[("Authorization", &auth_value)],
    );
    assert_eq!(stale_token.status, 401);
    second.shutdown();
}

// Keep imports referenced for archive helpers in future test additions.
#[allow(dead_code)]
fn _restore_reference(_: RestoreConflictMode, _: BTreeMap<String, String>) {}
