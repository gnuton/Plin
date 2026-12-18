use std::io::Write;
use std::net::IpAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::Parser;
use plind::{Daemon, DaemonOptions};
use signal_hook::consts::signal::{SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

#[derive(Debug, Parser)]
#[command(
    name = "plind",
    version,
    about = "Plin loopback daemon (HTTP/JSON + SSE and Unix socket)"
)]
struct Args {
    /// Loopback address to bind (non-loopback addresses are refused).
    #[arg(long, default_value = "127.0.0.1")]
    listen_addr: String,
    /// Loopback HTTP port; 0 selects an ephemeral port.
    #[arg(long, default_value_t = 0)]
    listen_port: u16,
    /// Plin runtime directory for socket, lock, and state (defaults to $XDG_RUNTIME_DIR/plin).
    #[arg(long)]
    runtime_dir: Option<PathBuf>,
    /// Plin data directory (defaults to $XDG_DATA_HOME/plin).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Configuration TOML path (defaults to $XDG_CONFIG_HOME/plin/config.toml).
    #[arg(long)]
    config: Option<PathBuf>,
    /// Directory of trusted Open Tables public keys (tests/dev override; default embedded production public key).
    #[arg(long)]
    keys_dir: Option<PathBuf>,
    /// Serve the built setup/control UI from this directory (for example web/dist).
    #[arg(long)]
    web_dir: Option<PathBuf>,
    /// Cancel grace period before SIGKILL for supervised launches (default 5000 ms).
    #[arg(long, default_value_t = 5000)]
    grace_ms: u64,
    /// Structured daemon log size cap before rotation.
    #[arg(long, default_value_t = plind::DEFAULT_LOG_MAX_BYTES)]
    log_max_bytes: u64,
    /// Rotated daemon log backups to retain.
    #[arg(long, default_value_t = plind::DEFAULT_LOG_BACKUPS)]
    log_backups: usize,
}

fn http_url(host: &str, port: u16) -> String {
    let parsed = host.parse::<IpAddr>().ok();
    if matches!(parsed, Some(IpAddr::V6(_))) {
        format!("http://[{host}]:{port}")
    } else {
        format!("http://{host}:{port}")
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    let options = DaemonOptions {
        config_path: args.config,
        data_dir: args.data_dir,
        runtime_dir: args.runtime_dir,
        listen_addr: args.listen_addr,
        listen_port: args.listen_port,
        keys_dir: args.keys_dir,
        web_dir: args.web_dir,
        grace_period: Duration::from_millis(args.grace_ms),
        log_max_bytes: args.log_max_bytes,
        log_backups: args.log_backups,
        ..DaemonOptions::default()
    };
    let daemon = match Daemon::start(options) {
        Ok(daemon) => daemon,
        Err(error) => {
            eprintln!("error: {error}");
            if error.kind() == "conflict" {
                eprintln!("hint: another plind instance already owns this runtime/data directory");
            } else if matches!(
                error.kind(),
                "web_dir_missing"
                    | "invalid_web_dir"
                    | "web_index_missing"
                    | "invalid_web_index"
                    | "web_index_placeholder_missing"
            ) {
                eprintln!(
                    "hint: build the control UI with `pnpm --dir web build` and pass `--web-dir web/dist`"
                );
            } else if error.kind() == "forbidden" {
                eprintln!("hint: plind only binds loopback addresses and refuses symlinked paths");
            }
            return ExitCode::from(1);
        }
    };
    let info = daemon.info().clone();
    {
        let mut stdout = std::io::stdout();
        let _ = writeln!(
            stdout,
            "plind {} (pid {})",
            env!("CARGO_PKG_VERSION"),
            info.pid
        );
        let _ = writeln!(
            stdout,
            "http: {}",
            http_url(&info.http_host, info.http_port)
        );
        let _ = writeln!(stdout, "unix_socket: {}", info.unix_socket.display());
        let _ = writeln!(stdout, "state_file: {}", info.state_path.display());
        let _ = writeln!(stdout, "runtime_dir: {}", info.runtime_dir.display());
        let _ = writeln!(stdout, "data_dir: {}", info.data_dir.display());
        let _ = writeln!(stdout, "config_path: {}", info.config_path.display());
        let _ = writeln!(
            stdout,
            "auth: per-session bearer token in the 0600 state file (not printed)"
        );
        let _ = stdout.flush();
    }

    let mut signals = match Signals::new([SIGINT, SIGTERM]) {
        Ok(signals) => signals,
        Err(error) => {
            eprintln!("error: failed to install signal handlers: {error}");
            daemon.shutdown();
            return ExitCode::from(1);
        }
    };
    if let Some(signal) = signals.forever().next() {
        let _ = signal;
    }
    daemon.shutdown();
    ExitCode::SUCCESS
}
