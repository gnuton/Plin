#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use plin_config::Config;
use plind::{Daemon, DaemonOptions};
use serde_json::Value;

pub fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

pub fn repo_root() -> PathBuf {
    manifest_dir().join("../../..")
}

pub fn fixture_vpx() -> PathBuf {
    manifest_dir().join("tests/fixtures/fake_vpx.py")
}

#[derive(Debug)]
pub struct TestResponse {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl TestResponse {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }
}

#[derive(Default)]
pub struct RequestOptions<'a> {
    pub host: Option<&'a str>,
    pub headers: Vec<(&'a str, &'a str)>,
}

fn build_request(
    method: &str,
    path: &str,
    host: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Vec<u8> {
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n");
    let mut has_content_length = false;
    for (name, value) in headers {
        if name.eq_ignore_ascii_case("content-length") {
            has_content_length = true;
        }
        request.push_str(name);
        request.push_str(": ");
        request.push_str(value);
        request.push_str("\r\n");
    }
    if !body.is_empty() && !has_content_length {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    } else if body.is_empty() && method == "POST" && !has_content_length {
        request.push_str("Content-Length: 0\r\n");
    }
    request.push_str("\r\n");
    let mut bytes = request.into_bytes();
    bytes.extend_from_slice(body);
    bytes
}

fn parse_response(raw: &[u8]) -> Result<TestResponse, String> {
    let delimiter = b"\r\n\r\n";
    let Some(position) = raw
        .windows(delimiter.len())
        .position(|window| window == delimiter)
    else {
        return Err(format!(
            "response missing header terminator: {}",
            String::from_utf8_lossy(raw)
        ));
    };
    let head = std::str::from_utf8(&raw[..position]).map_err(|error| error.to_string())?;
    let mut lines = head.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "missing status line".to_string())?;
    let mut parts = status_line.split(' ');
    let _version = parts.next();
    let status: u16 = parts
        .next()
        .ok_or_else(|| "missing status code".to_string())?
        .parse()
        .map_err(|error| format!("invalid status: {error}"))?;
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
        }
    }
    Ok(TestResponse {
        status,
        headers,
        body: raw[position + delimiter.len()..].to_vec(),
    })
}

fn read_all_response(stream: &mut impl Read) -> Result<TestResponse, String> {
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|error| format!("read response failed: {error}"))?;
    parse_response(&raw)
}

pub fn tcp_request(
    port: u16,
    method: &str,
    path: &str,
    options: RequestOptions<'_>,
    body: &[u8],
) -> TestResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect tcp");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let default_host = format!("127.0.0.1:{port}");
    let host = options.host.unwrap_or(&default_host);
    let request = build_request(method, path, host, &options.headers, body);
    stream.write_all(&request).expect("write request");
    read_all_response(&mut stream).expect("parse response")
}

pub fn unix_request(
    socket: &Path,
    method: &str,
    path: &str,
    options: RequestOptions<'_>,
    body: &[u8],
) -> TestResponse {
    let mut stream = UnixStream::connect(socket).expect("connect unix");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let host = options.host.unwrap_or("localhost");
    let request = build_request(method, path, host, &options.headers, body);
    stream.write_all(&request).expect("write request");
    read_all_response(&mut stream).expect("parse response")
}

pub fn auth_header(token: &str) -> String {
    format!("Bearer {token}")
}

pub fn json_post_headers(token: &str) -> Vec<(String, String)> {
    vec![
        ("Authorization".to_string(), auth_header(token)),
        ("Content-Type".to_string(), "application/json".to_string()),
        ("X-Plin-CSRF".to_string(), "1".to_string()),
    ]
}

pub fn request_with_headers(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> TestResponse {
    let refs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    tcp_request(
        port,
        method,
        path,
        RequestOptions {
            host: None,
            headers: refs,
        },
        body,
    )
}

pub fn unix_request_with_headers(
    socket: &Path,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> TestResponse {
    let refs: Vec<(&str, &str)> = headers
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    unix_request(
        socket,
        method,
        path,
        RequestOptions {
            host: None,
            headers: refs,
        },
        body,
    )
}

pub struct SseEvent {
    pub id: u64,
    pub event: String,
    pub data: Value,
}

pub struct SseStream {
    reader: BufReader<TcpStream>,
    pub status: u16,
    pub headers: BTreeMap<String, String>,
}

impl SseStream {
    pub fn connect(
        port: u16,
        token: Option<&str>,
        origin: Option<&str>,
        host: Option<&str>,
    ) -> Self {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect sse");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut headers = Vec::new();
        if let Some(token) = token {
            headers.push(("Authorization", format!("Bearer {token}")));
        }
        if let Some(origin) = origin {
            headers.push(("Origin", origin.to_string()));
        }
        let host = host.unwrap_or("127.0.0.1");
        let request = format!("GET /api/v1/events HTTP/1.1\r\nHost: {host}\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        for (name, value) in headers {
            stream
                .write_all(format!("{name}: {value}\r\n").as_bytes())
                .unwrap();
        }
        stream.write_all(b"\r\n").unwrap();
        stream.flush().unwrap();
        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line).unwrap();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        let mut response_headers = BTreeMap::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let line = line.trim_end_matches(['\r', '\n']);
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                response_headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_string());
            }
        }
        Self {
            reader,
            status,
            headers: response_headers,
        }
    }

    pub fn next_event(&mut self) -> Option<SseEvent> {
        loop {
            let mut event_name = None;
            let mut data = None;
            let mut id = 0u64;
            let mut saw_field = false;
            loop {
                let mut line = String::new();
                let read = self.reader.read_line(&mut line).ok()?;
                if read == 0 {
                    return None;
                }
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() {
                    if saw_field {
                        break;
                    }
                    continue;
                }
                if line.starts_with(':') {
                    continue;
                }
                if let Some(value) = line.strip_prefix("event:") {
                    event_name = Some(value.trim().to_string());
                    saw_field = true;
                } else if let Some(value) = line.strip_prefix("data:") {
                    data = Some(value.trim().to_string());
                    saw_field = true;
                } else if let Some(value) = line.strip_prefix("id:") {
                    id = value.trim().parse().unwrap_or(0);
                    saw_field = true;
                }
            }
            if let Some(data) = data {
                let parsed: Value = serde_json::from_str(&data).ok()?;
                return Some(SseEvent {
                    id,
                    event: event_name.unwrap_or_default(),
                    data: parsed,
                });
            }
        }
    }

    pub fn next_event_with_timeout(&mut self, timeout: Duration) -> Option<SseEvent> {
        self.reader.get_ref().set_read_timeout(Some(timeout)).ok()?;
        self.next_event()
    }
}

pub struct TestDaemon {
    pub dir: tempfile::TempDir,
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub runtime_dir: PathBuf,
    pub table_path: PathBuf,
    pub port: u16,
    pub token: String,
    pub daemon: Daemon,
}

impl TestDaemon {
    pub fn start(options_modifier: impl FnOnce(&mut DaemonOptions)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config/plin/config.toml");
        fs::create_dir_all(config_path.parent().unwrap()).unwrap();
        fs::write(&config_path, Config::example().to_toml_string().unwrap()).unwrap();
        let data_dir = dir.path().join("data/plin");
        let runtime_dir = dir.path().join("run");
        let table_path = dir.path().join("table.vpx");
        fs::write(&table_path, b"synthetic table fixture").unwrap();
        let mut options = DaemonOptions {
            config_path: Some(config_path.clone()),
            data_dir: Some(data_dir.clone()),
            runtime_dir: Some(runtime_dir.join("plin")),
            listen_addr: "127.0.0.1".to_string(),
            listen_port: 0,
            session: Some(plin_display::SessionKind::X11),
            grace_period: Duration::from_millis(150),
            ..DaemonOptions::default()
        };
        options_modifier(&mut options);
        let daemon = Daemon::start(options).expect("daemon start");
        let info = daemon.info().clone();
        let state: Value =
            serde_json::from_slice(&fs::read(&info.state_path).expect("state file")).unwrap();
        let token = state["token"].as_str().unwrap().to_string();
        Self {
            dir,
            config_path,
            data_dir,
            runtime_dir,
            table_path,
            port: info.http_port,
            token,
            daemon,
        }
    }

    pub fn get(&self, path: &str) -> TestResponse {
        let authorization = self.auth_value();
        tcp_request(
            self.port,
            "GET",
            path,
            RequestOptions {
                host: None,
                headers: vec![("Authorization", &authorization)],
            },
            b"",
        )
    }

    fn auth_value(&self) -> String {
        format!("Bearer {}", self.token)
    }

    pub fn post_json(&self, path: &str, body: &Value) -> TestResponse {
        let bytes = serde_json::to_vec(body).unwrap();
        let headers = json_post_headers(&self.token);
        request_with_headers(self.port, "POST", path, &headers, &bytes)
    }

    pub fn post_empty(&self, path: &str) -> TestResponse {
        let headers = json_post_headers(&self.token);
        request_with_headers(self.port, "POST", path, &headers, b"")
    }

    pub fn socket(&self) -> PathBuf {
        self.runtime_dir.join("plin/plind.sock")
    }
}

pub fn write_wrapper(dir: &Path, name: &str, envs: &[(&str, String)], fixture: &Path) -> PathBuf {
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

pub fn wait_until<F: FnMut() -> bool>(timeout: Duration, mut condition: F) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    while std::time::Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}

pub fn proc_alive(pid: i32) -> bool {
    let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat,
        Err(_) => return false,
    };
    let state = stat.split_whitespace().nth(2).unwrap_or("");
    state != "Z" && !state.is_empty()
}
