mod detect;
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
                  Open Tables feed (validate, list, status, enable, disable, install, uninstall)."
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
    }
}
