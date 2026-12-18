//! Loopback HTTP + Unix-socket daemon state, authenticated API, SSE, and
//! single-instance lifecycle.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpListener};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use plin_config::Config;
use plin_core::{version, XdgPaths};
use plin_display::SessionKind;
use plin_open_tables::{
    load_verified_manifest, DownloadContext, FeedEntry, FeedError, FeedStore, HostResolver,
    HttpsTransport, InstalledEntry, Limits, NetworkPolicy, ProvenanceRecord, SystemResolver,
    Transport, TrustStore,
};
use plin_runtime::RuntimeStore;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::diagnostics::{diagnostics_summary, export_diagnostics, DiagnosticsContext};
use crate::error::DaemonError;
use crate::events::{EventBus, EventEnvelope};
use crate::http::{
    read_body, read_head, write_response, write_response_with_body, write_sse_comment,
    write_sse_event, write_sse_headers, HeadError, HttpResponse, Request, RequestHead,
    MAX_DIAGNOSTICS_BODY_BYTES, MAX_JSON_BODY_BYTES,
};
use crate::log::{LogWriter, DEFAULT_LOG_BACKUPS, DEFAULT_LOG_MAX_BYTES};
use crate::redact::RedactionContext;
use crate::supervisor::{
    validate_launch_request, AcceptedLaunch, LaunchContext, LaunchRequest, Supervisor,
    DEFAULT_GRACE_PERIOD,
};
use crate::util::{
    absolutize_clean, encode_hex, ensure_parent_not_symlink, ensure_private_dir,
    ensure_regular_file_or_absent, now_rfc3339, read_file_strict, validate_dir_mode,
    validate_identifier_text, validate_loopback_bind, write_file_atomic,
};
use crate::web::StaticWeb;

/// Options for starting `plind`.
///
/// `keys_dir`, `feed_transport`, `feed_resolver`, and `launch_env` are
/// library/test integration hooks. The `plind` binary only exposes
/// `--keys-dir` for non-production feed validation; it never exposes an HTTP
/// transport override or a test loopback network policy.
#[derive(Clone)]
pub struct DaemonOptions {
    /// Config file path; defaults to `$XDG_CONFIG_HOME/plin/config.toml`.
    pub config_path: Option<PathBuf>,
    /// Plin data directory (`.../plin`); defaults to `$XDG_DATA_HOME/plin`.
    pub data_dir: Option<PathBuf>,
    /// Plin runtime directory for the socket, lock, and state file. Defaults
    /// to `$XDG_RUNTIME_DIR/plin`.
    pub runtime_dir: Option<PathBuf>,
    /// Loopback listen address; non-loopback addresses are refused.
    pub listen_addr: String,
    /// HTTP listen port; `0` selects an ephemeral port.
    pub listen_port: u16,
    /// Optional directory of trusted Open Tables public key JSON files.
    pub keys_dir: Option<PathBuf>,
    /// Optional built control UI directory (`web/dist`) served at same origin.
    pub web_dir: Option<PathBuf>,
    /// Optional session override (defaults to environment auto-detection).
    pub session: Option<SessionKind>,
    /// Seconds to wait between SIGTERM and SIGKILL when cleaning up engines.
    pub grace_period: Duration,
    /// Structured log size cap before rotation.
    pub log_max_bytes: u64,
    pub log_backups: usize,
    /// Test-only injected feed transport (production uses HTTPS transport).
    pub feed_transport: Option<Arc<dyn Transport + Send + Sync>>,
    /// Test-only injected feed DNS resolver (production uses system resolver).
    pub feed_resolver: Option<Arc<dyn HostResolver + Send + Sync>>,
    /// Additional launch environment variables (tests use fake VPX controls).
    pub launch_env: BTreeMap<String, String>,
}

impl Default for DaemonOptions {
    fn default() -> Self {
        Self {
            config_path: None,
            data_dir: None,
            runtime_dir: None,
            listen_addr: "127.0.0.1".to_string(),
            listen_port: 0,
            keys_dir: None,
            web_dir: None,
            session: None,
            grace_period: DEFAULT_GRACE_PERIOD,
            log_max_bytes: DEFAULT_LOG_MAX_BYTES,
            log_backups: DEFAULT_LOG_BACKUPS,
            feed_transport: None,
            feed_resolver: None,
            launch_env: BTreeMap::new(),
        }
    }
}

struct InstanceLocks {
    _runtime: File,
    _data: File,
}

fn acquire_lock(path: &Path, label: &str) -> Result<File, DaemonError> {
    ensure_parent_not_symlink(path)?;
    ensure_regular_file_or_absent(path)?;
    let fd: OwnedFd = rustix::fs::open(
        path,
        rustix::fs::OFlags::RDWR
            | rustix::fs::OFlags::CREATE
            | rustix::fs::OFlags::NOFOLLOW
            | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::from_bits_truncate(0o600),
    )
    .map_err(|errno| DaemonError::io(path, io::Error::from(errno)))?;
    let file = File::from(fd);
    let metadata = file
        .metadata()
        .map_err(|source| DaemonError::io(path, source))?;
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Err(DaemonError::forbidden(format!(
            "refusing unsafe lock file {}",
            path.display()
        )));
    }
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => Ok(file),
        Err(errno)
            if errno == rustix::io::Errno::WOULDBLOCK || errno == rustix::io::Errno::AGAIN =>
        {
            Err(DaemonError::Conflict {
                message: format!(
                    "another plind is already running ({label} lock is held at {})",
                    path.display()
                ),
            })
        }
        Err(errno) => Err(DaemonError::io(path, io::Error::from(errno))),
    }
}

fn acquire_locks(runtime_dir: &Path, data_dir: &Path) -> Result<InstanceLocks, DaemonError> {
    let runtime_lock = acquire_lock(&runtime_dir.join("plind.lock"), "runtime")?;
    let data_lock = acquire_lock(&data_dir.join("plind.lock"), "data")?;
    Ok(InstanceLocks {
        _runtime: runtime_lock,
        _data: data_lock,
    })
}

struct ServerContext {
    token: String,
    http_host: IpAddr,
    http_port: u16,
    bind_addr_str: String,
    config_path: PathBuf,
    data_dir: PathBuf,
    runtime_dir: PathBuf,
    socket_path: PathBuf,
    state_path: PathBuf,
    started_at: String,
    started_instant: Instant,
    bus: EventBus,
    supervisor: Supervisor,
    log: Arc<LogWriter>,
    feed_trust: TrustStore,
    keys_source: &'static str,
    feed_transport: Arc<dyn Transport + Send + Sync>,
    feed_resolver: Arc<dyn HostResolver + Send + Sync>,
    web: Option<StaticWeb>,
    session: Option<SessionKind>,
    redaction: RedactionContext,
    shutdown: Arc<AtomicBool>,
}

impl ServerContext {
    fn redact(&self, message: &str) -> String {
        self.redaction.redact(message)
    }

    fn error_response(&self, status: u16, code: &str, message: impl AsRef<str>) -> HttpResponse {
        HttpResponse::error(status, code, self.redact(message.as_ref()))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DaemonInfo {
    pub pid: u32,
    pub http_host: String,
    pub http_port: u16,
    pub unix_socket: PathBuf,
    pub state_path: PathBuf,
    pub runtime_dir: PathBuf,
    pub data_dir: PathBuf,
    pub config_path: PathBuf,
    pub started_at: String,
}

struct CleanupState {
    _locks: InstanceLocks,
    socket_path: PathBuf,
    state_path: PathBuf,
}

/// Running daemon handle. Dropping the handle performs graceful shutdown.
pub struct Daemon {
    info: DaemonInfo,
    token: String,
    ctx: Arc<ServerContext>,
    shutdown_flag: Arc<AtomicBool>,
    shutdown_started: AtomicBool,
    accept_threads: Mutex<Vec<JoinHandle<()>>>,
    cleanup: Mutex<Option<CleanupState>>,
}

fn generate_token() -> Result<String, DaemonError> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|error| DaemonError::InvalidInput {
        code: "random_failed",
        message: format!("failed to obtain cryptographically secure random bytes: {error}"),
    })?;
    Ok(encode_hex(&bytes))
}

impl Daemon {
    /// Starts the daemon: validates loopback binding, acquires single-instance
    /// locks, binds HTTP + Unix socket, publishes the 0600 state file, and
    /// starts accept threads.
    pub fn start(options: DaemonOptions) -> Result<Self, DaemonError> {
        let ip = validate_loopback_bind(&options.listen_addr)?;
        let loaded_web = match &options.web_dir {
            Some(dir) => Some(StaticWeb::load(dir)?),
            None => None,
        };
        let xdg = XdgPaths::from_env()?;
        let config_path = absolutize_clean(
            &options
                .config_path
                .clone()
                .unwrap_or_else(|| xdg.config_file()),
        )?;
        ensure_parent_not_symlink(&config_path)?;
        ensure_regular_file_or_absent(&config_path)?;
        let data_dir =
            absolutize_clean(&options.data_dir.clone().unwrap_or_else(|| xdg.data_dir()))?;
        let runtime_dir = match &options.runtime_dir {
            Some(path) => absolutize_clean(path)?,
            None => {
                let base = xdg
                    .runtime_dir
                    .clone()
                    .ok_or_else(|| DaemonError::InvalidInput {
                        code: "missing_runtime_dir",
                        message:
                            "XDG_RUNTIME_DIR is not set; pass --runtime-dir or set XDG_RUNTIME_DIR"
                                .to_string(),
                    })?;
                absolutize_clean(&base.join("plin"))?
            }
        };
        ensure_private_dir(&runtime_dir)?;
        validate_dir_mode(&runtime_dir, 0o700)?;
        ensure_private_dir(&data_dir)?;
        let socket_path = runtime_dir.join("plind.sock");
        let state_path = runtime_dir.join("plind.json");

        let locks = acquire_locks(&runtime_dir, &data_dir)?;

        let token = generate_token()?;
        let web = loaded_web.map(|web| web.inject_token(&token));
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let redaction = RedactionContext::for_paths(
            home.as_deref(),
            Some(&config_path),
            Some(&data_dir),
            std::slice::from_ref(&token),
        );

        let feed_trust = match &options.keys_dir {
            Some(dir) => {
                let dir = absolutize_clean(dir)?;
                TrustStore::from_dir(&dir)?
            }
            None => TrustStore::from_embedded_production()?,
        };
        let keys_source = if options.keys_dir.is_some() {
            "configured-keys-dir"
        } else {
            "embedded-production"
        };
        let feed_transport: Arc<dyn Transport + Send + Sync> = match &options.feed_transport {
            Some(transport) => transport.clone(),
            None => Arc::new(HttpsTransport::new()),
        };
        let feed_resolver: Arc<dyn HostResolver + Send + Sync> = match &options.feed_resolver {
            Some(resolver) => resolver.clone(),
            None => Arc::new(SystemResolver),
        };

        let tcp_listener = TcpListener::bind((ip, options.listen_port))
            .map_err(|source| DaemonError::io(format!("{ip}:{}", options.listen_port), source))?;
        let local_addr: SocketAddr = tcp_listener
            .local_addr()
            .map_err(|source| DaemonError::io("tcp listener", source))?;
        let http_port = local_addr.port();
        tcp_listener
            .set_nonblocking(true)
            .map_err(|source| DaemonError::io("tcp listener", source))?;

        // Remove only a stale socket file while holding the runtime lock.
        match fs::symlink_metadata(&socket_path) {
            Ok(metadata) => {
                if metadata.file_type().is_socket() {
                    fs::remove_file(&socket_path)
                        .map_err(|source| DaemonError::io(&socket_path, source))?;
                } else {
                    return Err(DaemonError::forbidden(format!(
                        "refusing to replace non-socket path {}",
                        socket_path.display()
                    )));
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(&socket_path, source)),
        }
        let unix_listener = match UnixListener::bind(&socket_path) {
            Ok(listener) => listener,
            Err(source) => {
                return Err(DaemonError::io(&socket_path, source));
            }
        };
        if let Err(source) = fs::set_permissions(&socket_path, fs::Permissions::from_mode(0o600)) {
            let _ = fs::remove_file(&socket_path);
            return Err(DaemonError::io(&socket_path, source));
        }
        if let Err(source) = unix_listener.set_nonblocking(true) {
            let _ = fs::remove_file(&socket_path);
            return Err(DaemonError::io(&socket_path, source));
        }

        let started_at = now_rfc3339();
        let state_json = json!({
            "schema": 1,
            "pid": std::process::id(),
            "http_host": ip.to_string(),
            "http_port": http_port,
            "unix_socket": socket_path.to_string_lossy(),
            "token": token,
            "started_at": started_at,
            "plin_version": version(),
        });
        let mut state_bytes = match serde_json::to_vec_pretty(&state_json) {
            Ok(bytes) => bytes,
            Err(source) => {
                let _ = fs::remove_file(&socket_path);
                return Err(DaemonError::from(source));
            }
        };
        state_bytes.push(b'\n');
        if let Err(error) = write_file_atomic(&state_path, &state_bytes, 0o600) {
            let _ = fs::remove_file(&socket_path);
            return Err(error);
        }

        let bus = EventBus::new();
        let log = Arc::new(LogWriter::new(
            data_dir.join("logs").join("plind.log"),
            options.log_max_bytes,
            options.log_backups,
            redaction.clone(),
        ));
        let launch_context = LaunchContext {
            config_path: config_path.clone(),
            data_dir: data_dir.clone(),
            session: options.session,
            grace_period: options.grace_period,
            extra_env: options.launch_env.clone(),
            redaction_secrets: vec![token.clone()],
            checkpoint_hook: None,
        };
        let supervisor = Supervisor::new(launch_context, bus.clone());
        let shutdown = Arc::new(AtomicBool::new(false));
        let ctx = Arc::new(ServerContext {
            token: token.clone(),
            http_host: ip,
            http_port,
            bind_addr_str: ip.to_string(),
            config_path: config_path.clone(),
            data_dir: data_dir.clone(),
            runtime_dir: runtime_dir.clone(),
            socket_path: socket_path.clone(),
            state_path: state_path.clone(),
            started_at: started_at.clone(),
            started_instant: Instant::now(),
            bus,
            supervisor,
            log: log.clone(),
            feed_trust,
            keys_source,
            feed_transport,
            feed_resolver,
            web,
            session: options.session,
            redaction: redaction.clone(),
            shutdown: shutdown.clone(),
        });
        let web_root_for_log = ctx
            .web
            .as_ref()
            .map(|web| web.root().to_string_lossy().to_string());
        if let Err(error) = log.log(
            "info",
            "daemon.started",
            json!({
                "pid": std::process::id(),
                "http_host": ip.to_string(),
                "http_port": http_port,
                "unix_socket": socket_path.to_string_lossy(),
                "config_path": config_path.to_string_lossy(),
                "data_dir": data_dir.to_string_lossy(),
                "web_dir": web_root_for_log.as_deref(),
            }),
        ) {
            let _ = fs::remove_file(&state_path);
            let _ = fs::remove_file(&socket_path);
            return Err(error);
        }

        let mut accept_threads = Vec::new();
        let tcp_ctx = ctx.clone();
        let tcp_flag = shutdown.clone();
        match thread::Builder::new()
            .name("plind-http".to_string())
            .spawn(move || accept_tcp_loop(tcp_listener, tcp_ctx, tcp_flag))
        {
            Ok(handle) => accept_threads.push(handle),
            Err(source) => {
                let _ = fs::remove_file(&state_path);
                let _ = fs::remove_file(&socket_path);
                return Err(DaemonError::io("http accept thread", source));
            }
        }
        let unix_ctx = ctx.clone();
        let unix_flag = shutdown.clone();
        match thread::Builder::new()
            .name("plind-unix".to_string())
            .spawn(move || accept_unix_loop(unix_listener, unix_ctx, unix_flag))
        {
            Ok(handle) => accept_threads.push(handle),
            Err(source) => {
                shutdown.store(true, Ordering::SeqCst);
                for handle in accept_threads {
                    let _ = handle.join();
                }
                let _ = fs::remove_file(&state_path);
                let _ = fs::remove_file(&socket_path);
                return Err(DaemonError::io("unix accept thread", source));
            }
        }

        let info = DaemonInfo {
            pid: std::process::id(),
            http_host: ip.to_string(),
            http_port,
            unix_socket: socket_path.clone(),
            state_path: state_path.clone(),
            runtime_dir,
            data_dir,
            config_path,
            started_at,
        };
        Ok(Self {
            info,
            token,
            ctx,
            shutdown_flag: shutdown,
            shutdown_started: AtomicBool::new(false),
            accept_threads: Mutex::new(accept_threads),
            cleanup: Mutex::new(Some(CleanupState {
                _locks: locks,
                socket_path,
                state_path,
            })),
        })
    }

    pub fn info(&self) -> &DaemonInfo {
        &self.info
    }

    /// Returns the per-session bearer token. Callers must never log it; the
    /// daemon CLI only publishes it in the 0600 state file.
    pub fn session_token(&self) -> &str {
        &self.token
    }

    /// Gracefully cancels any active launch, stops listeners, removes the
    /// socket and state file, and releases single-instance locks.
    pub fn shutdown(&self) {
        if self.shutdown_started.swap(true, Ordering::SeqCst) {
            return;
        }
        self.shutdown_flag.store(true, Ordering::SeqCst);
        self.ctx.supervisor.shutdown();
        self.ctx.bus.close();
        let handles: Vec<JoinHandle<()>> = {
            let mut guard = self
                .accept_threads
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            std::mem::take(&mut *guard)
        };
        for handle in handles {
            let _ = handle.join();
        }
        let cleanup = self
            .cleanup
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take();
        if let Some(cleanup) = cleanup {
            let _ = fs::remove_file(&cleanup.state_path);
            let _ = fs::remove_file(&cleanup.socket_path);
            let _ = self
                .ctx
                .log
                .log("info", "daemon.stopped", json!({"pid": std::process::id()}));
            drop(cleanup);
        }
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn accept_tcp_loop(listener: TcpListener, ctx: Arc<ServerContext>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
                let conn_ctx = ctx.clone();
                let _ = thread::Builder::new()
                    .name("plind-conn".to_string())
                    .spawn(move || serve_connection(&mut stream, conn_ctx));
            }
            Err(source) if source.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(source) if source.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn accept_unix_loop(listener: UnixListener, ctx: Arc<ServerContext>, shutdown: Arc<AtomicBool>) {
    while !shutdown.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
                let conn_ctx = ctx.clone();
                let _ = thread::Builder::new()
                    .name("plind-unix-conn".to_string())
                    .spawn(move || serve_connection(&mut stream, conn_ctx));
            }
            Err(source) if source.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(source) if source.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => thread::sleep(Duration::from_millis(20)),
        }
    }
}

fn serve_connection<S: Read + Write>(stream: &mut S, ctx: Arc<ServerContext>) {
    let started = Instant::now();
    let (head, mut prefetched) = match read_head(stream) {
        Ok(value) => value,
        Err(HeadError::TooLarge) => {
            let response = ctx.error_response(
                431,
                "request_headers_too_large",
                "request headers exceed the daemon limit",
            );
            let _ = write_response(stream, &response);
            return;
        }
        Err(HeadError::BadRequest(message)) => {
            let response = ctx.error_response(400, "invalid_request", message);
            let _ = write_response(stream, &response);
            return;
        }
        Err(HeadError::Io(_)) => return,
    };

    if let Err(response) = validate_head(&ctx, &head) {
        let _ = write_response(stream, &response);
        let _ = ctx.log.log(
            "warn",
            "request.rejected",
            json!({
                "method": head.method,
                "path": head.path,
                "status": response.status,
                "duration_ms": started.elapsed().as_millis() as u64,
            }),
        );
        return;
    }

    let body_limit = body_limit_for(&head.path);
    if head.content_length > body_limit {
        let response = ctx.error_response(
            413,
            "payload_too_large",
            format!("request body exceeds the {body_limit}-byte limit"),
        );
        let _ = write_response(stream, &response);
        let _ = ctx.log.log(
            "warn",
            "request.rejected",
            json!({
                "method": head.method,
                "path": head.path,
                "status": response.status,
                "duration_ms": started.elapsed().as_millis() as u64,
            }),
        );
        return;
    }
    let body = match read_body(stream, &mut prefetched, head.content_length) {
        Ok(body) => body,
        Err(HeadError::BadRequest(message)) => {
            let response = ctx.error_response(400, "invalid_request", message);
            let _ = write_response(stream, &response);
            return;
        }
        Err(HeadError::Io(_)) | Err(HeadError::TooLarge) => return,
    };
    let request = Request { head, body };
    let method = request.head.method.clone();
    let path = request.head.path.clone();

    match dispatch(&ctx, &request) {
        RouteOutcome::Response(response) => {
            let status = response.status;
            let _ = write_response_with_body(stream, &response, method != "HEAD");
            let _ = ctx.log.log(
                if status >= 500 {
                    "error"
                } else if status >= 400 {
                    "warn"
                } else {
                    "info"
                },
                "http.request",
                json!({
                    "method": method,
                    "path": path,
                    "status": status,
                    "duration_ms": started.elapsed().as_millis() as u64,
                }),
            );
        }
        RouteOutcome::Sse { receiver, snapshot } => {
            let _ = ctx.log.log(
                "info",
                "http.request",
                json!({
                    "method": method,
                    "path": path,
                    "status": 200,
                    "stream": "sse",
                    "duration_ms": started.elapsed().as_millis() as u64,
                }),
            );
            serve_sse(stream, &ctx, receiver, snapshot);
        }
    }
}

fn body_limit_for(path: &str) -> usize {
    if path == "/api/v1/diagnostics/export" {
        MAX_DIAGNOSTICS_BODY_BYTES
    } else {
        MAX_JSON_BODY_BYTES
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut difference = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        difference |= a ^ b;
    }
    difference == 0
}

fn valid_host(host: &str, port: u16) -> bool {
    let host = host.trim();
    if host.is_empty()
        || host.len() > 255
        || host.contains('@')
        || host.contains('/')
        || host.contains(',')
        || host
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return false;
    }
    let (name, port_part) = if let Some(rest) = host.strip_prefix('[') {
        let Some(close) = rest.find(']') else {
            return false;
        };
        let name = &rest[..close];
        let after = &rest[close + 1..];
        let port_part = if after.is_empty() {
            None
        } else if let Some(value) = after.strip_prefix(':') {
            Some(value)
        } else {
            return false;
        };
        (format!("[{name}]"), port_part)
    } else if let Some((name, value)) = host.rsplit_once(':') {
        if name.contains(':') {
            return false;
        }
        (name.to_string(), Some(value))
    } else {
        (host.to_string(), None)
    };
    let name_ok = name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost") || name == "[::1]";
    if !name_ok {
        return false;
    }
    match port_part {
        None => true,
        Some(value) => value.parse::<u16>().ok() == Some(port),
    }
}

fn valid_origin(origin: &str, port: u16) -> bool {
    let origin = origin.trim();
    if origin.is_empty() || origin.eq_ignore_ascii_case("null") {
        return false;
    }
    let lower = origin.to_ascii_lowercase();
    if lower.contains(' ') || lower.contains(',') || lower.contains('@') || lower.contains('/') {
        // A valid origin has exactly scheme://host[:port] without a path; allow
        // the two slashes only as part of the scheme.
        if !(lower.starts_with("http://") && !lower[7..].contains('/')) {
            return false;
        }
    }
    let allowed = [
        format!("http://127.0.0.1:{port}"),
        format!("http://localhost:{port}"),
        format!("http://[::1]:{port}"),
    ];
    if allowed.iter().any(|candidate| candidate == &lower) {
        return true;
    }
    if port == 80 {
        let without_port = ["http://127.0.0.1", "http://localhost", "http://[::1]"];
        return without_port.iter().any(|candidate| candidate == &lower);
    }
    false
}

fn validate_head(ctx: &ServerContext, head: &RequestHead) -> Result<(), HttpResponse> {
    let host = head.header("host").ok_or_else(|| {
        ctx.error_response(
            403,
            "forbidden_host",
            "Host header must name a loopback host",
        )
    })?;
    if !valid_host(host, ctx.http_port) {
        return Err(ctx.error_response(
            403,
            "forbidden_host",
            "Host header must be 127.0.0.1, localhost, or [::1] with the daemon port",
        ));
    }
    if let Some(origin) = head.header("origin") {
        if !valid_origin(origin, ctx.http_port) {
            return Err(ctx.error_response(
                403,
                "forbidden_origin",
                "Origin header is not an allowed local daemon origin",
            ));
        }
    }
    if head.method == "OPTIONS" && head.path.starts_with("/api/") {
        return Err(method_not_allowed("GET, POST"));
    }
    let is_api_v1 = head.path.starts_with("/api/v1/");
    if is_api_v1 && head.path != "/api/v1/health" {
        let authorized = head
            .header("authorization")
            .and_then(|value| {
                let bytes = value.as_bytes();
                if bytes.len() > 7 && bytes[..7].eq_ignore_ascii_case(b"bearer ") {
                    Some(&value[7..])
                } else {
                    None
                }
            })
            .is_some_and(|candidate| constant_time_eq(candidate.as_bytes(), ctx.token.as_bytes()));
        if !authorized {
            return Err(ctx.error_response(
                401,
                "unauthorized",
                "Authorization header is missing or invalid",
            ));
        }
    }
    let state_changing = matches!(head.method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE");
    if state_changing && head.path.starts_with("/api/") {
        let content_type_ok = head
            .header("content-type")
            .and_then(|value| value.split(';').next())
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"));
        if !content_type_ok {
            return Err(ctx.error_response(
                415,
                "unsupported_media_type",
                "state-changing requests require Content-Type: application/json",
            ));
        }
        if head.header("x-plin-csrf") != Some("1") {
            return Err(ctx.error_response(
                403,
                "csrf_required",
                "state-changing requests require X-Plin-CSRF: 1",
            ));
        }
    }
    Ok(())
}

enum RouteOutcome {
    Response(HttpResponse),
    Sse {
        receiver: Receiver<EventEnvelope>,
        snapshot: Value,
    },
}

fn dispatch(ctx: &Arc<ServerContext>, request: &Request) -> RouteOutcome {
    let method = request.head.method.as_str();
    let path = request.head.path.as_str();
    let response = match (method, path) {
        ("GET", "/api/v1/health") => HttpResponse::value(200, json!({"status": "ok"})),
        ("GET", "/api/v1/status") => HttpResponse::value(200, status_value(ctx)),
        ("GET", "/api/v1/profiles") => HttpResponse::value(200, profiles_value(ctx)),
        ("POST", "/api/v1/launch") => {
            match parse_body::<LaunchRequest>(ctx, &request.body, false) {
                Ok(launch_request) => match ctx.supervisor.start(launch_request) {
                    Ok(AcceptedLaunch { launch_id, state }) => {
                        HttpResponse::value(202, json!({"launch_id": launch_id, "state": state}))
                    }
                    Err(error) => launch_error_response(ctx, error),
                },
                Err(response) => response,
            }
        }
        ("GET", "/api/v1/launch") => {
            let list = ctx.supervisor.list();
            let last = ctx.supervisor.last_report();
            HttpResponse::value(
                200,
                json!({
                    "active": list.active,
                    "history": list.history,
                    "last_report": last,
                    "history_count": ctx.supervisor.history_count(),
                }),
            )
        }
        ("POST", "/api/v1/launch/cancel") => {
            match parse_body::<EmptyRequest>(ctx, &request.body, true) {
                Ok(_) => match ctx.supervisor.cancel(None) {
                    Ok(response) => HttpResponse::json(200, &response),
                    Err(error) => launch_error_response(ctx, error),
                },
                Err(response) => response,
            }
        }
        ("GET", "/api/v1/events") => {
            if let Some(receiver) = ctx.bus.subscribe() {
                let snapshot = sse_snapshot(ctx);
                return RouteOutcome::Sse { receiver, snapshot };
            }
            HttpResponse::error(503, "shutting_down", "daemon is shutting down")
        }
        ("GET", "/api/v1/feed") => match feed_status_value(ctx) {
            Ok(value) => HttpResponse::value(200, value),
            Err(error) => feed_error_response(ctx, error),
        },
        ("POST", "/api/v1/feed/enable") => {
            match parse_body::<FeedEnableRequest>(ctx, &request.body, false) {
                Ok(body) => {
                    let store = FeedStore::new(&ctx.data_dir);
                    match store.enable(body.accept_policy, body.automation) {
                        Ok(state) => {
                            let _ = ctx.bus.publish(
                                "feed.enabled",
                                json!({
                                    "enabled": state.enabled,
                                    "automation_enabled": state.automation_enabled,
                                    "policy_accepted": state.policy_accepted,
                                }),
                            );
                            match feed_status_value(ctx) {
                                Ok(value) => HttpResponse::value(200, value),
                                Err(error) => feed_error_response(ctx, error),
                            }
                        }
                        Err(error) => feed_error_response(ctx, error),
                    }
                }
                Err(response) => response,
            }
        }
        ("POST", "/api/v1/feed/disable") => {
            match parse_body::<EmptyRequest>(ctx, &request.body, true) {
                Ok(_) => {
                    let store = FeedStore::new(&ctx.data_dir);
                    match store.disable() {
                        Ok(state) => {
                            let _ = ctx.bus.publish(
                                "feed.disabled",
                                json!({
                                    "enabled": state.enabled,
                                    "automation_enabled": state.automation_enabled,
                                }),
                            );
                            match feed_status_value(ctx) {
                                Ok(value) => HttpResponse::value(200, value),
                                Err(error) => feed_error_response(ctx, error),
                            }
                        }
                        Err(error) => feed_error_response(ctx, error),
                    }
                }
                Err(response) => response,
            }
        }
        ("POST", "/api/v1/feed/validate") => {
            match parse_body::<FeedValidateRequest>(ctx, &request.body, false) {
                Ok(body) => {
                    let limits = Limits::default();
                    let policy = NetworkPolicy::production();
                    match load_verified_manifest(
                        &body.manifest_path,
                        &ctx.feed_trust,
                        &policy,
                        &limits,
                    ) {
                        Ok(verified) => {
                            let installed = FeedStore::new(&ctx.data_dir)
                                .installed()
                                .unwrap_or_default()
                                .entries;
                            let entry_summaries: Vec<Value> = verified
                                .feed
                                .entries
                                .iter()
                                .map(|entry| feed_entry_summary(entry, installed.get(&entry.id)))
                                .collect();
                            HttpResponse::value(
                                200,
                                json!({
                                    "valid": true,
                                    "manifest_path": body.manifest_path,
                                    "feed_id": verified.feed.feed_id,
                                    "feed_version": verified.feed.feed_version,
                                    "generated_at": verified.feed.generated_at,
                                    "entries": verified.feed.entries.len(),
                                    "entry_summaries": entry_summaries,
                                    "manifest_sha256": verified.manifest_sha256,
                                    "signatures": verified.feed.signatures.iter().map(|signature| json!({
                                        "key_id": signature.key_id,
                                        "algorithm": signature.algorithm,
                                    })).collect::<Vec<_>>(),
                                }),
                            )
                        }
                        Err(error) => feed_error_response(ctx, error),
                    }
                }
                Err(response) => response,
            }
        }
        ("POST", "/api/v1/feed/install") => {
            match parse_body::<FeedInstallRequest>(ctx, &request.body, false) {
                Ok(body) => {
                    if let Err(error) = validate_identifier_text("entry_id", &body.entry_id) {
                        HttpResponse::error(400, "invalid_request", ctx.redact(&error.to_string()))
                    } else {
                        let store = FeedStore::new(&ctx.data_dir);
                        let policy = NetworkPolicy::production();
                        let limits = Limits::default();
                        let download = DownloadContext::new(
                            &policy,
                            &limits,
                            ctx.feed_resolver.as_ref(),
                            ctx.feed_transport.as_ref(),
                        );
                        match store.install(
                            &body.manifest_path,
                            &body.entry_id,
                            &download,
                            &ctx.feed_trust,
                            body.auto,
                        ) {
                            Ok(outcome) => {
                                let _ = ctx.bus.publish(
                                    "feed.installed",
                                    json!({
                                        "entry_id": outcome.entry_id,
                                        "feed_id": outcome.feed_id,
                                        "feed_version": outcome.feed_version,
                                        "version": outcome.version,
                                        "filename": outcome.filename,
                                        "license": outcome.license,
                                        "attribution": outcome.attribution,
                                        "sha256": outcome.sha256,
                                        "size_bytes": outcome.size_bytes,
                                        "installed_at": outcome.installed_at,
                                        "path": outcome.path,
                                        "provenance_path": outcome.provenance_path,
                                    }),
                                );
                                let mut value =
                                    serde_json::to_value(&outcome).unwrap_or_else(|_| json!({}));
                                if let Some(object) = value.as_object_mut() {
                                    object.insert("installed".to_string(), json!(true));
                                }
                                HttpResponse::value(200, value)
                            }
                            Err(error) => feed_error_response(ctx, error),
                        }
                    }
                }
                Err(response) => response,
            }
        }
        ("GET", "/api/v1/diagnostics") => {
            let context = DiagnosticsContext {
                config_path: ctx.config_path.clone(),
                data_dir: ctx.data_dir.clone(),
                session: ctx.session,
                extra_secrets: vec![ctx.token.clone()],
            };
            match diagnostics_summary(&context) {
                Ok(summary) => HttpResponse::json(200, &summary),
                Err(error) => {
                    HttpResponse::error(500, "diagnostics_failed", ctx.redact(&error.to_string()))
                }
            }
        }
        ("POST", "/api/v1/diagnostics/export") => {
            match parse_body::<EmptyRequest>(ctx, &request.body, true) {
                Ok(_) => {
                    let context = DiagnosticsContext {
                        config_path: ctx.config_path.clone(),
                        data_dir: ctx.data_dir.clone(),
                        session: ctx.session,
                        extra_secrets: vec![ctx.token.clone()],
                    };
                    match export_diagnostics(&context, None) {
                        Ok(export) => {
                            let _ = ctx.bus.publish(
                                "diagnostics.exported",
                                json!({
                                    "path": export.path,
                                    "sha256": export.sha256,
                                    "size_bytes": export.size_bytes,
                                    "created_at": export.created_at,
                                }),
                            );
                            let value = serde_json::to_value(&export)
                                .unwrap_or_else(|_| json!({"error": "encode"}));
                            HttpResponse::value(200, value)
                        }
                        Err(error) => HttpResponse::error(
                            500,
                            "diagnostics_failed",
                            ctx.redact(&error.to_string()),
                        ),
                    }
                }
                Err(response) => response,
            }
        }
        (method, path) if path.starts_with("/api/v1/launch/") && path.ends_with("/cancel") => {
            if method != "POST" {
                return RouteOutcome::Response(method_not_allowed("POST"));
            }
            let id = &path["/api/v1/launch/".len()..path.len() - "/cancel".len()];
            if id.is_empty() || id.contains('/') {
                HttpResponse::error(404, "not_found", "route not found")
            } else {
                match parse_body::<EmptyRequest>(ctx, &request.body, true) {
                    Ok(_) => match ctx.supervisor.cancel(Some(id)) {
                        Ok(response) => HttpResponse::json(200, &response),
                        Err(error) => launch_error_response(ctx, error),
                    },
                    Err(response) => response,
                }
            }
        }
        ("GET", path) if path.starts_with("/api/v1/launch/") => {
            let id = &path["/api/v1/launch/".len()..];
            if id.is_empty() || id.contains('/') {
                HttpResponse::error(404, "not_found", "route not found")
            } else {
                match ctx.supervisor.get(id) {
                    Ok(Some(report)) => HttpResponse::value(
                        200,
                        serde_json::to_value(report).unwrap_or(Value::Null),
                    ),
                    Ok(None) => HttpResponse::error(
                        404,
                        "launch_not_found",
                        format!("launch `{id}` was not found"),
                    ),
                    Err(error) => {
                        HttpResponse::error(500, "internal_error", ctx.redact(&error.to_string()))
                    }
                }
            }
        }
        _ => {
            if !path.starts_with("/api/") {
                if let Some(web) = &ctx.web {
                    return RouteOutcome::Response(web.handle(method, path));
                }
            }
            if is_known_path_other_method(path) {
                method_not_allowed("GET/POST")
            } else {
                HttpResponse::error(404, "not_found", "route not found")
            }
        }
    };
    RouteOutcome::Response(response)
}

fn method_not_allowed(allow: &str) -> HttpResponse {
    let mut response = HttpResponse::error(
        405,
        "method_not_allowed",
        "HTTP method is not allowed for this route",
    );
    response
        .headers
        .push(("Allow".to_string(), allow.to_string()));
    response
}

fn is_known_path_other_method(path: &str) -> bool {
    matches!(
        path,
        "/api/v1/health"
            | "/api/v1/status"
            | "/api/v1/profiles"
            | "/api/v1/launch"
            | "/api/v1/events"
            | "/api/v1/feed"
            | "/api/v1/feed/enable"
            | "/api/v1/feed/disable"
            | "/api/v1/feed/validate"
            | "/api/v1/feed/install"
            | "/api/v1/diagnostics"
            | "/api/v1/diagnostics/export"
    ) || path.starts_with("/api/v1/launch/")
}

fn parse_body<T: DeserializeOwned>(
    ctx: &ServerContext,
    body: &[u8],
    allow_empty: bool,
) -> Result<T, HttpResponse> {
    let trimmed = body
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .is_some();
    let source: &[u8] = if !trimmed {
        if allow_empty {
            b"{}"
        } else {
            return Err(ctx.error_response(
                400,
                "invalid_request",
                "request body must be a JSON object",
            ));
        }
    } else {
        body
    };
    serde_json::from_slice::<T>(source).map_err(|error| {
        ctx.error_response(
            400,
            "invalid_request",
            format!("invalid JSON request body: {error}"),
        )
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyRequest {}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedEnableRequest {
    #[serde(default)]
    accept_policy: bool,
    #[serde(default)]
    automation: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedValidateRequest {
    manifest_path: PathBuf,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedInstallRequest {
    manifest_path: PathBuf,
    entry_id: String,
    #[serde(default)]
    auto: bool,
}

fn launch_error_response(ctx: &ServerContext, error: DaemonError) -> HttpResponse {
    match error {
        DaemonError::Conflict { message } => {
            let code = if message.contains("no active launch") {
                "no_active_launch"
            } else if message.contains("no longer active") {
                "launch_not_active"
            } else {
                "launch_busy"
            };
            HttpResponse::error(409, code, ctx.redact(&message))
        }
        DaemonError::NotFound { message } => {
            HttpResponse::error(404, "launch_not_found", ctx.redact(&message))
        }
        DaemonError::InvalidInput { code, message } => {
            HttpResponse::error(400, code, ctx.redact(&message))
        }
        other => {
            let code = other.kind();
            let status = match other {
                DaemonError::Forbidden { .. } => 403,
                DaemonError::Plin(_) | DaemonError::Config(_) | DaemonError::Resolve(_) => 400,
                _ => 500,
            };
            HttpResponse::error(status, code, ctx.redact(&other.to_string()))
        }
    }
}

fn feed_error_response(ctx: &ServerContext, error: FeedError) -> HttpResponse {
    let code = error.kind();
    let status = match &error {
        FeedError::FeedDisabled
        | FeedError::AutomationDisabled
        | FeedError::FeedBusy { .. }
        | FeedError::DestinationExists { .. }
        | FeedError::FeedVersionRollback { .. }
        | FeedError::FeedVersionConflict { .. }
        | FeedError::VersionNotGreater { .. } => 409,
        FeedError::EntryNotInstalled { .. } | FeedError::EntryNotFound { .. } => 404,
        FeedError::Transport { .. } | FeedError::DnsResolution { .. } => 502,
        FeedError::Io { source, .. } if source.kind() == io::ErrorKind::NotFound => 400,
        FeedError::InvalidState { .. } | FeedError::Io { .. } | FeedError::Core(_) => 500,
        _ => 400,
    };
    HttpResponse::error(status, code, ctx.redact(&error.to_string()))
}

fn feed_entry_summary(entry: &FeedEntry, installed: Option<&InstalledEntry>) -> Value {
    let mut value = serde_json::to_value(entry).unwrap_or(Value::Null);
    if let Some(object) = value.as_object_mut() {
        object.insert("installed".to_string(), json!(installed.is_some()));
        object.insert(
            "installed_version".to_string(),
            json!(installed.map(|item| item.version.clone())),
        );
    }
    value
}

fn installed_entry_value(store: &FeedStore, entry: &InstalledEntry) -> Value {
    let provenance_path = store.provenance_path(&entry.entry_id);
    let mut value = serde_json::to_value(entry).unwrap_or(Value::Null);
    let Some(object) = value.as_object_mut() else {
        return value;
    };
    object.insert(
        "provenance_path".to_string(),
        json!(provenance_path.to_string_lossy().to_string()),
    );
    let Ok(bytes) = read_file_strict(&provenance_path) else {
        return value;
    };
    let Ok(provenance) = serde_json::from_slice::<ProvenanceRecord>(&bytes) else {
        return value;
    };
    let Ok(provenance_value) = serde_json::to_value(&provenance) else {
        return value;
    };
    if let Some(provenance_object) = provenance_value.as_object() {
        for key in [
            "authors",
            "license_url",
            "evidence_url",
            "source_url",
            "download_url",
            "rom_free",
            "automation_allowed",
            "redistribution_allowed",
            "third_party_assets_cleared",
            "compatibility",
            "files",
        ] {
            if let Some(field) = provenance_object.get(key) {
                object.insert(key.to_string(), field.clone());
            }
        }
    }
    value
}

fn feed_status_value(ctx: &ServerContext) -> Result<Value, FeedError> {
    let store = FeedStore::new(&ctx.data_dir);
    let status = store.status()?;
    let installed: Vec<Value> = status
        .installed
        .iter()
        .map(|entry| installed_entry_value(&store, entry))
        .collect();
    Ok(json!({
        "schema": 1,
        "data_dir": ctx.data_dir,
        "enabled": status.enabled,
        "automation_enabled": status.automation_enabled,
        "policy_accepted": status.policy_accepted,
        "accepted_policy_at": status.accepted_policy_at,
        "accepted_feed_versions": status.last_feeds,
        "installed": installed,
        "installed_count": status.installed.len(),
        "trusted_keys": ctx.feed_trust.keys_info(),
        "keys_source": ctx.keys_source,
    }))
}

fn config_load_info(ctx: &ServerContext) -> (Option<Config>, Value) {
    let exists = fs::symlink_metadata(&ctx.config_path).is_ok();
    match Config::load_strict(&ctx.config_path) {
        Ok(config) => {
            let value = json!({
                "path": ctx.config_path,
                "exists": true,
                "valid": true,
                "default_profile": config.preferences.default_profile,
            });
            (Some(config), value)
        }
        Err(error) => {
            let missing = matches!(
                &error,
                plin_config::ConfigError::Io { source, .. }
                    if source.kind() == io::ErrorKind::NotFound
            );
            let value = json!({
                "path": ctx.config_path,
                "exists": exists,
                "valid": false,
                "default_profile": null,
                "error": {
                    "kind": error.kind(),
                    "message": ctx.redact(&error.to_string()),
                    "missing": missing,
                },
            });
            (None, value)
        }
    }
}

fn profile_display_value(display: &plin_config::DisplayConfig) -> Value {
    json!({
        "id": display.id,
        "connector_hint": display.connector_hint,
        "role": display.role,
        "mode": display.mode,
        "fullscreen": display.fullscreen,
        "output_mode": display.output_mode,
        "rect": display.rect,
        "scale": display.scale,
        "os_rotation": display.os_rotation,
        "render_rotation": display.render_rotation,
    })
}

fn profile_values(config: &Config) -> Vec<Value> {
    config
        .profiles
        .iter()
        .map(|(name, profile)| {
            json!({
                "name": name,
                "default": name == &config.preferences.default_profile,
                "match_displays": profile.match_displays,
                "match_displays_count": profile.match_displays.len(),
                "displays": profile.displays.iter().map(profile_display_value).collect::<Vec<_>>(),
                "display_count": profile.displays.len(),
                "role_summary": profile.displays.iter().map(|display| json!({
                    "role": display.role,
                    "connector_hint": display.connector_hint,
                })).collect::<Vec<_>>(),
                "audio": {
                    "playfield_sink": profile.audio.playfield_sink,
                    "backglass_sink": profile.audio.backglass_sink,
                    "playfield_mode": profile.audio.playfield_mode,
                    "haptic_sink": profile.audio.haptic_sink,
                    "volume": profile.audio.volume,
                },
                "input": {
                    "controller_profile": profile.input.controller_profile,
                    "use_steam_input": profile.input.use_steam_input,
                    "nudge": profile.input.nudge,
                },
                "dof": {
                    "enabled": profile.dof.enabled,
                    "safety_all_off_on_exit": profile.dof.safety_all_off_on_exit,
                },
                "table_override_count": profile.tables.len(),
            })
        })
        .collect()
}

fn profiles_value(ctx: &ServerContext) -> Value {
    let (config, config_info) = config_load_info(ctx);
    let profiles = config.as_ref().map(profile_values).unwrap_or_default();
    json!({
        "schema": 1,
        "config_path": ctx.config_path,
        "valid": config.is_some(),
        "config": config_info,
        "default_profile": config.as_ref().map(|config| config.preferences.default_profile.clone()),
        "profiles": profiles,
    })
}

fn status_value(ctx: &ServerContext) -> Value {
    let (config, config_info) = config_load_info(ctx);
    let profiles = config.as_ref().map(profile_values).unwrap_or_default();
    let runtime_store = RuntimeStore::new(ctx.data_dir.join("runtimes"));
    let active_runtime = runtime_store.active().ok().flatten();
    let installed_runtimes = runtime_store.list_installed().unwrap_or_default();
    let runtime_error = runtime_store
        .active()
        .err()
        .map(|error| ctx.redact(&error.to_string()));
    let feed = match FeedStore::new(&ctx.data_dir).status() {
        Ok(status) => json!({
            "enabled": status.enabled,
            "automation_enabled": status.automation_enabled,
            "policy_accepted": status.policy_accepted,
            "installed_count": status.installed.len(),
            "accepted_feed_versions": status.last_feeds,
        }),
        Err(error) => json!({
            "enabled": false,
            "error": {
                "kind": error.kind(),
                "message": ctx.redact(&error.to_string()),
            }
        }),
    };
    let launch_list = ctx.supervisor.list();
    let last_report = ctx.supervisor.last_report();
    json!({
        "schema": 1,
        "status": "ok",
        "version": version(),
        "pid": std::process::id(),
        "uptime_seconds": ctx.started_instant.elapsed().as_secs(),
        "config": config_info,
        "profiles": profiles,
        "default_profile": config.as_ref().map(|config| config.preferences.default_profile.clone()),
        "session": {
            "http_host": ctx.bind_addr_str,
            "listen_addr": ctx.http_host.to_string(),
            "http_port": ctx.http_port,
            "runtime_dir": ctx.runtime_dir,
            "unix_socket": ctx.socket_path,
            "state_file": ctx.state_path,
            "started_at": ctx.started_at,
            "transports": ["http", "unix"],
            "auth": "bearer",
            "pid": std::process::id(),
        },
        "runtime": {
            "configured_id": config.as_ref().map(|config| config.runtime.id.clone()),
            "active_id": active_runtime,
            "installed": installed_runtimes,
            "installed_count": installed_runtimes.len(),
            "error": runtime_error,
        },
        "feed": feed,
        "launch": {
            "active": launch_list.active,
            "last_report": last_report,
            "history_count": ctx.supervisor.history_count(),
        },
        "web_ui": {
            "enabled": ctx.web.is_some(),
        },
    })
}

fn sse_snapshot(ctx: &ServerContext) -> Value {
    let feed = match FeedStore::new(&ctx.data_dir).status() {
        Ok(status) => json!({
            "enabled": status.enabled,
            "automation_enabled": status.automation_enabled,
            "policy_accepted": status.policy_accepted,
            "installed_count": status.installed.len(),
        }),
        Err(error) => json!({
            "enabled": false,
            "error": {
                "kind": error.kind(),
                "message": ctx.redact(&error.to_string()),
            }
        }),
    };
    let launch = ctx.supervisor.list();
    json!({
        "schema": 1,
        "plin_version": version(),
        "timestamp": now_rfc3339(),
        "launch": {
            "active": launch.active,
            "last_report": ctx.supervisor.last_report(),
            "history": launch.history,
        },
        "feed": feed,
    })
}

fn serve_sse<S: Write>(
    stream: &mut S,
    ctx: &ServerContext,
    receiver: Receiver<EventEnvelope>,
    snapshot: Value,
) {
    if write_sse_headers(stream).is_err() {
        return;
    }
    let hello = json!({
        "id": 0,
        "type": "hello",
        "timestamp": now_rfc3339(),
        "data": snapshot,
    });
    if write_sse_event(stream, 0, "hello", &hello).is_err() {
        return;
    }
    loop {
        if ctx.shutdown.load(Ordering::SeqCst) {
            break;
        }
        match receiver.recv_timeout(Duration::from_millis(1500)) {
            Ok(event) => {
                let value = serde_json::to_value(&event).unwrap_or(Value::Null);
                if write_sse_event(stream, event.id, &event.event_type, &value).is_err() {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if write_sse_comment(stream, "keep-alive").is_err() {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

/// Validates and launches a request using the shared supervisor from a CLI
/// context without starting the HTTP daemon.
pub fn run_supervisor_blocking(
    context: &LaunchContext,
    request: &LaunchRequest,
    cancel: &crate::supervisor::CancelFlag,
) -> Result<crate::supervisor::LaunchReport, DaemonError> {
    validate_launch_request(request)?;
    crate::supervisor::run_launch_blocking(context, request, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_origin_validation_matches_loopback_contract() {
        assert!(valid_host("127.0.0.1:4321", 4321));
        assert!(valid_host("127.0.0.1", 4321));
        assert!(valid_host("localhost:4321", 4321));
        assert!(valid_host("LOCALHOST", 4321));
        assert!(valid_host("[::1]:4321", 4321));
        assert!(valid_host("[::1]", 4321));
        for bad in [
            "evil.example:4321",
            "127.0.0.1:9999",
            "127.0.0.1.evil.example",
            "localhost.evil",
            "127.0.0.1@evil.example",
            "10.0.0.1:4321",
            "[::1]:9999",
            "",
        ] {
            assert!(!valid_host(bad, 4321), "{bad} should be rejected");
        }
        assert!(valid_origin("http://127.0.0.1:4321", 4321));
        assert!(valid_origin("http://localhost:4321", 4321));
        assert!(valid_origin("http://[::1]:4321", 4321));
        assert!(valid_origin("HTTP://LOCALHOST:4321", 4321));
        for bad in [
            "null",
            "https://localhost:4321",
            "http://evil.example:4321",
            "http://localhost:4321/path",
            "http://localhost:9999",
            "*",
            "http://localhost:4321 http://evil.example",
            "",
        ] {
            assert!(!valid_origin(bad, 4321), "{bad} should be rejected");
        }
    }

    #[test]
    fn token_comparison_is_exact() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"abcd"));
    }

    #[test]
    fn default_options_do_not_expose_test_hooks() {
        let options = DaemonOptions::default();
        assert!(options.feed_transport.is_none());
        assert!(options.feed_resolver.is_none());
        assert!(options.keys_dir.is_none());
        assert!(options.listen_port == 0);
        assert_eq!(options.listen_addr, "127.0.0.1");
    }
}
