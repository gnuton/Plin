//! Launch state machine, supervised fake/real engine execution, and history.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use plin_config::{resolve_profile, resolve_table, Config, LaunchOverrides, TableOverrides};
use plin_core::{TableId, XdgPaths};
use plin_display::{detect_session_from_env, generate_display_artifacts, SessionKind};
use plin_runtime::validate_runtime_id;
use plin_vpx::{select_adapter, VpxSessionKind};
use rustix::process::{kill_process_group, test_kill_process_group, Pid, Signal};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::DaemonError;
use crate::events::EventBus;
use crate::redact::RedactionContext;
use crate::util::{
    absolutize_clean, create_new_file, encode_hex, ensure_parent_not_symlink, ensure_private_dir,
    ensure_regular_file_or_absent, is_safe_archive_name, now_rfc3339, unique_suffix,
    validate_identifier_text, write_file_atomic,
};

pub const LAUNCH_SCHEMA: u32 = 1;
pub const DEFAULT_GRACE_PERIOD: Duration = Duration::from_secs(5);
pub const MAX_HISTORY: usize = 50;
pub const DEFAULT_TIMEOUT_MS: u64 = 0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LaunchState {
    Idle,
    Preflight,
    Prepare,
    Launch,
    Running,
    Cleanup,
    Return,
    Failed,
    Cancelled,
    TimedOut,
}

impl LaunchState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "IDLE",
            Self::Preflight => "PREFLIGHT",
            Self::Prepare => "PREPARE",
            Self::Launch => "LAUNCH",
            Self::Running => "RUNNING",
            Self::Cleanup => "CLEANUP",
            Self::Return => "RETURN",
            Self::Failed => "FAILED",
            Self::Cancelled => "CANCELLED",
            Self::TimedOut => "TIMED_OUT",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Return | Self::Failed | Self::Cancelled | Self::TimedOut
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StateTransition {
    pub state: LaunchState,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct LaunchArtifacts {
    pub runtime_ini: Option<PathBuf>,
    pub table_ini: Option<PathBuf>,
    pub layout_script: Option<PathBuf>,
    pub compositor_rules: Option<PathBuf>,
    pub placement_notes: Option<PathBuf>,
    pub argv_json: Option<PathBuf>,
    pub env_json: Option<PathBuf>,
    pub validation_report: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchReport {
    pub schema: u32,
    pub launch_id: String,
    pub state: LaunchState,
    pub success: bool,
    pub cancelled: bool,
    pub cancel_requested: bool,
    pub timed_out: bool,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub table_id: String,
    pub table_path: PathBuf,
    pub profile: String,
    pub runtime_id: String,
    pub adapter: String,
    pub session: String,
    #[serde(default)]
    pub session_fallback: bool,
    pub argv: Vec<String>,
    pub env_redacted: BTreeMap<String, String>,
    pub timeout_ms: Option<u64>,
    pub grace_ms: u64,
    pub generated_dir: Option<PathBuf>,
    pub artifacts: LaunchArtifacts,
    pub stdout_log: Option<PathBuf>,
    pub stderr_log: Option<PathBuf>,
    pub pid: Option<u32>,
    #[serde(default)]
    pub pgid: Option<u32>,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub error_summary: Option<String>,
    pub report_path: Option<PathBuf>,
    pub persistence_error: Option<String>,
    pub transitions: Vec<StateTransition>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LaunchSummary {
    pub launch_id: String,
    pub state: LaunchState,
    pub success: bool,
    pub cancelled: bool,
    pub timed_out: bool,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub table_id: String,
    pub table_path: PathBuf,
    pub profile: String,
    pub runtime_id: String,
    pub exit_code: Option<i32>,
    pub signal: Option<i32>,
    pub error_summary: Option<String>,
    pub report_path: Option<PathBuf>,
}

impl From<&LaunchReport> for LaunchSummary {
    fn from(report: &LaunchReport) -> Self {
        Self {
            launch_id: report.launch_id.clone(),
            state: report.state,
            success: report.success,
            cancelled: report.cancelled,
            timed_out: report.timed_out,
            started_at: report.started_at.clone(),
            finished_at: report.finished_at.clone(),
            table_id: report.table_id.clone(),
            table_path: report.table_path.clone(),
            profile: report.profile.clone(),
            runtime_id: report.runtime_id.clone(),
            exit_code: report.exit_code,
            signal: report.signal,
            error_summary: report.error_summary.clone(),
            report_path: report.report_path.clone(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchRequest {
    pub table_path: PathBuf,
    #[serde(default)]
    pub table_id: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub vpx_bin: Option<PathBuf>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub render_rotation: Option<u16>,
}

pub fn validate_launch_request(request: &LaunchRequest) -> Result<(), DaemonError> {
    let table = request
        .table_path
        .to_str()
        .ok_or_else(|| DaemonError::invalid("invalid_request", "table_path must be valid UTF-8"))?;
    validate_identifier_text("table_path", table)?;
    if let Some(table_id) = &request.table_id {
        TableId::parse(table_id).map_err(|error| {
            DaemonError::invalid("invalid_request", format!("table_id is invalid: {error}"))
        })?;
    }
    if let Some(profile) = &request.profile {
        validate_identifier_text("profile", profile)?;
    }
    if let Some(vpx_bin) = &request.vpx_bin {
        let value = vpx_bin.to_str().ok_or_else(|| {
            DaemonError::invalid("invalid_request", "vpx_bin must be valid UTF-8")
        })?;
        validate_identifier_text("vpx_bin", value)?;
    }
    if let Some(timeout_ms) = request.timeout_ms {
        if timeout_ms == 0 {
            return Err(DaemonError::invalid(
                "invalid_request",
                "timeout_ms must be greater than zero",
            ));
        }
    }
    if let Some(rotation) = request.render_rotation {
        if !matches!(rotation, 0 | 90 | 180 | 270) {
            return Err(DaemonError::invalid(
                "invalid_request",
                "render_rotation must be one of 0, 90, 180, or 270",
            ));
        }
    }
    Ok(())
}

/// Library-only deterministic observation hook for cancellation regression
/// tests. It is never set by the daemon API or CLI.
#[derive(Clone)]
pub struct LaunchCheckpointHook(Arc<dyn Fn(&str) + Send + Sync>);

impl LaunchCheckpointHook {
    pub fn new(function: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self(Arc::new(function))
    }

    fn call(&self, checkpoint: &str) {
        (self.0)(checkpoint);
    }
}

impl fmt::Debug for LaunchCheckpointHook {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("LaunchCheckpointHook")
    }
}

#[derive(Debug, Clone)]
pub struct LaunchContext {
    pub config_path: PathBuf,
    pub data_dir: PathBuf,
    pub session: Option<SessionKind>,
    pub grace_period: Duration,
    /// Additional launch-only environment variables (used by fake-VPX tests and
    /// adapter hints; production CLI leaves this empty).
    pub extra_env: BTreeMap<String, String>,
    pub redaction_secrets: Vec<String>,
    /// Library-only test hook invoked at early state checkpoints.
    #[doc(hidden)]
    pub checkpoint_hook: Option<LaunchCheckpointHook>,
}

impl LaunchContext {
    pub fn new(config_path: PathBuf, data_dir: PathBuf) -> Self {
        Self {
            config_path,
            data_dir,
            session: None,
            grace_period: DEFAULT_GRACE_PERIOD,
            extra_env: BTreeMap::new(),
            redaction_secrets: Vec::new(),
            checkpoint_hook: None,
        }
    }

    fn checkpoint(&self, name: &str) {
        if let Some(hook) = &self.checkpoint_hook {
            hook.call(name);
        }
    }
}

#[derive(Debug, Default)]
struct CancelInner {
    cancelled: AtomicBool,
    finished: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub struct CancelFlag {
    inner: Arc<CancelInner>,
}

impl CancelFlag {
    pub fn request(&self) {
        self.inner.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    pub fn mark_finished(&self) {
        self.inner.finished.store(true, Ordering::SeqCst);
    }

    pub fn is_finished(&self) -> bool {
        self.inner.finished.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone)]
pub enum LaunchProgress {
    State(LaunchState, LaunchReport),
    Completed(LaunchReport),
}

struct PreparedLaunch {
    effective: plin_config::EffectiveConfig,
    table_overrides: TableOverrides,
    table_id: TableId,
    table_path: PathBuf,
    profile: String,
    runtime_id: String,
    adapter_id: String,
    program_path: PathBuf,
    session: SessionKind,
    session_fallback: bool,
}

fn derive_table_id(table_path: &Path) -> TableId {
    let stem = table_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("table");
    let mut cleaned = String::new();
    for character in stem.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | ':') {
            cleaned.push(character);
        } else if !cleaned.ends_with('-') {
            cleaned.push('-');
        }
    }
    while cleaned.starts_with(['-', '_', '.', ':']) {
        cleaned.remove(0);
    }
    while cleaned.ends_with(['-', '_', '.', ':']) {
        cleaned.pop();
    }
    if cleaned.len() > 96 {
        cleaned.truncate(96);
    }
    if !cleaned.is_empty()
        && cleaned.len() <= TableId::MAX_LEN
        && !cleaned.contains("..")
        && TableId::parse(&cleaned).is_ok()
    {
        return TableId::parse(&cleaned).expect("validated table id");
    }
    let digest = encode_hex(&Sha256::digest(table_path.to_string_lossy().as_bytes()));
    TableId::parse(&format!("table-{}", &digest[..32])).expect("hash table id is valid")
}

fn validate_executable(path: &Path, label: &str) -> Result<PathBuf, DaemonError> {
    use std::os::unix::fs::PermissionsExt;
    let absolute = absolutize_clean(path)?;
    let metadata = fs::symlink_metadata(&absolute).map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            DaemonError::InvalidInput {
                code: "vpx_bin_missing",
                message: format!(
                    "{label} {} was not found; install and verify the runtime or pass --vpx-bin",
                    absolute.display()
                ),
            }
        } else {
            DaemonError::io(&absolute, source)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(DaemonError::forbidden(format!(
            "refusing symlinked {label} {}",
            absolute.display()
        )));
    }
    if !metadata.file_type().is_file() {
        return Err(DaemonError::invalid(
            "invalid_path",
            format!("{label} {} is not a regular file", absolute.display()),
        ));
    }
    if metadata.permissions().mode() & 0o111 == 0 {
        return Err(DaemonError::invalid(
            "vpx_bin_not_executable",
            format!(
                "{label} {} is not executable; fix file permissions",
                absolute.display()
            ),
        ));
    }
    Ok(absolute)
}

fn preflight(
    context: &LaunchContext,
    request: &LaunchRequest,
    report: &mut LaunchReport,
) -> Result<PreparedLaunch, DaemonError> {
    let data_dir = absolutize_clean(&context.data_dir)?;
    let table_path = absolutize_clean(&request.table_path)?;
    report.table_path = table_path.clone();
    ensure_parent_not_symlink(&table_path)?;
    let metadata = fs::symlink_metadata(&table_path).map_err(|source| {
        if source.kind() == io::ErrorKind::NotFound {
            DaemonError::InvalidInput {
                code: "table_not_found",
                message: format!(
                    "table file {} does not exist; check the table path",
                    table_path.display()
                ),
            }
        } else {
            DaemonError::io(&table_path, source)
        }
    })?;
    if metadata.file_type().is_symlink() {
        return Err(DaemonError::forbidden(format!(
            "refusing symlinked table file {}",
            table_path.display()
        )));
    }
    if !metadata.file_type().is_file() {
        return Err(DaemonError::invalid(
            "invalid_table_path",
            format!("table path {} is not a regular file", table_path.display()),
        ));
    }
    fs::File::open(&table_path).map_err(|source| DaemonError::InvalidInput {
        code: "table_unreadable",
        message: format!(
            "table file {} is not readable: {source}",
            table_path.display()
        ),
    })?;

    let config =
        Config::load_strict(&context.config_path).map_err(|error| DaemonError::InvalidInput {
            code: "invalid_config",
            message: format!(
                "failed to load configuration {}: {error}",
                context.config_path.display()
            ),
        })?;

    let profile_match =
        resolve_profile(&config, &[], request.profile.as_deref()).map_err(|error| {
            DaemonError::InvalidInput {
                code: "profile_resolution_failed",
                message: format!("cannot resolve display profile: {error}"),
            }
        })?;
    let profile = profile_match.profile;

    let table_id = match &request.table_id {
        Some(value) => TableId::parse(value)
            .map_err(|error| DaemonError::invalid("invalid_table_id", error.to_string()))?,
        None => derive_table_id(&table_path),
    };
    report.table_id = table_id.to_string();
    report.profile = profile.clone();

    let overrides = LaunchOverrides {
        render_rotation: request.render_rotation,
        ..LaunchOverrides::default()
    };
    let effective = resolve_table(&config, &profile, &table_id, &overrides).map_err(|error| {
        DaemonError::InvalidInput {
            code: "invalid_launch_overrides",
            message: format!("cannot resolve launch configuration: {error}"),
        }
    })?;

    let adapter =
        select_adapter(&effective.runtime.adapter).map_err(|error| DaemonError::InvalidInput {
            code: "unsupported_adapter",
            message: error.to_string(),
        })?;
    let runtime_id = effective.runtime.id.clone();
    validate_runtime_id(&runtime_id).map_err(|error| DaemonError::InvalidInput {
        code: "invalid_runtime_id",
        message: format!("invalid runtime.id in configuration: {error}"),
    })?;

    let program_path = match &request.vpx_bin {
        Some(path) => validate_executable(path, "VPX binary")?,
        None => {
            let candidate = data_dir
                .join("runtimes")
                .join(&runtime_id)
                .join("payload")
                .join("bin")
                .join("VPinballX_BGFX");
            validate_executable(&candidate, "VPX runtime binary").map_err(|error| match error {
                DaemonError::InvalidInput { code, message } if code == "vpx_bin_missing" => {
                    DaemonError::InvalidInput {
                        code,
                        message: format!(
                            "{message} (expected runtime `{runtime_id}` under {}); run `plin runtime verify` or pass an explicit vpx_bin",
                            data_dir.join("runtimes").join(&runtime_id).display()
                        ),
                    }
                }
                other => other,
            })?
        }
    };

    let (session, session_fallback) = resolve_session_with_headless_fallback(context.session)?;
    let table_overrides = config
        .profiles
        .get(&profile)
        .and_then(|profile| profile.tables.get(table_id.as_str()))
        .cloned()
        .unwrap_or_default();

    report.runtime_id = runtime_id.clone();
    report.adapter = adapter.id().to_string();
    report.session = session.as_str().to_string();
    report.session_fallback = session_fallback;

    Ok(PreparedLaunch {
        effective,
        table_overrides,
        table_id,
        table_path,
        profile,
        runtime_id,
        adapter_id: adapter.id().to_string(),
        program_path,
        session,
        session_fallback,
    })
}

/// Returns true when any recognized display/session environment hint is set.
pub(crate) fn has_display_env_hints() -> bool {
    [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_SESSION_TYPE",
        "XDG_CURRENT_DESKTOP",
        "XDG_SESSION_DESKTOP",
        "GAMESCOPE",
        "GAMESCOPE_WAYLAND_DISPLAY",
    ]
    .iter()
    .any(|key| {
        std::env::var_os(key)
            .map(|value| !value.is_empty())
            .unwrap_or(false)
    })
}

/// Resolves the session used for display artifacts and host plans.
///
/// When no display environment hints are present at all (headless CI/ssh with
/// fake VPX), the Tier 1 X11 layout is used and `session_fallback = true`. A
/// detected but unsupported session (for example GNOME Wayland) still fails
/// with an actionable error instead of being mislabeled as X11.
pub(crate) fn resolve_session_with_headless_fallback(
    override_session: Option<SessionKind>,
) -> Result<(SessionKind, bool), DaemonError> {
    if let Some(session) = override_session {
        return Ok((session, false));
    }
    let detected = detect_session_from_env();
    if detected != SessionKind::Unknown {
        return Ok((detected, false));
    }
    if !has_display_env_hints() {
        return Ok((SessionKind::X11, true));
    }
    Err(DaemonError::InvalidInput {
        code: "unsupported_session",
        message: "detected display session/compositor is unsupported (for example GNOME Wayland or a multi-display gamescope session); use X11 or a supported Tier 1/Tier 2 session (KWin single/validated multi-display, Hyprland, Sway, or single-display Gamescope) and do not claim unsupported placement".to_string(),
    })
}

struct StagingGuard {
    path: Option<PathBuf>,
}

impl StagingGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for StagingGuard {
    fn drop(&mut self) {
        if let Some(path) = self.path.take() {
            let _ = fs::remove_dir_all(path);
        }
    }
}

struct PreparedArtifacts {
    generated_dir: PathBuf,
    argv_report: Vec<String>,
    argv_os: Vec<OsString>,
    env: BTreeMap<String, String>,
    env_redacted: BTreeMap<String, String>,
    program_path: PathBuf,
}

fn write_artifact(dir: &Path, name: &str, bytes: &[u8], mode: u32) -> Result<PathBuf, DaemonError> {
    let path = dir.join(name);
    write_file_atomic(&path, bytes, mode)?;
    Ok(path)
}

fn prepare_artifacts(
    context: &LaunchContext,
    launch_id: &str,
    report: &mut LaunchReport,
    prepared: &PreparedLaunch,
) -> Result<PreparedArtifacts, DaemonError> {
    let data_dir = absolutize_clean(&context.data_dir)?;
    let adapter = select_adapter(&prepared.adapter_id)?;
    let session = prepared.session;
    let generated_root = data_dir.join("generated");
    ensure_private_dir(&generated_root)?;
    let final_dir = generated_root.join(launch_id);
    ensure_regular_file_or_absent(&final_dir)?;
    let staging_dir = generated_root.join(format!(".{launch_id}.tmp"));
    if fs::symlink_metadata(&staging_dir).is_ok() {
        return Err(DaemonError::conflict(format!(
            "staging directory {} already exists",
            staging_dir.display()
        )));
    }
    ensure_private_dir(&staging_dir)?;
    let mut guard = StagingGuard::new(staging_dir.clone());

    let runtime_ini_text = adapter.generate_runtime_ini(&prepared.effective)?;
    let table_ini_text =
        adapter.generate_table_delta_ini(&prepared.effective, &prepared.table_overrides)?;
    let display_artifacts = generate_display_artifacts(&prepared.effective, session)?;

    // Final paths are used in argv so the engine reads the post-rename files.
    let final_runtime_ini = final_dir.join("runtime.ini");
    let final_table_ini = final_dir.join("table.ini");
    let final_layout = display_artifacts
        .layout_script
        .as_ref()
        .map(|_| final_dir.join("x11-layout.sh"));
    let rules_name = match session {
        SessionKind::KWin => Some("kwin-rules.conf"),
        SessionKind::Hyprland => Some("hyprland-rules.conf"),
        SessionKind::Sway => Some("sway-rules.conf"),
        _ => None,
    };
    let final_rules = display_artifacts
        .compositor_rules
        .as_ref()
        .map(|_| final_dir.join(rules_name.unwrap_or("compositor-rules.conf")));
    let final_notes = display_artifacts
        .placement_notes
        .as_ref()
        .map(|_| final_dir.join("placement-notes.txt"));
    let final_argv_json = final_dir.join("argv.json");
    let final_env_json = final_dir.join("env.json");
    let final_validation = final_dir.join("validation-report.json");

    write_artifact(
        &staging_dir,
        "runtime.ini",
        runtime_ini_text.as_bytes(),
        0o644,
    )?;
    write_artifact(&staging_dir, "table.ini", table_ini_text.as_bytes(), 0o644)?;
    if let Some(content) = &display_artifacts.layout_script {
        write_artifact(&staging_dir, "x11-layout.sh", content.as_bytes(), 0o755)?;
    }
    if let (Some(content), Some(name)) = (&display_artifacts.compositor_rules, rules_name) {
        write_artifact(&staging_dir, name, content.as_bytes(), 0o644)?;
    }
    if let Some(content) = &display_artifacts.placement_notes {
        write_artifact(
            &staging_dir,
            "placement-notes.txt",
            content.as_bytes(),
            0o644,
        )?;
    }

    let vpx_session = match session {
        SessionKind::X11 => VpxSessionKind::X11,
        SessionKind::KWin => VpxSessionKind::KWin,
        SessionKind::Hyprland => VpxSessionKind::Hyprland,
        SessionKind::Sway => VpxSessionKind::Sway,
        SessionKind::Gamescope => VpxSessionKind::Gamescope,
        SessionKind::Unknown => VpxSessionKind::Unknown,
    };
    let spec = adapter.build_launch_spec(
        &prepared.table_path,
        &final_runtime_ini,
        &final_table_ini,
        vpx_session,
    );
    let mut env = spec.env.clone();
    let path_value = std::env::var("PATH")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".to_string());
    env.insert("PATH".to_string(), path_value);
    env.insert("PLIN_LAUNCH_ID".to_string(), launch_id.to_string());
    env.insert("PLIN_TABLE_ID".to_string(), prepared.table_id.to_string());
    env.insert("PLIN_PROFILE".to_string(), prepared.profile.clone());
    env.insert("PLIN_SESSION".to_string(), session.as_str().to_string());
    env.insert(
        "PLIN_GENERATED_DIR".to_string(),
        final_dir.to_string_lossy().to_string(),
    );
    env.insert(
        "PLIN_DATA_DIR".to_string(),
        data_dir.to_string_lossy().to_string(),
    );
    for (key, value) in &context.extra_env {
        env.insert(key.clone(), value.clone());
    }

    let home = std::env::var_os("HOME").map(PathBuf::from);
    let redaction = RedactionContext::for_paths(
        home.as_deref(),
        Some(&context.config_path),
        Some(&data_dir),
        &context.redaction_secrets,
    );
    let env_redacted: BTreeMap<String, String> = env
        .iter()
        .map(|(key, value)| (key.clone(), redaction.redact(value)))
        .collect();

    let mut argv_report = vec![prepared.program_path.to_string_lossy().to_string()];
    for arg in &spec.args {
        argv_report.push(arg.to_string_lossy().to_string());
    }
    let argv_json_bytes = {
        let mut bytes = serde_json::to_vec_pretty(&argv_report)?;
        bytes.push(b'\n');
        bytes
    };
    let env_json_bytes = {
        let mut bytes = serde_json::to_vec_pretty(&env_redacted)?;
        bytes.push(b'\n');
        bytes
    };
    write_artifact(&staging_dir, "argv.json", &argv_json_bytes, 0o644)?;
    write_artifact(&staging_dir, "env.json", &env_json_bytes, 0o644)?;

    let validation = json!({
        "schema": LAUNCH_SCHEMA,
        "launch_id": launch_id,
        "table_id": prepared.table_id,
        "table_path": prepared.table_path,
        "profile": prepared.profile,
        "runtime_id": prepared.runtime_id,
        "adapter": prepared.adapter_id,
        "session": session.as_str(),
        "session_fallback": prepared.session_fallback,
        "render_rotation": prepared.effective.view.render_rotation,
        "displays": prepared.effective.displays.iter().map(|display| json!({
            "id": display.id,
            "role": display.role,
            "connector_hint": display.connector_hint,
            "mode": display.mode,
            "fullscreen": display.fullscreen,
            "output_mode": display.output_mode,
            "render_rotation": display.render_rotation,
            "os_rotation": display.os_rotation,
        })).collect::<Vec<_>>(),
        "artifacts": {
            "runtime_ini": final_runtime_ini,
            "table_ini": final_table_ini,
            "layout_script": final_layout,
            "compositor_rules": final_rules,
            "placement_notes": final_notes,
            "argv_json": final_argv_json,
            "env_json": final_env_json,
        },
        "note": "Generated launch artifacts are preserved under the data directory for diagnostics; .info files are never written by Plin.",
    });
    let mut validation_bytes = serde_json::to_vec_pretty(&validation)?;
    validation_bytes.push(b'\n');
    write_artifact(
        &staging_dir,
        "validation-report.json",
        &validation_bytes,
        0o644,
    )?;

    fs::rename(&staging_dir, &final_dir).map_err(|source| DaemonError::io(&final_dir, source))?;
    guard.disarm();

    report.generated_dir = Some(final_dir);
    report.artifacts = LaunchArtifacts {
        runtime_ini: Some(final_runtime_ini),
        table_ini: Some(final_table_ini),
        layout_script: final_layout,
        compositor_rules: final_rules,
        placement_notes: final_notes,
        argv_json: Some(final_argv_json),
        env_json: Some(final_env_json),
        validation_report: Some(final_validation),
    };
    Ok(PreparedArtifacts {
        generated_dir: report.generated_dir.clone().expect("generated dir set"),
        argv_report,
        argv_os: spec.args,
        env,
        env_redacted,
        program_path: prepared.program_path.clone(),
    })
}

fn signal_group(pid: u32, signal: Signal) {
    if let Some(rust_pid) = Pid::from_raw(pid as i32) {
        let _ = kill_process_group(rust_pid, signal);
    }
}

fn group_exists(pid: u32) -> bool {
    Pid::from_raw(pid as i32)
        .map(|rust_pid| test_kill_process_group(rust_pid).is_ok())
        .unwrap_or(false)
}

fn wait_group_gone(pid: u32, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while group_exists(pid) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
}

fn cleanup_group_only(pid: u32, grace: Duration) {
    if !group_exists(pid) {
        return;
    }
    signal_group(pid, Signal::TERM);
    wait_group_gone(pid, grace);
    if group_exists(pid) {
        signal_group(pid, Signal::KILL);
        wait_group_gone(pid, Duration::from_secs(1));
    }
}

fn terminate_and_reap(child: &mut Child, pid: u32, grace: Duration) -> io::Result<ExitStatus> {
    signal_group(pid, Signal::TERM);
    let deadline = Instant::now() + grace;
    let mut status: Option<ExitStatus> = None;
    loop {
        if status.is_none() {
            if let Some(exited) = child.try_wait()? {
                status = Some(exited);
            }
        }
        let gone = !group_exists(pid);
        if status.is_some() && gone {
            break;
        }
        if Instant::now() >= deadline {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if group_exists(pid) {
        signal_group(pid, Signal::KILL);
    }
    if status.is_none() {
        status = Some(child.wait()?);
    }
    // Reap any remaining descendants after SIGKILL.
    wait_group_gone(pid, Duration::from_secs(1));
    Ok(status.expect("status is populated"))
}

struct ChildGuard {
    child: Option<Child>,
    pid: u32,
    grace: Duration,
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = terminate_and_reap(&mut child, self.pid, self.grace);
        }
    }
}

fn apply_transition(report: &mut LaunchReport, state: LaunchState) {
    report.state = state;
    report.transitions.push(StateTransition {
        state,
        timestamp: now_rfc3339(),
    });
}

fn transition<F>(report: &mut LaunchReport, state: LaunchState, observer: &mut F)
where
    F: FnMut(LaunchProgress),
{
    apply_transition(report, state);
    observer(LaunchProgress::State(state, report.clone()));
}

fn finish_report<F>(
    data_dir: &Path,
    report: &mut LaunchReport,
    final_state: LaunchState,
    cancel: &CancelFlag,
    observer: &mut F,
) where
    F: FnMut(LaunchProgress),
{
    if report.finished_at.is_none() {
        report.finished_at = Some(now_rfc3339());
    }
    apply_transition(report, final_state);
    persist_report(data_dir, report);
    cancel.mark_finished();
    observer(LaunchProgress::State(final_state, report.clone()));
    observer(LaunchProgress::Completed(report.clone()));
}

fn fail_early<F>(
    report: &mut LaunchReport,
    error: &DaemonError,
    redaction: &RedactionContext,
    observer: &mut F,
) where
    F: FnMut(LaunchProgress),
{
    report.error_summary = Some(redaction.redact(&error.to_string()));
    if report.state != LaunchState::Cleanup {
        transition(report, LaunchState::Cleanup, observer);
    }
}

fn early_cancel_if_requested<F>(
    data_dir: &Path,
    report: &mut LaunchReport,
    cancel: &CancelFlag,
    observer: &mut F,
) -> Option<LaunchReport>
where
    F: FnMut(LaunchProgress),
{
    if cancel.is_cancelled() {
        Some(finish_cancelled_early(data_dir, report, cancel, observer))
    } else {
        report.cancel_requested = cancel.is_cancelled();
        None
    }
}

fn finish_cancelled_early<F>(
    data_dir: &Path,
    report: &mut LaunchReport,
    cancel: &CancelFlag,
    observer: &mut F,
) -> LaunchReport
where
    F: FnMut(LaunchProgress),
{
    report.cancel_requested = true;
    report.cancelled = true;
    report.timed_out = false;
    report.success = false;
    report.error_summary = Some("launch cancelled by request".to_string());
    if report.state != LaunchState::Cleanup {
        transition(report, LaunchState::Cleanup, observer);
    }
    finish_report(data_dir, report, LaunchState::Cancelled, cancel, observer);
    report.clone()
}

fn build_redaction(context: &LaunchContext) -> RedactionContext {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    RedactionContext::for_paths(
        home.as_deref(),
        Some(&context.config_path),
        Some(&context.data_dir),
        &context.redaction_secrets,
    )
}

fn new_report(launch_id: &str, request: &LaunchRequest, grace: Duration) -> LaunchReport {
    LaunchReport {
        schema: LAUNCH_SCHEMA,
        launch_id: launch_id.to_string(),
        state: LaunchState::Preflight,
        success: false,
        cancelled: false,
        cancel_requested: false,
        timed_out: false,
        started_at: now_rfc3339(),
        finished_at: None,
        table_id: request.table_id.clone().unwrap_or_default(),
        table_path: request.table_path.clone(),
        profile: request.profile.clone().unwrap_or_default(),
        runtime_id: String::new(),
        adapter: String::new(),
        session: String::new(),
        session_fallback: false,
        argv: Vec::new(),
        env_redacted: BTreeMap::new(),
        timeout_ms: request.timeout_ms,
        grace_ms: grace.as_millis() as u64,
        generated_dir: None,
        artifacts: LaunchArtifacts::default(),
        stdout_log: None,
        stderr_log: None,
        pid: None,
        pgid: None,
        exit_code: None,
        signal: None,
        error_summary: None,
        report_path: None,
        persistence_error: None,
        transitions: Vec::new(),
    }
}

fn persist_report(data_dir: &Path, report: &mut LaunchReport) {
    let logs_dir = data_dir.join("logs");
    let launches_dir = logs_dir.join("launches");
    let report_path = launches_dir.join(format!("{}.report.json", report.launch_id));
    report.report_path = Some(report_path.clone());
    let persist = || -> Result<(), DaemonError> {
        ensure_private_dir(&logs_dir)?;
        ensure_private_dir(&launches_dir)?;
        let mut bytes = serde_json::to_vec_pretty(report)?;
        bytes.push(b'\n');
        write_file_atomic(&report_path, &bytes, 0o600)?;
        let history_path = logs_dir.join("launch-history.jsonl");
        let mut lines: Vec<String> = Vec::new();
        match fs::symlink_metadata(&history_path) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
                    return Err(DaemonError::forbidden(format!(
                        "refusing unsafe launch history path {}",
                        history_path.display()
                    )));
                }
                let existing = crate::util::read_file_strict(&history_path)?;
                for line in String::from_utf8_lossy(&existing).lines() {
                    if !line.trim().is_empty() {
                        lines.push(line.to_string());
                    }
                }
            }
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(&history_path, source)),
        }
        let line = serde_json::to_string(report)?;
        lines.push(line);
        if lines.len() > MAX_HISTORY {
            let keep = lines.len() - MAX_HISTORY;
            lines.drain(0..keep);
        }
        let mut history_bytes = Vec::new();
        for line in lines {
            if serde_json::from_str::<Value>(&line).is_ok() {
                history_bytes.extend_from_slice(line.as_bytes());
                history_bytes.push(b'\n');
            }
        }
        write_file_atomic(&history_path, &history_bytes, 0o600)?;
        Ok(())
    };
    if let Err(error) = persist() {
        report.persistence_error = Some(error.to_string());
    }
}

/// Executes one launch synchronously through the supervisor state machine.
/// Used by the daemon worker thread and by the headless CLI.
pub fn execute_launch<F>(
    context: &LaunchContext,
    launch_id: &str,
    request: &LaunchRequest,
    cancel: &CancelFlag,
    mut observer: F,
) -> LaunchReport
where
    F: FnMut(LaunchProgress),
{
    let data_dir = absolutize_clean(&context.data_dir).unwrap_or_else(|_| context.data_dir.clone());
    let normalized_context = LaunchContext {
        config_path: absolutize_clean(&context.config_path)
            .unwrap_or_else(|_| context.config_path.clone()),
        data_dir: data_dir.clone(),
        ..context.clone()
    };
    let redaction = build_redaction(&normalized_context);
    let mut report = new_report(launch_id, request, normalized_context.grace_period);

    if let Err(error) = validate_launch_request(request) {
        report.started_at = now_rfc3339();
        fail_early(&mut report, &error, &redaction, &mut observer);
        finish_report(
            &data_dir,
            &mut report,
            LaunchState::Failed,
            cancel,
            &mut observer,
        );
        return report;
    }

    report.cancel_requested = cancel.is_cancelled();
    transition(&mut report, LaunchState::Preflight, &mut observer);
    normalized_context.checkpoint("preflight");
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }
    let prepared = match preflight(&normalized_context, request, &mut report) {
        Ok(prepared) => prepared,
        Err(error) => {
            fail_early(&mut report, &error, &redaction, &mut observer);
            finish_report(
                &data_dir,
                &mut report,
                LaunchState::Failed,
                cancel,
                &mut observer,
            );
            return report;
        }
    };
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }

    report.cancel_requested = cancel.is_cancelled();
    transition(&mut report, LaunchState::Prepare, &mut observer);
    normalized_context.checkpoint("prepare");
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }
    let artifacts = match prepare_artifacts(&normalized_context, launch_id, &mut report, &prepared)
    {
        Ok(artifacts) => artifacts,
        Err(error) => {
            fail_early(&mut report, &error, &redaction, &mut observer);
            finish_report(
                &data_dir,
                &mut report,
                LaunchState::Failed,
                cancel,
                &mut observer,
            );
            return report;
        }
    };

    report.argv = artifacts.argv_report.clone();
    report.env_redacted = artifacts.env_redacted.clone();
    normalized_context.checkpoint("after_prepare");
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }

    report.cancel_requested = cancel.is_cancelled();
    transition(&mut report, LaunchState::Launch, &mut observer);
    normalized_context.checkpoint("launch");
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }

    let launch_logs_dir = data_dir.join("logs").join("launches");
    let (stdout_path, stdout_file) = match prepare_launch_log(&launch_logs_dir, launch_id, "stdout")
    {
        Ok(value) => value,
        Err(error) => {
            fail_early(&mut report, &error, &redaction, &mut observer);
            finish_report(
                &data_dir,
                &mut report,
                LaunchState::Failed,
                cancel,
                &mut observer,
            );
            return report;
        }
    };
    let (stderr_path, stderr_file) = match prepare_launch_log(&launch_logs_dir, launch_id, "stderr")
    {
        Ok(value) => value,
        Err(error) => {
            fail_early(&mut report, &error, &redaction, &mut observer);
            finish_report(
                &data_dir,
                &mut report,
                LaunchState::Failed,
                cancel,
                &mut observer,
            );
            return report;
        }
    };
    report.stdout_log = Some(stdout_path);
    report.stderr_log = Some(stderr_path);

    let mut command = Command::new(&artifacts.program_path);
    command.args(&artifacts.argv_os);
    command.envs(&artifacts.env);
    command.stdin(Stdio::null());
    command.stdout(Stdio::from(stdout_file));
    command.stderr(Stdio::from(stderr_file));
    command.current_dir(&artifacts.generated_dir);
    command.process_group(0);
    normalized_context.checkpoint("before_spawn");
    if let Some(report) = early_cancel_if_requested(&data_dir, &mut report, cancel, &mut observer) {
        return report;
    }

    let child = match command.spawn() {
        Ok(child) => child,
        Err(source) => {
            let error = DaemonError::invalid(
                "spawn_failed",
                format!(
                    "failed to spawn engine {}: {source}",
                    artifacts.program_path.display()
                ),
            );
            fail_early(&mut report, &error, &redaction, &mut observer);
            finish_report(
                &data_dir,
                &mut report,
                LaunchState::Failed,
                cancel,
                &mut observer,
            );
            return report;
        }
    };
    let pid = child.id();
    report.pid = Some(pid);
    report.pgid = Some(pid);
    let mut guard = ChildGuard {
        child: Some(child),
        pid,
        grace: normalized_context.grace_period,
    };

    report.cancel_requested = cancel.is_cancelled();
    transition(&mut report, LaunchState::Running, &mut observer);

    let deadline = request
        .timeout_ms
        .map(|timeout| Instant::now() + Duration::from_millis(timeout));
    enum WaitOutcome {
        Exited(ExitStatus),
        Cancelled,
        TimedOut,
        PollError(String),
    }
    let outcome = loop {
        let child = guard.child.as_mut().expect("child present while running");
        match child.try_wait() {
            Ok(Some(status)) => break WaitOutcome::Exited(status),
            Ok(None) => {}
            Err(source) => {
                break WaitOutcome::PollError(source.to_string());
            }
        }
        if cancel.is_cancelled() {
            break WaitOutcome::Cancelled;
        }
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            break WaitOutcome::TimedOut;
        }
        thread::sleep(Duration::from_millis(10));
    };

    report.cancel_requested = cancel.is_cancelled();
    transition(&mut report, LaunchState::Cleanup, &mut observer);

    let mut final_state = LaunchState::Failed;
    match outcome {
        WaitOutcome::Exited(status) => {
            // Even on normal exit, kill stray descendants in the engine group.
            cleanup_group_only(pid, normalized_context.grace_period);
            guard.child = None;
            report.exit_code = status.code();
            report.signal = status.signal();
            if status.success() {
                final_state = LaunchState::Return;
                report.success = true;
            } else if let Some(signal) = status.signal() {
                report.error_summary = Some(format!(
                    "engine terminated by signal {signal}{}",
                    if report.cancel_requested {
                        " (after cancel request)"
                    } else {
                        ""
                    }
                ));
            } else {
                report.error_summary = Some(format!(
                    "engine exited with code {}",
                    status.code().unwrap_or(-1)
                ));
            }
        }
        WaitOutcome::Cancelled => {
            let child = guard.child.as_mut().expect("child present during cancel");
            let status = terminate_and_reap(child, pid, normalized_context.grace_period);
            guard.child = None;
            if let Ok(status) = status {
                report.exit_code = status.code();
                report.signal = status.signal();
            }
            report.cancelled = true;
            report.cancel_requested = true;
            report.success = false;
            report.error_summary = Some("launch cancelled by request".to_string());
            final_state = LaunchState::Cancelled;
        }
        WaitOutcome::PollError(message) => {
            let child = guard
                .child
                .as_mut()
                .expect("child present during poll error");
            let status = terminate_and_reap(child, pid, normalized_context.grace_period);
            guard.child = None;
            if let Ok(status) = status {
                report.exit_code = status.code();
                report.signal = status.signal();
            }
            report.success = false;
            report.error_summary = Some(format!("failed to poll engine process: {message}"));
            final_state = LaunchState::Failed;
        }
        WaitOutcome::TimedOut => {
            let child = guard.child.as_mut().expect("child present during timeout");
            let status = terminate_and_reap(child, pid, normalized_context.grace_period);
            guard.child = None;
            if let Ok(status) = status {
                report.exit_code = status.code();
                report.signal = status.signal();
            }
            report.timed_out = true;
            report.success = false;
            report.error_summary = Some(format!(
                "launch timed out after {} ms",
                request.timeout_ms.unwrap_or(0)
            ));
            final_state = LaunchState::TimedOut;
        }
    }
    drop(guard);

    report.cancelled = final_state == LaunchState::Cancelled;
    report.timed_out = final_state == LaunchState::TimedOut;
    report.success = final_state == LaunchState::Return;
    if let Some(error) = &report.error_summary {
        report.error_summary = Some(redaction.redact(error));
    }
    report.finished_at = Some(now_rfc3339());
    finish_report(&data_dir, &mut report, final_state, cancel, &mut observer);
    report
}

fn prepare_launch_log(
    launches_dir: &Path,
    launch_id: &str,
    stream: &str,
) -> Result<(PathBuf, fs::File), DaemonError> {
    ensure_private_dir(launches_dir)?;
    let path = launches_dir.join(format!("{launch_id}.{stream}.log"));
    let file = create_new_file(&path, 0o600)?;
    Ok((path, file))
}

struct ActiveLaunch {
    launch_id: String,
    cancel: CancelFlag,
    report: LaunchReport,
    handle: Option<JoinHandle<()>>,
}

struct SupervisorInner {
    active: Option<ActiveLaunch>,
    history: Vec<LaunchReport>,
}

/// Shared launch supervisor with single-active lock, recent history, and SSE
/// event publishing.
#[derive(Clone)]
pub struct Supervisor {
    inner: Arc<Mutex<SupervisorInner>>,
    context: LaunchContext,
    bus: EventBus,
    data_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct AcceptedLaunch {
    pub launch_id: String,
    pub state: LaunchState,
}

#[derive(Debug, Clone, Serialize)]
pub struct CancelResponse {
    pub launch_id: String,
    pub state: LaunchState,
    pub cancel_requested: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaunchList {
    pub active: Option<LaunchSummary>,
    pub history: Vec<LaunchSummary>,
}

impl Supervisor {
    pub fn new(context: LaunchContext, bus: EventBus) -> Self {
        let data_dir = context.data_dir.clone();
        let mut history = Vec::new();
        let history_path = data_dir.join("logs").join("launch-history.jsonl");
        if let Ok(metadata) = fs::symlink_metadata(&history_path) {
            if metadata.file_type().is_file() && !metadata.file_type().is_symlink() {
                if let Ok(bytes) = crate::util::read_file_strict(&history_path) {
                    for line in String::from_utf8_lossy(&bytes).lines() {
                        if let Ok(mut report) = serde_json::from_str::<LaunchReport>(line) {
                            report.env_redacted = BTreeMap::new();
                            history.push(report);
                        }
                    }
                }
            }
        }
        if history.len() > MAX_HISTORY {
            let keep = history.len() - MAX_HISTORY;
            history.drain(0..keep);
        }
        Self {
            inner: Arc::new(Mutex::new(SupervisorInner {
                active: None,
                history,
            })),
            context,
            bus,
            data_dir,
        }
    }

    pub fn context(&self) -> &LaunchContext {
        &self.context
    }

    pub fn start(&self, request: LaunchRequest) -> Result<AcceptedLaunch, DaemonError> {
        validate_launch_request(&request)?;
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(active) = &inner.active {
            return Err(DaemonError::Conflict {
                message: format!(
                    "another launch ({}) is already active in state {}",
                    active.launch_id,
                    active.report.state.as_str()
                ),
            });
        }
        let launch_id = format!("launch-{}", unique_suffix());
        let cancel = CancelFlag::default();
        let initial = new_report(&launch_id, &request, self.context.grace_period);
        inner.active = Some(ActiveLaunch {
            launch_id: launch_id.clone(),
            cancel: cancel.clone(),
            report: initial.clone(),
            handle: None,
        });

        let supervisor = self.clone();
        let thread_id = launch_id.clone();
        let thread_cancel = cancel.clone();
        let context = self.context.clone();
        let spawn_result = thread::Builder::new()
            .name(format!("plin-launch-{launch_id}"))
            .spawn(move || {
                let initial_report = initial;
                let progress_inner = supervisor.clone();
                let progress_id = thread_id.clone();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    execute_launch(
                        &context,
                        &thread_id,
                        &request,
                        &thread_cancel,
                        |progress| match progress {
                            LaunchProgress::State(state, report) => {
                                let mut inner = progress_inner
                                    .inner
                                    .lock()
                                    .unwrap_or_else(|poison| poison.into_inner());
                                if let Some(active) = inner.active.as_mut() {
                                    if active.launch_id == progress_id {
                                        active.report = report.clone();
                                    }
                                }
                                if state.is_terminal()
                                    && !inner
                                        .history
                                        .iter()
                                        .any(|existing| existing.launch_id == report.launch_id)
                                {
                                    inner.history.push(report.clone());
                                    while inner.history.len() > MAX_HISTORY {
                                        inner.history.remove(0);
                                    }
                                }
                                drop(inner);
                                progress_inner.bus.publish(
                                    "launch.state",
                                    json!({
                                        "launch_id": report.launch_id,
                                        "state": state,
                                        "state_code": state.as_str(),
                                        "pid": report.pid,
                                        "table_id": report.table_id,
                                        "profile": report.profile,
                                        "session": report.session,
                                        "session_fallback": report.session_fallback,
                                        "cancel_requested": report.cancel_requested,
                                        "cancelled": report.cancelled,
                                        "timed_out": report.timed_out,
                                        "exit_code": report.exit_code,
                                        "signal": report.signal,
                                        "error_summary": report.error_summary,
                                        "timestamp": report.transitions.last().map(|item| item.timestamp.clone()),
                                    }),
                                );
                            }
                            LaunchProgress::Completed(report) => {
                                let mut inner = progress_inner
                                    .inner
                                    .lock()
                                    .unwrap_or_else(|poison| poison.into_inner());
                                if let Some(active) = inner.active.as_mut() {
                                    if active.launch_id == progress_id {
                                        active.report = report.clone();
                                    }
                                }
                                if !inner
                                    .history
                                    .iter()
                                    .any(|existing| existing.launch_id == report.launch_id)
                                {
                                    inner.history.push(report.clone());
                                    while inner.history.len() > MAX_HISTORY {
                                        inner.history.remove(0);
                                    }
                                }
                                drop(inner);
                                progress_inner.bus.publish(
                                    "launch.completed",
                                    launch_event_data(&report),
                                );
                                let mut inner = progress_inner
                                    .inner
                                    .lock()
                                    .unwrap_or_else(|poison| poison.into_inner());
                                if let Some(active) = inner.active.as_ref() {
                                    if active.launch_id == report.launch_id {
                                        inner.active = None;
                                    }
                                }
                            }
                        },
                    )
                }));
                if result.is_err() {
                    let mut report = initial_report;
                    report.state = LaunchState::Failed;
                    report.error_summary =
                        Some("launch supervisor terminated unexpectedly".to_string());
                    report.finished_at = Some(now_rfc3339());
                    report.transitions.push(StateTransition {
                        state: LaunchState::Failed,
                        timestamp: report.finished_at.clone().unwrap_or_default(),
                    });
                    persist_report(&context.data_dir, &mut report);
                    let mut inner = supervisor
                        .inner
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    if !inner
                        .history
                        .iter()
                        .any(|existing| existing.launch_id == report.launch_id)
                    {
                        inner.history.push(report.clone());
                        while inner.history.len() > MAX_HISTORY {
                            inner.history.remove(0);
                        }
                    }
                    drop(inner);
                    supervisor.bus.publish("launch.completed", launch_event_data(&report));
                    let mut inner = supervisor
                        .inner
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    if let Some(active) = inner.active.as_ref() {
                        if active.launch_id == report.launch_id {
                            inner.active = None;
                        }
                    }
                }
            });
        match spawn_result {
            Ok(handle) => {
                if let Some(active) = inner.active.as_mut() {
                    active.handle = Some(handle);
                }
                Ok(AcceptedLaunch {
                    launch_id,
                    state: LaunchState::Preflight,
                })
            }
            Err(source) => {
                inner.active = None;
                Err(DaemonError::io("<thread>", source))
            }
        }
    }

    pub fn cancel(&self, launch_id: Option<&str>) -> Result<CancelResponse, DaemonError> {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let Some(active) = inner.active.as_mut() else {
            return match launch_id {
                Some(id) => {
                    if inner.history.iter().any(|report| report.launch_id == id) {
                        Err(DaemonError::Conflict {
                            message: format!("launch `{id}` is no longer active"),
                        })
                    } else {
                        Err(DaemonError::NotFound {
                            message: format!("launch `{id}` was not found"),
                        })
                    }
                }
                None => Err(DaemonError::Conflict {
                    message: "there is no active launch to cancel".to_string(),
                }),
            };
        };
        if let Some(id) = launch_id {
            if active.launch_id != id {
                if inner.history.iter().any(|report| report.launch_id == id) {
                    return Err(DaemonError::Conflict {
                        message: format!("launch `{id}` is no longer active"),
                    });
                }
                return Err(DaemonError::NotFound {
                    message: format!("launch `{id}` was not found"),
                });
            }
        }
        active.cancel.request();
        active.report.cancel_requested = true;
        let response = CancelResponse {
            launch_id: active.launch_id.clone(),
            state: active.report.state,
            cancel_requested: true,
        };
        drop(inner);
        let _ = self.bus.publish(
            "launch.cancel_requested",
            json!({
                "launch_id": response.launch_id,
                "state": response.state,
                "state_code": response.state.as_str(),
                "cancel_requested": true,
            }),
        );
        Ok(response)
    }

    pub fn get(&self, launch_id: &str) -> Result<Option<LaunchReport>, DaemonError> {
        if !is_safe_archive_name(launch_id)
            || launch_id.contains('/')
            || launch_id.contains('\\')
            || launch_id.contains("..")
        {
            return Ok(None);
        }
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(active) = &inner.active {
            if active.launch_id == launch_id {
                return Ok(Some(active.report.clone()));
            }
        }
        if let Some(report) = inner
            .history
            .iter()
            .rev()
            .find(|report| report.launch_id == launch_id)
        {
            return Ok(Some(report.clone()));
        }
        drop(inner);
        let path = self
            .data_dir
            .join("logs")
            .join("launches")
            .join(format!("{launch_id}.report.json"));
        match fs::symlink_metadata(&path) {
            Ok(metadata)
                if metadata.file_type().is_file() && !metadata.file_type().is_symlink() =>
            {
                let bytes = crate::util::read_file_strict(&path)?;
                match serde_json::from_slice::<LaunchReport>(&bytes) {
                    Ok(report) => Ok(Some(report)),
                    Err(_) => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }

    pub fn list(&self) -> LaunchList {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let active = inner
            .active
            .as_ref()
            .map(|active| LaunchSummary::from(&active.report));
        let history = inner.history.iter().map(LaunchSummary::from).collect();
        LaunchList { active, history }
    }

    pub fn active_state(&self) -> Option<(String, LaunchState)> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner
            .active
            .as_ref()
            .map(|active| (active.launch_id.clone(), active.report.state))
    }

    pub fn last_report(&self) -> Option<LaunchSummary> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        inner.history.last().map(LaunchSummary::from)
    }

    pub fn history_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .history
            .len()
    }

    /// Cancels any active launch and waits for its worker to reap the process
    /// group and finish persistence.
    pub fn shutdown(&self) {
        let (cancel, handle) = {
            let mut inner = self
                .inner
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            match inner.active.as_mut() {
                Some(active) => {
                    active.cancel.request();
                    (Some(active.cancel.clone()), active.handle.take())
                }
                None => (None, None),
            }
        };
        if let Some(cancel) = cancel {
            cancel.request();
        }
        if let Some(handle) = handle {
            let _ = handle.join();
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if let Some(active) = &inner.active {
            if active.handle.is_none() && active.cancel.is_finished() {
                inner.active = None;
            }
        }
    }
}

fn launch_event_data(report: &LaunchReport) -> Value {
    json!({
        "launch_id": report.launch_id,
        "state": report.state,
        "state_code": report.state.as_str(),
        "success": report.success,
        "cancelled": report.cancelled,
        "cancel_requested": report.cancel_requested,
        "timed_out": report.timed_out,
        "table_id": report.table_id,
        "table_path": report.table_path,
        "profile": report.profile,
        "runtime_id": report.runtime_id,
        "session": report.session,
        "session_fallback": report.session_fallback,
        "pid": report.pid,
        "pgid": report.pgid,
        "exit_code": report.exit_code,
        "signal": report.signal,
        "error_summary": report.error_summary,
        "started_at": report.started_at,
        "finished_at": report.finished_at,
        "report_path": report.report_path,
        "generated_dir": report.generated_dir,
    })
}

/// Runs one headless launch synchronously through the shared supervisor state
/// machine (used by `plin launch`).
pub fn run_launch_blocking(
    context: &LaunchContext,
    request: &LaunchRequest,
    cancel: &CancelFlag,
) -> Result<LaunchReport, DaemonError> {
    validate_launch_request(request)?;
    let launch_id = format!("launch-{}", unique_suffix());
    let report = execute_launch(context, &launch_id, request, cancel, |_| {});
    if let Some(error) = &report.persistence_error {
        return Err(DaemonError::Diagnostics {
            message: format!("launch finished but report persistence failed: {error}"),
        });
    }
    Ok(report)
}

/// Resolves default XDG config and data paths for a launch context.
pub fn default_launch_paths() -> Result<(PathBuf, PathBuf), DaemonError> {
    let paths = XdgPaths::from_env()?;
    Ok((paths.config_file(), paths.data_dir()))
}

/// Builds a launch context with test-only extra environment variables.
pub fn launch_context_for(
    config_path: PathBuf,
    data_dir: PathBuf,
    session: Option<SessionKind>,
    grace_period: Duration,
    extra_env: BTreeMap<String, String>,
) -> LaunchContext {
    LaunchContext {
        config_path: absolutize_clean(&config_path).unwrap_or(config_path),
        data_dir: absolutize_clean(&data_dir).unwrap_or(data_dir),
        session,
        grace_period,
        extra_env,
        redaction_secrets: Vec::new(),
        checkpoint_hook: None,
    }
}

/// Returns the history file path under a data directory.
pub fn history_file(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("launch-history.jsonl")
}

/// Returns the persisted report path for a validated launch id.
pub fn report_file(data_dir: &Path, launch_id: &str) -> Option<PathBuf> {
    if !is_safe_archive_name(launch_id) || launch_id.contains('/') || launch_id.contains("..") {
        return None;
    }
    Some(
        data_dir
            .join("logs")
            .join("launches")
            .join(format!("{launch_id}.report.json")),
    )
}

/// Loads persisted launch history from disk, newest last.
pub fn load_history(data_dir: &Path) -> Vec<LaunchReport> {
    let path = history_file(data_dir);
    let Ok(metadata) = fs::symlink_metadata(&path) else {
        return Vec::new();
    };
    if metadata.file_type().is_symlink() || !metadata.file_type().is_file() {
        return Vec::new();
    }
    let Ok(bytes) = crate::util::read_file_strict(&path) else {
        return Vec::new();
    };
    let mut reports: Vec<LaunchReport> = String::from_utf8_lossy(&bytes)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    if reports.len() > MAX_HISTORY {
        let keep = reports.len() - MAX_HISTORY;
        reports.drain(0..keep);
    }
    reports
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn fixture_vpx() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fake_vpx.py")
    }

    fn setup() -> (tempfile::TempDir, LaunchContext, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let data_dir = dir.path().join("data");
        fs::create_dir_all(&data_dir).unwrap();
        fs::write(
            &config_path,
            plin_config::Config::example().to_toml_string().unwrap(),
        )
        .unwrap();
        let table = dir.path().join("table.vpx");
        fs::write(&table, b"synthetic table placeholder").unwrap();
        let mut context = launch_context_for(
            config_path,
            data_dir,
            Some(SessionKind::X11),
            Duration::from_millis(150),
            BTreeMap::new(),
        );
        context.redaction_secrets = vec!["launch-secret".to_string()];
        (dir, context, table)
    }

    fn request(table: &Path, vpx: &Path, timeout_ms: Option<u64>) -> LaunchRequest {
        LaunchRequest {
            table_path: table.to_path_buf(),
            table_id: Some("vps:1".to_string()),
            profile: None,
            vpx_bin: Some(vpx.to_path_buf()),
            timeout_ms,
            render_rotation: None,
        }
    }

    #[test]
    fn launch_success_generates_artifacts_and_writes_history() {
        let (dir, mut context, table) = setup();
        let log = dir.path().join("fake.json");
        context.extra_env.insert(
            "FAKE_VPX_LOG".to_string(),
            log.to_string_lossy().to_string(),
        );
        let vpx = fixture_vpx();
        let mut states = Vec::new();
        let report = execute_launch(
            &context,
            "launch-test-success",
            &request(&table, &vpx, None),
            &CancelFlag::default(),
            |progress| {
                if let LaunchProgress::State(state, _) = progress {
                    states.push(state);
                }
            },
        );
        assert_eq!(
            report.state,
            LaunchState::Return,
            "{:?}",
            report.error_summary
        );
        assert!(report.success);
        assert_eq!(
            states,
            vec![
                LaunchState::Preflight,
                LaunchState::Prepare,
                LaunchState::Launch,
                LaunchState::Running,
                LaunchState::Cleanup,
                LaunchState::Return,
            ]
        );
        let generated = report.generated_dir.unwrap();
        assert!(generated.join("runtime.ini").is_file());
        assert!(generated.join("table.ini").is_file());
        assert!(generated.join("x11-layout.sh").is_file());
        assert!(generated.join("placement-notes.txt").is_file());
        assert!(generated.join("argv.json").is_file());
        assert!(generated.join("env.json").is_file());
        assert!(generated.join("validation-report.json").is_file());
        let argv: Value =
            serde_json::from_slice(&fs::read(generated.join("argv.json")).unwrap()).unwrap();
        let argv = argv.as_array().unwrap();
        let strings: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
        assert!(strings.contains(&"-Play"));
        assert!(strings.contains(&"-Ini"));
        assert!(strings.contains(&"-TableIni"));
        let fake: Value = serde_json::from_slice(&fs::read(&log).unwrap()).unwrap();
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
        assert!(report.report_path.as_ref().unwrap().is_file());
        assert!(history_file(&context.data_dir).is_file());
        let history = load_history(&context.data_dir);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].launch_id, "launch-test-success");
        assert!(report.stdout_log.as_ref().unwrap().is_file());
    }

    #[test]
    fn crash_reports_failure_with_exit_code() {
        let (_dir, mut context, table) = setup();
        context
            .extra_env
            .insert("FAKE_VPX_MODE".to_string(), "crash".to_string());
        context
            .extra_env
            .insert("FAKE_VPX_EXIT".to_string(), "7".to_string());
        let report = execute_launch(
            &context,
            "launch-test-crash",
            &request(&table, &fixture_vpx(), None),
            &CancelFlag::default(),
            |_| {},
        );
        assert_eq!(report.state, LaunchState::Failed);
        assert!(!report.success);
        assert_eq!(report.exit_code, Some(7));
        assert!(report
            .error_summary
            .as_deref()
            .unwrap_or("")
            .contains("code 7"));
    }

    #[test]
    fn timeout_kills_hanging_process_group_and_child() {
        let (dir, mut context, table) = setup();
        let child_pid_file = dir.path().join("child.pid");
        context
            .extra_env
            .insert("FAKE_VPX_MODE".to_string(), "hang".to_string());
        context
            .extra_env
            .insert("FAKE_VPX_SPAWN_CHILD".to_string(), "1".to_string());
        context.extra_env.insert(
            "FAKE_VPX_CHILD_PID".to_string(),
            child_pid_file.to_string_lossy().to_string(),
        );
        let report = execute_launch(
            &context,
            "launch-test-timeout",
            &request(&table, &fixture_vpx(), Some(120)),
            &CancelFlag::default(),
            |_| {},
        );
        assert_eq!(report.state, LaunchState::TimedOut);
        assert!(report.timed_out);
        assert!(!report.success);
        let pid_text = fs::read_to_string(&child_pid_file).unwrap();
        let child_pid: i32 = pid_text.trim().parse().unwrap();
        // Process must be gone (or at worst a transient zombie being reaped).
        for _ in 0..100 {
            if !Path::new(&format!("/proc/{child_pid}")).exists() {
                break;
            }
            let stat = fs::read_to_string(format!("/proc/{child_pid}/stat")).unwrap_or_default();
            let state = stat.split_whitespace().nth(2).unwrap_or("");
            assert_ne!(state, "R", "grandchild still running");
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!group_exists(report.pid.unwrap()));
    }

    #[test]
    fn cancel_kills_process_and_reports_cancelled() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let (dir, mut context, table) = setup();
        let child_pid_file = dir.path().join("child.pid");
        context
            .extra_env
            .insert("FAKE_VPX_MODE".to_string(), "hang".to_string());
        context
            .extra_env
            .insert("FAKE_VPX_SPAWN_CHILD".to_string(), "1".to_string());
        context.extra_env.insert(
            "FAKE_VPX_CHILD_PID".to_string(),
            child_pid_file.to_string_lossy().to_string(),
        );
        let cancel = CancelFlag::default();
        let running = Arc::new(AtomicBool::new(false));
        let running_observer = running.clone();
        let running_trigger = running.clone();
        let cancel_trigger = cancel.clone();
        let trigger = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !running_trigger.load(Ordering::SeqCst) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(2));
            }
            cancel_trigger.request();
        });
        let report = execute_launch(
            &context,
            "launch-test-cancel",
            &request(&table, &fixture_vpx(), None),
            &cancel,
            |progress| {
                if let LaunchProgress::State(state, _) = progress {
                    if state == LaunchState::Running {
                        running_observer.store(true, Ordering::SeqCst);
                    }
                }
            },
        );
        trigger.join().unwrap();
        assert!(
            running.load(Ordering::SeqCst),
            "launch never reached RUNNING before cancellation"
        );
        assert_eq!(report.state, LaunchState::Cancelled);
        assert!(report.cancelled);
        assert!(!report.success);
        assert!(!group_exists(report.pid.unwrap()));
    }

    #[test]
    fn normal_exit_cleans_stray_child_and_large_output_does_not_hang() {
        let (dir, mut context, table) = setup();
        let child_pid_file = dir.path().join("child.pid");
        context
            .extra_env
            .insert("FAKE_VPX_SPAWN_CHILD".to_string(), "1".to_string());
        context.extra_env.insert(
            "FAKE_VPX_CHILD_PID".to_string(),
            child_pid_file.to_string_lossy().to_string(),
        );
        context
            .extra_env
            .insert("FAKE_VPX_LARGE".to_string(), "1".to_string());
        let report = execute_launch(
            &context,
            "launch-test-large",
            &request(&table, &fixture_vpx(), None),
            &CancelFlag::default(),
            |_| {},
        );
        assert_eq!(
            report.state,
            LaunchState::Return,
            "{:?}",
            report.error_summary
        );
        let stdout_size = fs::metadata(report.stdout_log.as_ref().unwrap())
            .unwrap()
            .len();
        assert!(stdout_size > 1024 * 1024, "stdout size {stdout_size}");
        let child_pid: i32 = fs::read_to_string(&child_pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(!group_exists(report.pid.unwrap()));
        for _ in 0..50 {
            if !Path::new(&format!("/proc/{child_pid}")).exists() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let stat = fs::read_to_string(format!("/proc/{child_pid}/stat")).unwrap_or_default();
        let state = stat.split_whitespace().nth(2).unwrap_or("");
        assert!(
            state.is_empty() || state == "Z",
            "child still alive: state {state}"
        );
    }

    #[test]
    fn supervisor_rejects_concurrent_launch_and_publishes_ordered_events() {
        let (dir, mut context, table) = setup();
        context
            .extra_env
            .insert("FAKE_VPX_MODE".to_string(), "hang".to_string());
        context.grace_period = Duration::from_millis(150);
        let bus = EventBus::new();
        let receiver = bus.subscribe().unwrap();
        let supervisor = Supervisor::new(context, bus);
        let request = request(&table, &fixture_vpx(), None);
        let accepted = supervisor.start(request.clone()).unwrap();
        assert_eq!(accepted.state, LaunchState::Preflight);
        let busy = supervisor.start(request.clone()).unwrap_err();
        assert!(matches!(busy, DaemonError::Conflict { .. }));
        // Wait for the running state so this exercises the RUNNING cancellation
        // path and its full state-event ordering.
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if supervisor
                .list()
                .active
                .as_ref()
                .is_some_and(|active| active.state == LaunchState::Running)
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let cancel = supervisor.cancel(Some(&accepted.launch_id)).unwrap();
        assert!(cancel.cancel_requested);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut states = Vec::new();
        let mut completed = false;
        while Instant::now() < deadline {
            match receiver.recv_timeout(Duration::from_millis(200)) {
                Ok(event) => {
                    if event.event_type == "launch.state" {
                        states.push(event.data["state_code"].as_str().unwrap_or("").to_string());
                    }
                    if event.event_type == "launch.completed" {
                        completed = true;
                        break;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if supervisor.list().active.is_none() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        assert!(completed, "states: {states:?}");
        assert_eq!(states.first().map(String::as_str), Some("PREFLIGHT"));
        assert!(
            states.windows(2).all(|pair| {
                matches!(
                    (pair[0].as_str(), pair[1].as_str()),
                    ("PREFLIGHT", "PREPARE")
                        | ("PREPARE", "LAUNCH")
                        | ("LAUNCH", "RUNNING")
                        | ("RUNNING", "CLEANUP")
                        | ("CLEANUP", "CANCELLED")
                )
            }),
            "states: {states:?}"
        );
        assert_eq!(states.last().map(String::as_str), Some("CANCELLED"));
        let report = supervisor.get(&accepted.launch_id).unwrap().unwrap();
        assert_eq!(report.state, LaunchState::Cancelled);
        let _ = dir;
    }

    #[test]
    fn early_cancellation_aborts_before_spawn_at_every_checkpoint() {
        let cases: [(&str, Vec<LaunchState>); 5] = [
            (
                "preflight",
                vec![
                    LaunchState::Preflight,
                    LaunchState::Cleanup,
                    LaunchState::Cancelled,
                ],
            ),
            (
                "prepare",
                vec![
                    LaunchState::Preflight,
                    LaunchState::Prepare,
                    LaunchState::Cleanup,
                    LaunchState::Cancelled,
                ],
            ),
            (
                "after_prepare",
                vec![
                    LaunchState::Preflight,
                    LaunchState::Prepare,
                    LaunchState::Cleanup,
                    LaunchState::Cancelled,
                ],
            ),
            (
                "launch",
                vec![
                    LaunchState::Preflight,
                    LaunchState::Prepare,
                    LaunchState::Launch,
                    LaunchState::Cleanup,
                    LaunchState::Cancelled,
                ],
            ),
            (
                "before_spawn",
                vec![
                    LaunchState::Preflight,
                    LaunchState::Prepare,
                    LaunchState::Launch,
                    LaunchState::Cleanup,
                    LaunchState::Cancelled,
                ],
            ),
        ];
        for (target, expected_states) in cases {
            let (dir, mut context, table) = setup();
            let fake_log = dir.path().join(format!("fake-{target}.json"));
            context.extra_env.insert(
                "FAKE_VPX_LOG".to_string(),
                fake_log.to_string_lossy().to_string(),
            );
            context
                .extra_env
                .insert("FAKE_VPX_MODE".to_string(), "normal".to_string());
            let cancel = CancelFlag::default();
            let hook_cancel = cancel.clone();
            let target_name = target.to_string();
            context.checkpoint_hook = Some(LaunchCheckpointHook::new(move |name| {
                if name == target_name {
                    hook_cancel.request();
                }
            }));
            let mut observed_states = Vec::new();
            let mut observed_cancel_flags = Vec::new();
            let report = execute_launch(
                &context,
                &format!("launch-early-cancel-{target}"),
                &request(&table, &fixture_vpx(), None),
                &cancel,
                |progress| {
                    if let LaunchProgress::State(state, snapshot) = progress {
                        observed_states.push(state);
                        observed_cancel_flags.push(snapshot.cancel_requested);
                    }
                },
            );
            assert_eq!(
                report.state,
                LaunchState::Cancelled,
                "{target}: {:?}",
                report.error_summary
            );
            assert!(report.cancelled, "{target}");
            assert!(report.cancel_requested, "{target}");
            assert!(!report.success, "{target}");
            assert!(!report.timed_out, "{target}");
            assert!(report.pid.is_none(), "{target}");
            assert!(report.pgid.is_none(), "{target}");
            assert!(report.exit_code.is_none(), "{target}");
            assert!(report.signal.is_none(), "{target}");
            assert!(
                !fake_log.exists(),
                "{target} spawned the engine wrapper/log before cancellation"
            );
            let transition_states: Vec<LaunchState> =
                report.transitions.iter().map(|entry| entry.state).collect();
            assert_eq!(transition_states, expected_states, "{target}");
            assert_eq!(observed_states, expected_states, "{target}");
            let tail = observed_cancel_flags.len() - 2;
            assert!(
                observed_cancel_flags[tail..].iter().all(|flag| *flag),
                "{target} progress did not propagate cancel_requested: {observed_cancel_flags:?}"
            );
            assert!(report
                .error_summary
                .as_deref()
                .unwrap_or("")
                .contains("cancelled"));
            assert!(report.report_path.as_ref().unwrap().is_file());
        }
    }

    #[test]
    fn immediate_cancel_during_preflight_releases_supervisor_active_lock() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let (dir, mut context, table) = setup();
        let fake_log = dir.path().join("fake-supervisor-cancel.json");
        context.extra_env.insert(
            "FAKE_VPX_LOG".to_string(),
            fake_log.to_string_lossy().to_string(),
        );
        let reached = Arc::new(AtomicBool::new(false));
        let proceed = Arc::new(AtomicBool::new(false));
        let reached_hook = reached.clone();
        let proceed_hook = proceed.clone();
        context.checkpoint_hook = Some(LaunchCheckpointHook::new(move |name| {
            if name == "preflight" {
                reached_hook.store(true, Ordering::SeqCst);
                let deadline = Instant::now() + Duration::from_secs(5);
                while !proceed_hook.load(Ordering::SeqCst) && Instant::now() < deadline {
                    thread::sleep(Duration::from_millis(2));
                }
            }
        }));
        let supervisor = Supervisor::new(context, EventBus::new());
        let launch_request = request(&table, &fixture_vpx(), None);
        let accepted = supervisor.start(launch_request.clone()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !reached.load(Ordering::SeqCst) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        assert!(
            reached.load(Ordering::SeqCst),
            "worker never reached preflight checkpoint"
        );
        let cancel = supervisor.cancel(Some(&accepted.launch_id)).unwrap();
        assert!(cancel.cancel_requested);
        proceed.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(5);
        while supervisor.list().active.is_some() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            supervisor.list().active.is_none(),
            "active lock was not released after early cancellation"
        );
        let report = supervisor
            .get(&accepted.launch_id)
            .unwrap()
            .expect("cancelled report");
        assert_eq!(report.state, LaunchState::Cancelled);
        assert!(report.cancelled);
        assert!(report.cancel_requested);
        assert!(report.pid.is_none());
        assert!(
            !fake_log.exists(),
            "early-cancelled launch spawned the engine"
        );
        assert_eq!(supervisor.list().history.len(), 1);

        // The same supervisor accepts a subsequent launch.
        let second = supervisor.start(launch_request).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut second_report = None;
        while Instant::now() < deadline {
            if let Some(report) = supervisor.get(&second.launch_id).unwrap() {
                if report.state.is_terminal() {
                    second_report = Some(report);
                    break;
                }
            }
            thread::sleep(Duration::from_millis(10));
        }
        let second_report = second_report.expect("second launch did not finish");
        assert_eq!(second_report.state, LaunchState::Return);
        assert!(second_report.success);
        assert_eq!(supervisor.list().history.len(), 2);
        supervisor.shutdown();
    }
}
