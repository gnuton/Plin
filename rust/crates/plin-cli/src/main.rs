mod detect;
mod extra;
mod feed;
mod validate;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

/// Plin command-line interface.
#[derive(Debug, Parser)]
#[command(
    name = "plin",
    version,
    about = "Plin Linux virtual pinball bundle CLI (walking skeleton)",
    long_about = "Plin is a Linux virtual pinball bundle. This walking-skeleton CLI supports \
                  configuration validation, lightweight environment detection, and the opt-in \
                  Open Tables feed (validate, list, status, enable, disable, install, uninstall), supervised launch, diagnostics export, profiles, runtime verification/rollback, backup/restore, repair, host plan, and Steam shortcut helper."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Validate a schema-1 Plin TOML configuration file.
    ValidateConfig(ValidateConfigArgs),
    /// Report lightweight environment and version information.
    Detect(DetectArgs),
    /// Manage the opt-in signed Open Tables feed.
    Feed(feed::FeedArgs),
    /// Headless supervised table launch (no daemon required).
    Launch(extra::LaunchArgs),
    /// Export redacted diagnostics or inspect summary metadata.
    Diagnostics(extra::DiagnosticsArgs),
    /// Manage configuration profiles.
    Profile(extra::ProfileArgs),
    /// Verify a signed runtime manifest and payload.
    Runtime(extra::RuntimeArgs),
    /// Roll back the active runtime to the previous installed runtime.
    Rollback(extra::RollbackArgs),
    /// Create or restore content-free configuration/feed-metadata backups.
    Backup(extra::BackupArgs),
    /// Restore a content-free configuration/feed-metadata backup.
    Restore(extra::RestoreArgs),
    /// Run idempotent config/feed/runtime repair checks.
    Repair(extra::RepairArgs),
    /// Print a read-only allowlisted host integration plan.
    HostPlan(extra::HostPlanArgs),
    /// Generate a non-destructive Steam non-Steam shortcut launcher and instructions.
    SteamShortcut(extra::SteamShortcutArgs),
}

#[derive(Debug, Args)]
struct ValidateConfigArgs {
    /// Path to the configuration TOML file.
    path: PathBuf,
    /// Emit a structured JSON report instead of human-readable text.
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct DetectArgs {
    /// Emit a structured JSON report instead of human-readable text.
    #[arg(long)]
    json: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::ValidateConfig(args) => validate::run(&args.path, args.json),
        Commands::Detect(args) => detect::run(args.json),
        Commands::Feed(args) => feed::run(args),
        Commands::Launch(args) => extra::run_launch(args),
        Commands::Diagnostics(args) => extra::run_diagnostics(args),
        Commands::Profile(args) => extra::run_profile(args),
        Commands::Runtime(args) => extra::run_runtime(args),
        Commands::Rollback(args) => extra::run_rollback(args),
        Commands::Backup(args) => extra::run_backup(args),
        Commands::Restore(args) => extra::run_restore(args),
        Commands::Repair(args) => extra::run_repair(args),
        Commands::HostPlan(args) => extra::run_host_plan(args),
        Commands::SteamShortcut(args) => extra::run_steam_shortcut(args),
    }
}
