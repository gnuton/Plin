mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use plind::{Daemon, DaemonOptions};
use serde_json::json;
use support::*;

fn write_web_fixture(root: &Path, index_html: &str) {
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("index.html"), index_html).unwrap();
    fs::write(
        root.join("assets/index-abc12345.js"),
        b"console.log('plin fixture');",
    )
    .unwrap();
    fs::write(root.join("assets/index-abc12345.css"), b"body{color:#fff}").unwrap();
    fs::write(root.join("assets/logo-def67890.svg"), b"<svg></svg>").unwrap();
    fs::write(root.join("assets/plain.js"), b"plain").unwrap();
    fs::write(
        root.join("favicon.svg"),
        b"<svg xmlns='http://www.w3.org/2000/svg'/>",
    )
    .unwrap();
    fs::write(root.join("secret.txt"), b"should-not-serve").unwrap();
}

fn fixture_index() -> String {
    format!(
        "<!doctype html><html><head>{}<link rel=\"stylesheet\" href=\"/assets/index-abc12345.css\"><script type=\"module\" src=\"/assets/index-abc12345.js\"></script></head><body><div id=\"app\"></div></body></html>",
        plind::SESSION_PLACEHOLDER
    )
}

fn web_daemon() -> (tempfile::TempDir, TestDaemon) {
    let dir = tempfile::tempdir().unwrap();
    let web_dir = dir.path().join("web");
    write_web_fixture(&web_dir, &fixture_index());
    let web_dir_for_options = web_dir.clone();
    let daemon = TestDaemon::start(move |options| {
        options.web_dir = Some(web_dir_for_options);
    });
    // TestDaemon owns its own temp dir; keep the web fixture alive.
    (dir, daemon)
}

#[test]
fn static_web_serves_injected_index_and_assets_with_security_headers() {
    let (_fixture_guard, daemon) = web_daemon();
    let token = daemon.token.clone();

    let index = tcp_request(daemon.port, "GET", "/", RequestOptions::default(), b"");
    assert_eq!(index.status, 200, "{}", index.text());
    assert_eq!(
        index.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(index.header("cache-control"), Some("no-store"));
    assert_eq!(index.header("x-frame-options"), Some("DENY"));
    assert_eq!(index.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(index.header("x-content-type-options"), Some("nosniff"));
    assert!(index.header("access-control-allow-origin").is_none());
    let csp = index.header("content-security-policy").expect("CSP header");
    assert!(csp.contains("default-src 'self'"), "{csp}");
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert!(csp.contains("style-src 'self'"), "{csp}");
    assert!(csp.contains("connect-src 'self'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert!(csp.contains("base-uri 'none'"), "{csp}");
    assert!(csp.contains("form-action 'none'"), "{csp}");
    assert!(!csp.contains("unsafe-inline"), "{csp}");
    assert!(!csp.contains("unsafe-eval"), "{csp}");
    let body = index.text();
    assert!(!body.contains("__PLIN_TOKEN__"));
    assert!(
        body.contains(&format!(r#"<meta name="plin-session" content="{token}">"#)),
        "index missing injected session meta"
    );

    // /index.html serves the same injected document.
    let index_alias = tcp_request(
        daemon.port,
        "GET",
        "/index.html",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(index_alias.status, 200);
    assert_eq!(index_alias.body, index.body);

    // HEAD returns same headers/Content-Length without a body.
    let head = tcp_request(daemon.port, "HEAD", "/", RequestOptions::default(), b"");
    assert_eq!(head.status, 200);
    assert_eq!(head.header("cache-control"), Some("no-store"));
    assert_eq!(
        head.header("content-length"),
        Some(index.body.len().to_string().as_str())
    );
    assert!(head.body.is_empty());

    // Hashed assets are immutable with correct MIME and no token.
    let asset = tcp_request(
        daemon.port,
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
    assert_eq!(asset.body, b"console.log('plin fixture');");
    assert!(!asset.text().contains(&token));

    let css = tcp_request(
        daemon.port,
        "GET",
        "/assets/index-abc12345.css",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(css.status, 200);
    assert_eq!(css.header("content-type"), Some("text/css; charset=utf-8"));

    let svg = tcp_request(
        daemon.port,
        "GET",
        "/assets/logo-def67890.svg",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(svg.status, 200);
    assert_eq!(svg.header("content-type"), Some("image/svg+xml"));

    // Non-fingerprinted assets and favicons are not immutable-cached.
    let plain = tcp_request(
        daemon.port,
        "GET",
        "/assets/plain.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(plain.status, 200);
    assert_eq!(plain.header("cache-control"), Some("no-cache"));

    let favicon = tcp_request(
        daemon.port,
        "GET",
        "/favicon.svg",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(favicon.status, 200);
    assert_eq!(favicon.header("content-type"), Some("image/svg+xml"));
    assert_eq!(favicon.header("cache-control"), Some("no-cache"));
    assert!(!favicon.text().contains(&token));

    // Unknown/error responses never contain the token.
    let missing = tcp_request(
        daemon.port,
        "GET",
        "/assets/missing-abc12345.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(missing.status, 404);
    assert!(!missing.text().contains(&token));
    assert!(missing.header("access-control-allow-origin").is_none());

    let health = tcp_request(
        daemon.port,
        "GET",
        "/api/v1/health",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(health.status, 200);
    assert_eq!(health.json(), json!({"status": "ok"}));

    // API still requires bearer auth and is unchanged.
    let no_auth = tcp_request(
        daemon.port,
        "GET",
        "/api/v1/status",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(no_auth.status, 401);
    assert!(!no_auth.text().contains(&token));
    let status = daemon.get("/api/v1/status");
    assert_eq!(status.status, 200);
    assert_eq!(status.json()["web_ui"]["enabled"], true);
    assert!(!status.text().contains(&token));

    // Status/errors/assets never echo token; only `/` and `/index.html` do.
    for path in ["/api/v1/feed", "/api/v1/diagnostics", "/api/v1/profiles"] {
        let response = daemon.get(path);
        assert_eq!(response.status, 200, "{path}: {}", response.text());
        assert!(!response.text().contains(&token), "{path} leaked token");
    }
    let log_path = daemon.data_dir.join("logs/plind.log");
    let log_text = fs::read_to_string(&log_path).expect("daemon log");
    assert!(!log_text.contains(&token), "daemon log leaked token");
}

#[test]
fn static_web_rejects_bad_host_origin_methods_and_paths() {
    let (_fixture_guard, daemon) = web_daemon();
    let token = daemon.token.clone();
    let foreign_host = tcp_request(
        daemon.port,
        "GET",
        "/",
        RequestOptions {
            host: Some("evil.example"),
            headers: Vec::new(),
        },
        b"",
    );
    assert_eq!(foreign_host.status, 403);
    assert_eq!(foreign_host.json()["error"]["code"], "forbidden_host");
    assert!(!foreign_host.text().contains(&token));

    let wrong_port_host = tcp_request(
        daemon.port,
        "GET",
        "/assets/index-abc12345.js",
        RequestOptions {
            host: Some(&format!("127.0.0.1:{}", daemon.port + 1)),
            headers: Vec::new(),
        },
        b"",
    );
    assert_eq!(wrong_port_host.status, 403);

    for origin in [
        "http://evil.example",
        "null",
        &format!("http://127.0.0.1:{}", daemon.port + 1),
    ] {
        let response = tcp_request(
            daemon.port,
            "GET",
            "/",
            RequestOptions {
                host: None,
                headers: vec![("Origin", origin)],
            },
            b"",
        );
        assert_eq!(response.status, 403, "origin {origin}");
        assert_eq!(response.json()["error"]["code"], "forbidden_origin");
        assert!(!response.text().contains(&token));
    }
    let local_origin = tcp_request(
        daemon.port,
        "GET",
        "/",
        RequestOptions {
            host: None,
            headers: vec![("Origin", &format!("http://127.0.0.1:{}", daemon.port))],
        },
        b"",
    );
    assert_eq!(local_origin.status, 200);

    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        let response = tcp_request(daemon.port, method, "/", RequestOptions::default(), b"");
        assert_eq!(response.status, 405, "method {method}");
        assert_eq!(response.header("allow"), Some("GET, HEAD"));
        assert!(!response.text().contains(&token));
    }
    let post_asset = tcp_request(
        daemon.port,
        "POST",
        "/assets/index-abc12345.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(post_asset.status, 405);
    assert_eq!(post_asset.header("allow"), Some("GET, HEAD"));

    // Literal traversal is rejected by request parsing; encoded traversal,
    // NUL, backslash, queries on assets, directories, and unknown paths
    // never reach the filesystem outside the allowlist.
    for path in [
        "/../etc/passwd",
        "/assets/../index.html",
        "/assets/..%2f..%2fetc%2fpasswd",
        "/assets/%2e%2e/secret.js",
        "/assets/foo%2e%2e/bar.js",
        "/assets/foo%00.js",
        "/assets/foo%5cbar.js",
        "/assets/foo\\bar.js",
        "/assets/%2fetc%2fpasswd",
        "/assets",
        "/assets/",
        "/assets/sub/",
        "/assets/sub",
        "/secret.txt",
        "/index.html/extra",
        "/assets/index-abc12345.js.map",
    ] {
        let response = tcp_request(daemon.port, "GET", path, RequestOptions::default(), b"");
        assert!(
            response.status == 400 || response.status == 404,
            "path {path} returned {} ({})",
            response.status,
            response.text()
        );
        assert!(
            !response.text().contains(&token),
            "path {path} leaked token"
        );
        assert_ne!(response.status, 200, "path {path} unexpectedly served");
    }

    // Query strings on the index route are tolerated; assets are still
    // resolved by path only.
    let query_index = tcp_request(
        daemon.port,
        "GET",
        "/?refresh=1",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(query_index.status, 200);
}

#[test]
fn static_web_rejects_symlinks_and_escapes() {
    let dir = tempfile::tempdir().unwrap();
    let web_dir = dir.path().join("web");
    write_web_fixture(&web_dir, &fixture_index());
    let outside_dir = dir.path().join("outside");
    fs::create_dir_all(&outside_dir).unwrap();
    let outside_file = outside_dir.join("secret.js");
    fs::write(&outside_file, b"outside-secret").unwrap();
    // File in the root outside the allowlist.
    fs::write(web_dir.join("secret.txt"), b"root-secret").unwrap();
    // Symlinks pointing outside and inside the root.
    std::os::unix::fs::symlink(&outside_file, web_dir.join("assets/link-out.js")).unwrap();
    std::os::unix::fs::symlink(&outside_dir, web_dir.join("assets/link-dir")).unwrap();
    std::os::unix::fs::symlink(
        web_dir.join("assets/index-abc12345.js"),
        web_dir.join("assets/inside-link.js"),
    )
    .unwrap();
    std::os::unix::fs::symlink(&web_dir, dir.path().join("web-link")).unwrap();

    let web_dir_for_options = web_dir.clone();
    let daemon = TestDaemon::start(move |options| {
        options.web_dir = Some(web_dir_for_options);
    });

    for path in [
        "/assets/link-out.js",
        "/assets/link-dir/secret.js",
        "/assets/inside-link.js",
        "/assets/link-out.js.map",
        "/secret.txt",
    ] {
        let response = tcp_request(daemon.port, "GET", path, RequestOptions::default(), b"");
        assert_eq!(response.status, 404, "path {path}: {}", response.text());
        assert!(!response.text().contains("outside-secret"));
        assert!(!response.text().contains("root-secret"));
        assert!(!response.text().contains(&daemon.token));
    }

    // Symlinked web directory is refused at startup.
    let options = startup_options(dir.path(), Some(dir.path().join("web-link")));
    let error = Daemon::start(options)
        .err()
        .expect("symlink web dir must fail");
    assert!(
        error.to_string().contains("symlinked web directory"),
        "{error}"
    );
}

fn startup_options(base: &Path, web_dir: Option<PathBuf>) -> DaemonOptions {
    let config_path = base.join("config/plin/config.toml");
    fs::create_dir_all(config_path.parent().unwrap()).unwrap();
    if !config_path.exists() {
        fs::write(
            &config_path,
            plin_config::Config::example().to_toml_string().unwrap(),
        )
        .unwrap();
    }
    let runtime_base = base.join("run");
    fs::create_dir_all(&runtime_base).unwrap();
    fs::set_permissions(&runtime_base, fs::Permissions::from_mode(0o700)).unwrap();
    DaemonOptions {
        config_path: Some(config_path),
        data_dir: Some(base.join("data/plin")),
        runtime_dir: Some(runtime_base.join("plin")),
        listen_addr: "127.0.0.1".to_string(),
        listen_port: 0,
        keys_dir: None,
        web_dir,
        ..DaemonOptions::default()
    }
}

#[test]
fn web_dir_startup_validation_errors_are_actionable() {
    // Missing directory.
    let base = tempfile::tempdir().unwrap();
    let missing = base.path().join("does-not-exist");
    let error = Daemon::start(startup_options(base.path(), Some(missing)))
        .err()
        .expect("missing web dir");
    assert_eq!(error.kind(), "web_dir_missing");
    assert!(error.to_string().contains("web directory"), "{error}");
    assert!(
        error.to_string().contains("pnpm --dir web build"),
        "{error}"
    );

    // Path is a regular file.
    let base = tempfile::tempdir().unwrap();
    let file_dir = base.path().join("not-a-dir");
    fs::write(&file_dir, b"file").unwrap();
    let error = Daemon::start(startup_options(base.path(), Some(file_dir)))
        .err()
        .expect("file web dir");
    assert_eq!(error.kind(), "invalid_web_dir");
    assert!(error.to_string().contains("not a directory"), "{error}");

    // Directory without index.html.
    let base = tempfile::tempdir().unwrap();
    let empty_web = base.path().join("web");
    fs::create_dir_all(&empty_web).unwrap();
    let error = Daemon::start(startup_options(base.path(), Some(empty_web)))
        .err()
        .expect("missing index");
    assert_eq!(error.kind(), "web_index_missing");
    assert!(error.to_string().contains("index.html"), "{error}");

    // index.html without the required placeholder.
    let base = tempfile::tempdir().unwrap();
    let web_no_placeholder = base.path().join("web");
    fs::create_dir_all(&web_no_placeholder).unwrap();
    fs::write(
        web_no_placeholder.join("index.html"),
        b"<!doctype html><html><body>no placeholder</body></html>",
    )
    .unwrap();
    let error = Daemon::start(startup_options(base.path(), Some(web_no_placeholder)))
        .err()
        .expect("missing placeholder");
    assert_eq!(error.kind(), "web_index_placeholder_missing");
    assert!(error.to_string().contains("placeholder"), "{error}");
    assert!(
        error.to_string().contains("pnpm --dir web build"),
        "{error}"
    );

    // index.html symlink.
    let base = tempfile::tempdir().unwrap();
    let web_symlink_index = base.path().join("web");
    fs::create_dir_all(&web_symlink_index).unwrap();
    let target = base.path().join("target.html");
    fs::write(&target, fixture_index()).unwrap();
    std::os::unix::fs::symlink(&target, web_symlink_index.join("index.html")).unwrap();
    let error = Daemon::start(startup_options(base.path(), Some(web_symlink_index)))
        .err()
        .expect("symlink index");
    assert_eq!(error.kind(), "forbidden");
}

#[test]
fn api_only_mode_keeps_root_404() {
    let daemon = TestDaemon::start(|options| {
        options.web_dir = None;
    });
    for path in [
        "/",
        "/index.html",
        "/assets/index-abc12345.js",
        "/favicon.svg",
    ] {
        let response = tcp_request(daemon.port, "GET", path, RequestOptions::default(), b"");
        assert_eq!(response.status, 404, "path {path}");
        assert!(!response.text().contains(&daemon.token));
    }
    let status = daemon.get("/api/v1/status");
    assert_eq!(status.status, 200);
    assert_eq!(status.json()["web_ui"]["enabled"], false);
}

struct ChildGuard(Option<std::process::Child>);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn wait_until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}

fn binary_env_command(base: &Path, home: &Path, runtime: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_plind"));
    command
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", base.join("config"))
        .env("XDG_DATA_HOME", base.join("data"))
        .env("XDG_RUNTIME_DIR", runtime)
        .env(
            "PATH",
            std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string()),
        );
    command
}

#[test]
fn binary_reports_web_dir_startup_errors() {
    let cases = [
        ("missing", "web directory"),
        ("no-index", "index.html"),
        ("no-placeholder", "placeholder"),
        ("symlink", "symlinked web directory"),
    ];
    for (name, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        let runtime = dir.path().join("run");
        fs::create_dir_all(&runtime).unwrap();
        let web = dir.path().join("web");
        match name {
            "missing" => {}
            "no-index" => fs::create_dir_all(&web).unwrap(),
            "no-placeholder" => {
                fs::create_dir_all(&web).unwrap();
                fs::write(web.join("index.html"), b"<html><body>missing</body></html>").unwrap();
            }
            "symlink" => {
                let real = dir.path().join("real-web");
                write_web_fixture(&real, &fixture_index());
                std::os::unix::fs::symlink(&real, &web).unwrap();
            }
            _ => unreachable!(),
        }
        let output = binary_env_command(dir.path(), &dir.path().join("home"), &runtime)
            .args(["--listen-port", "0", "--web-dir"])
            .arg(&web)
            .output()
            .unwrap();
        assert!(!output.status.success(), "case {name} unexpectedly started");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(expected), "case {name}: {stderr}");
        if name != "symlink" {
            assert!(
                stderr.contains("pnpm --dir web build"),
                "case {name}: {stderr}"
            );
        } else {
            assert!(stderr.contains("real directory"), "case {name}: {stderr}");
        }
        assert!(!runtime.join("plin/plind.json").exists());
    }
}

#[test]
fn binary_serves_web_dir_and_cleans_up() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = dir.path().join("run");
    fs::create_dir_all(&runtime).unwrap();
    let web = dir.path().join("web");
    write_web_fixture(&web, &fixture_index());
    let config_path = dir.path().join("config/plin/config.toml");
    fs::create_dir_all(config_path.parent().unwrap()).unwrap();
    fs::write(
        &config_path,
        plin_config::Config::example().to_toml_string().unwrap(),
    )
    .unwrap();
    let stdout_path = dir.path().join("stdout");
    let stderr_path = dir.path().join("stderr");
    let stdout = fs::File::create(&stdout_path).unwrap();
    let stderr = fs::File::create(&stderr_path).unwrap();
    let child = binary_env_command(dir.path(), &dir.path().join("home"), &runtime)
        .args(["--listen-port", "0", "--web-dir"])
        .arg(&web)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .spawn()
        .unwrap();
    let mut guard = ChildGuard(Some(child));
    let state_path = runtime.join("plin/plind.json");
    assert!(
        wait_until(Duration::from_secs(10), || state_path.is_file()),
        "state file not published; stderr: {}",
        fs::read_to_string(&stderr_path).unwrap_or_default()
    );
    let state: serde_json::Value = serde_json::from_slice(&fs::read(&state_path).unwrap()).unwrap();
    let token = state["token"].as_str().unwrap().to_string();
    let port = state["http_port"].as_u64().unwrap() as u16;
    let index = tcp_request(port, "GET", "/", RequestOptions::default(), b"");
    assert_eq!(index.status, 200, "{}", index.text());
    assert!(index
        .text()
        .contains(&format!(r#"<meta name="plin-session" content="{token}">"#)));
    let asset = tcp_request(
        port,
        "GET",
        "/assets/index-abc12345.js",
        RequestOptions::default(),
        b"",
    );
    assert_eq!(asset.status, 200);
    assert_eq!(asset.body, b"console.log('plin fixture');");
    assert!(!asset.text().contains(&token));
    let stdout_text = fs::read_to_string(&stdout_path).unwrap();
    let stderr_text = fs::read_to_string(&stderr_path).unwrap();
    assert!(!stdout_text.contains(&token));
    assert!(!stderr_text.contains(&token));

    // SIGTERM triggers graceful cleanup of state file and socket.
    let pid = guard.0.as_ref().unwrap().id().to_string();
    assert!(Command::new("kill")
        .args(["-TERM", &pid])
        .status()
        .unwrap()
        .success());
    let status = guard.0.as_mut().unwrap().wait().unwrap();
    guard.0.take();
    assert!(status.success(), "plind exited with {status}");
    assert!(!state_path.exists());
    assert!(!runtime.join("plin/plind.sock").exists());
}
