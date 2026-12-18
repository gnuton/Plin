use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use clap::{Args, Subcommand};
use plin_core::XdgPaths;
use plin_display::SessionKind;
use plind::util::absolutize_clean;
use plind::{
    apply_profile, build_host_plan, create_backup, create_steam_shortcut, export_diagnostics,
    repair, restore_backup, rollback_runtime, run_launch_blocking, verify_runtime, CancelFlag,
    DaemonError, DiagnosticsContext, LaunchContext, LaunchRequest, LaunchState,
    RestoreConflictMode,
};
use serde_json::json;
use signal_hook::consts::signal::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

fn print_json<T: serde::Serialize>(report: &T) -> bool {
    match serde_json::to_string_pretty(report) {
        Ok(text) => {
            println!("{text}");
            true
        }
        Err(error) => {
            eprintln!("error: failed to encode JSON report: {error}");
            false
        }
    }
}

fn fail(json_output: bool, kind: &str, message: impl std::fmt::Display) -> ExitCode {
    if json_output {
        let value = json!({
            "ok": false,
            "error": {
                "kind": kind,
                "message": message.to_string(),
            }
        });
        if let Ok(text) = serde_json::to_string_pretty(&value) {
            println!("{text}");
        }
    } else {
        eprintln!("error: {message}");
    }
    ExitCode::from(1)
}

fn error_kind(error: &DaemonError) -> &'static str {
    error.kind()
}

#[allow(clippy::result_large_err)]
fn resolve_config(arg: &Option<PathBuf>) -> Result<PathBuf, DaemonError> {
    match arg {
        Some(path) => absolutize_clean(path),
        None => Ok(XdgPaths::from_env()?.config_file()),
    }
}

#[allow(clippy::result_large_err)]
fn resolve_data_dir(arg: &Option<PathBuf>) -> Result<PathBuf, DaemonError> {
    match arg {
        Some(path) => absolutize_clean(path),
        None => Ok(XdgPaths::from_env()?.data_dir()),
    }
}

#[derive(Debug, Args)]
pub struct LaunchArgs {
    /// Path to the table file (`.vpx`) to launch.
    pub table: PathBuf,
    /// Configuration TOML path (defaults to $XDG_CONFIG_HOME/plin/config.toml).
    #[arg(long)]
    pub config: Option<PathBuf>,
    /// Display profile override (defaults to the configured default profile).
    #[arg(long)]
    pub profile: Option<String>,
    /// Stable table ID for sparse per-table overrides.
    #[arg(long)]
    pub table_id: Option<String>,
    /// Explicit VPX engine binary (defaults to the verified runtime path).
    #[arg(long)]
    pub vpx_bin: Option<PathBuf>,
    /// Plin data directory (defaults to $XDG_DATA_HOME/plin).
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    /// Launch timeout in milliseconds; timing out terminates the process group.
    #[arg(long)]
    pub timeout_ms: Option<u64>,
    /// Playfield render rotation override (0, 90, 180, or 270 degrees).
    #[arg(long)]
    pub render_rotation: Option<u16>,
    /// Explicit session/compositor for generated display artifacts.
    #[arg(long, value_parser = ["auto", "x11", "kwin", "hyprland", "sway", "gamescope"], default_value = "auto")]
    pub session: String,
    /// Grace period between SIGTERM and SIGKILL when cleaning up (ms).
    #[arg(long, default_value_t = 5000)]
    pub grace_ms: u64,
    /// Emit the structured launch report as JSON.
    #[arg(long)]
    pub json: bool,
}

pub fn run_launch(args: LaunchArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let session = match args.session.as_str() {
        "auto" => None,
        "x11" => Some(SessionKind::X11),
        "kwin" => Some(SessionKind::KWin),
        "hyprland" => Some(SessionKind::Hyprland),
        "sway" => Some(SessionKind::Sway),
        "gamescope" => Some(SessionKind::Gamescope),
        _ => return fail(args.json, "invalid_request", "invalid --session value"),
    };
    let table_path = match absolutize_clean(&args.table) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let request = LaunchRequest {
        table_path,
        table_id: args.table_id.clone(),
        profile: args.profile.clone(),
        vpx_bin: args.vpx_bin.clone(),
        timeout_ms: args.timeout_ms,
        render_rotation: args.render_rotation,
    };
    let context = LaunchContext {
        config_path,
        data_dir,
        session,
        grace_period: Duration::from_millis(args.grace_ms),
        extra_env: Default::default(),
        redaction_secrets: Vec::new(),
        checkpoint_hook: None,
    };
    let cancel = CancelFlag::default();
    let cancel_for_signal = cancel.clone();
    // SIGINT/SIGTERM request cancellation; the supervisor reaps the process
    // group and prints a final CANCELLED report. The thread exits with the
    // process if no signal arrives.
    let _ = thread::Builder::new()
        .name("plin-signal".to_string())
        .spawn(move || {
            if let Ok(mut signals) = Signals::new([SIGINT, SIGTERM]) {
                if signals.forever().next().is_some() {
                    cancel_for_signal.request();
                }
            }
        });

    let report = match run_launch_blocking(&context, &request, &cancel) {
        Ok(report) => report,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let success = report.state == LaunchState::Return && report.success;
    if args.json {
        if !print_json(&report) {
            return ExitCode::from(1);
        }
    } else {
        println!(
            "launch {}: {} (table {}, profile {})",
            report.launch_id,
            report.state.as_str(),
            report.table_id,
            report.profile
        );
        if let Some(dir) = &report.generated_dir {
            println!("generated_dir: {}", dir.display());
            if let Some(path) = &report.artifacts.runtime_ini {
                println!("runtime_ini: {}", path.display());
            }
            if let Some(path) = &report.artifacts.table_ini {
                println!("table_ini: {}", path.display());
            }
        }
        if let Some(pid) = report.pid {
            println!("pid: {pid}");
        }
        if let Some(code) = report.exit_code {
            println!("exit_code: {code}");
        }
        if let Some(signal) = report.signal {
            println!("signal: {signal}");
        }
        if let Some(path) = &report.stdout_log {
            println!("stdout_log: {}", path.display());
        }
        if let Some(path) = &report.stderr_log {
            println!("stderr_log: {}", path.display());
        }
        if let Some(path) = &report.report_path {
            println!("report_path: {}", path.display());
        }
        if let Some(error) = &report.error_summary {
            eprintln!("error: {error}");
        }
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

#[derive(Debug, Args)]
pub struct DiagnosticsArgs {
    #[command(subcommand)]
    pub command: DiagnosticsCommand,
}

#[derive(Debug, Subcommand)]
pub enum DiagnosticsCommand {
    /// Export a redacted diagnostics archive.
    Export(DiagnosticsExportArgs),
}

#[derive(Debug, Args)]
pub struct DiagnosticsExportArgs {
    #[arg(long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_diagnostics(args: DiagnosticsArgs) -> ExitCode {
    match args.command {
        DiagnosticsCommand::Export(args) => {
            let config_path = match resolve_config(&args.config) {
                Ok(path) => path,
                Err(error) => return fail(args.json, error_kind(&error), error),
            };
            let data_dir = match resolve_data_dir(&args.data_dir) {
                Ok(path) => path,
                Err(error) => return fail(args.json, error_kind(&error), error),
            };
            let output = match &args.output {
                Some(path) => match absolutize_clean(path) {
                    Ok(path) => Some(path),
                    Err(error) => return fail(args.json, error_kind(&error), error),
                },
                None => None,
            };
            let context = DiagnosticsContext {
                config_path,
                data_dir,
                session: None,
                extra_secrets: Vec::new(),
            };
            match export_diagnostics(&context, output.as_deref()) {
                Ok(report) => {
                    if args.json {
                        if !print_json(&report) {
                            return ExitCode::from(1);
                        }
                    } else {
                        println!("diagnostics exported: {}", report.path.display());
                        println!("sha256: {}", report.sha256);
                        println!("size_bytes: {}", report.size_bytes);
                        println!("entries: {}", report.entries.join(", "));
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => fail(args.json, error_kind(&error), error),
            }
        }
    }
}

#[derive(Debug, Args)]
pub struct ProfileArgs {
    #[command(subcommand)]
    pub command: ProfileCommand,
}

#[derive(Debug, Subcommand)]
pub enum ProfileCommand {
    /// Set the configuration's default profile atomically with a snapshot.
    Apply(ProfileApplyArgs),
}

#[derive(Debug, Args)]
pub struct ProfileApplyArgs {
    pub profile_name: String,
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_profile(args: ProfileArgs) -> ExitCode {
    match args.command {
        ProfileCommand::Apply(args) => {
            let config_path = match resolve_config(&args.config) {
                Ok(path) => path,
                Err(error) => return fail(args.json, error_kind(&error), error),
            };
            match apply_profile(&config_path, &args.profile_name) {
                Ok(report) => {
                    if args.json {
                        if !print_json(&report) {
                            return ExitCode::from(1);
                        }
                    } else {
                        println!(
                            "profile apply: {} -> {} (changed: {})",
                            report.previous_default, report.new_default, report.changed
                        );
                        println!("config_path: {}", report.config_path.display());
                        println!("snapshot_path: {}", report.snapshot_path.display());
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => fail(args.json, error_kind(&error), error),
            }
        }
    }
}

#[derive(Debug, Args)]
pub struct RuntimeArgs {
    #[command(subcommand)]
    pub command: RuntimeCommand,
}

#[derive(Debug, Subcommand)]
pub enum RuntimeCommand {
    /// Verify a signed runtime manifest and payload directory.
    Verify(RuntimeVerifyArgs),
}

#[derive(Debug, Args)]
pub struct RuntimeVerifyArgs {
    #[arg(long)]
    pub manifest: PathBuf,
    #[arg(long)]
    pub payload: PathBuf,
    #[arg(long)]
    pub keys_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_runtime(args: RuntimeArgs) -> ExitCode {
    match args.command {
        RuntimeCommand::Verify(args) => {
            let manifest = match absolutize_clean(&args.manifest) {
                Ok(path) => path,
                Err(error) => return fail(args.json, error_kind(&error), error),
            };
            let payload = match absolutize_clean(&args.payload) {
                Ok(path) => path,
                Err(error) => return fail(args.json, error_kind(&error), error),
            };
            let keys_dir = match &args.keys_dir {
                Some(path) => match absolutize_clean(path) {
                    Ok(path) => Some(path),
                    Err(error) => return fail(args.json, error_kind(&error), error),
                },
                None => None,
            };
            match verify_runtime(&manifest, &payload, keys_dir.as_deref()) {
                Ok(report) => {
                    if args.json {
                        if !print_json(&report) {
                            return ExitCode::from(1);
                        }
                    } else {
                        println!(
                            "runtime verified: {} version {} ({} files, adapter {})",
                            report.runtime_id, report.version, report.files, report.adapter
                        );
                        println!("target: {}", report.target);
                        println!("glibc_floor: {}", report.glibc_floor);
                    }
                    ExitCode::SUCCESS
                }
                Err(error) => {
                    if args.json {
                        let value = json!({
                            "valid": false,
                            "error": {
                                "kind": error.kind(),
                                "message": error.to_string(),
                            }
                        });
                        if let Ok(text) = serde_json::to_string_pretty(&value) {
                            println!("{text}");
                        }
                    } else {
                        eprintln!("error: runtime verification failed: {error}");
                    }
                    ExitCode::from(1)
                }
            }
        }
    }
}

#[derive(Debug, Args)]
pub struct RollbackArgs {
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_rollback(args: RollbackArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    match rollback_runtime(&config_path, &data_dir) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!(
                    "runtime rollback: {} -> {}",
                    report.previous_active.as_deref().unwrap_or("none"),
                    report.new_active
                );
                println!(
                    "config runtime.id updated: {}{}",
                    report.config.updated,
                    report
                        .config
                        .warning
                        .as_ref()
                        .map(|warning| format!(" (warning: {warning})"))
                        .unwrap_or_default()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let hint = if error.kind() == "rollback_unavailable" {
                Some("install two verified runtimes before rolling back")
            } else {
                None
            };
            let code = fail(args.json, error_kind(&error), error);
            if let Some(hint) = hint {
                if !args.json {
                    eprintln!("hint: {hint}");
                }
            }
            code
        }
    }
}

#[derive(Debug, Args)]
pub struct BackupArgs {
    #[arg(long)]
    pub output: Option<PathBuf>,
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_backup(args: BackupArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let output = match &args.output {
        Some(path) => match absolutize_clean(path) {
            Ok(path) => Some(path),
            Err(error) => return fail(args.json, error_kind(&error), error),
        },
        None => None,
    };
    match create_backup(&config_path, &data_dir, output.as_deref()) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!("backup created: {}", report.path.display());
                println!("sha256: {}", report.sha256);
                println!("size_bytes: {}", report.size_bytes);
                println!("config_included: {}", report.config_included);
                println!(
                    "config_snapshot_included: {}",
                    report.config_snapshot_included
                );
                println!("feed_state_included: {}", report.feed_state_included);
                println!(
                    "installed_metadata_included: {}",
                    report.installed_metadata_included
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(args.json, error_kind(&error), error),
    }
}

#[derive(Debug, Args)]
pub struct RestoreArgs {
    pub archive: PathBuf,
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long, default_value = "fail")]
    pub conflict: String,
    #[arg(long)]
    pub json: bool,
}

pub fn run_restore(args: RestoreArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let mode = match RestoreConflictMode::parse(&args.conflict) {
        Ok(mode) => mode,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let archive = match absolutize_clean(&args.archive) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    match restore_backup(&archive, &config_path, &data_dir, mode) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!(
                    "backup restored: {} (mode {})",
                    archive.display(),
                    report.mode
                );
                println!(
                    "config written: {} (imported {}, renamed {}, skipped identical {}, skipped conflicts {})",
                    report.config.written,
                    report.config.profiles_imported.len(),
                    report.config.profiles_renamed.len(),
                    report.config.profiles_skipped_identical.len(),
                    report.config.profiles_skipped_conflicts.len()
                );
                if let Some(default) = &report.config.default_profile {
                    println!(
                        "default profile: {} (preserved: {})",
                        default, report.config.default_profile_preserved
                    );
                }
                for rename in &report.config.profiles_renamed {
                    println!("renamed profile: {} -> {}", rename.from, rename.to);
                }
                for conflict in &report.config.conflicts {
                    println!("profile conflict: {conflict}");
                }
                println!(
                    "feed metadata restored: {} skipped identical: {} skipped conflicts: {} overwritten: {}",
                    report.feed.restored.len(),
                    report.feed.skipped_identical.len(),
                    report.feed.skipped_conflicts.len(),
                    report.feed.overwritten.len()
                );
                if !report.content_paths.missing.is_empty() {
                    println!(
                        "missing content paths (not downloaded): {}",
                        report.content_paths.missing.join(", ")
                    );
                }
                println!("info_files_modified: {}", report.info_files_modified);
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let kind = error_kind(&error);
            let is_conflict = kind == "conflict";
            let code = fail(args.json, kind, &error);
            if is_conflict && !args.json {
                eprintln!("hint: retry with --conflict rename or --conflict overwrite");
            }
            code
        }
    }
}

#[derive(Debug, Args)]
pub struct RepairArgs {
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_repair(args: RepairArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    match repair(&config_path, &data_dir) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!(
                    "repair changed: {} (config_valid: {}, config_recovered: {}, feed staging cleaned: {})",
                    report.changed,
                    report.config_valid,
                    report.config_recovered,
                    report.feed_staging_cleaned
                );
                for action in &report.actions {
                    println!("action: {} - {}", action.kind, action.detail);
                }
                for issue in &report.remaining_issues {
                    println!("remaining issue: {} - {}", issue.code, issue.message);
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(args.json, error_kind(&error), error),
    }
}

#[derive(Debug, Args)]
pub struct HostPlanArgs {
    #[arg(long)]
    pub profile: Option<String>,
    #[arg(long)]
    pub config: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_host_plan(args: HostPlanArgs) -> ExitCode {
    let config_path = match resolve_config(&args.config) {
        Ok(path) => path,
        Err(error) => return fail(args.json, error_kind(&error), error),
    };
    match build_host_plan(&config_path, args.profile.as_deref(), None) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!(
                    "host plan (read-only): profile {}, session {}{}",
                    report.profile,
                    report.session,
                    if report.session_fallback {
                        " (fallback)"
                    } else {
                        ""
                    }
                );
                for action in &report.actions {
                    println!(
                        "action: {} -> {} (root: {}, applied: {})",
                        action.action, action.target_path, action.requires_root, action.applied
                    );
                }
                for note in &report.notes {
                    println!("note: {note}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(args.json, error_kind(&error), error),
    }
}

#[derive(Debug, Args)]
pub struct SteamShortcutArgs {
    #[arg(long)]
    pub output_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

pub fn run_steam_shortcut(args: SteamShortcutArgs) -> ExitCode {
    match create_steam_shortcut(args.output_dir.as_deref()) {
        Ok(report) => {
            if args.json {
                if !print_json(&report) {
                    return ExitCode::from(1);
                }
            } else {
                println!("desktop_file: {}", report.desktop_file.display());
                println!("readme_file: {}", report.readme_file.display());
                println!("steam_vdf_modified: {}", report.steam_vdf_modified);
                println!("root_required: {}", report.root_required);
                for instruction in &report.instructions {
                    println!("next: {instruction}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => fail(args.json, error_kind(&error), error),
    }
}
