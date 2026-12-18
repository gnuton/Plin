#![forbid(unsafe_code)]
//! Plin daemon, launch supervisor, diagnostics, and maintenance library.
//!
//! The daemon exposes the same authenticated JSON/SSE API on loopback HTTP
//! (`127.0.0.1`) and a user-private Unix domain socket
//! (`$XDG_RUNTIME_DIR/plin/plind.sock`). No network listener is ever bound to a
//! non-loopback address, and the `plind` CLI never exposes test transport
//! overrides or secret material.

pub mod archive;
pub mod backup;
pub mod diagnostics;
pub mod error;
pub mod events;
pub mod hostplan;
pub mod http;
pub mod log;
pub mod redact;
pub mod repair;
pub mod runtime_ops;
pub mod server;
pub mod steam;
pub mod supervisor;
pub mod util;
pub mod web;

pub use backup::{create_backup, restore_backup, BackupReport, RestoreConflictMode, RestoreReport};
pub use diagnostics::{
    diagnostics_summary, export_diagnostics, DiagnosticsContext, DiagnosticsExport,
    DiagnosticsSummary,
};
pub use error::DaemonError;
pub use events::{EventBus, EventEnvelope};
pub use hostplan::{build_host_plan, HostPlanAction, HostPlanReport};
pub use http::{HttpResponse, Request, RequestHead};
pub use log::{LogWriter, DEFAULT_LOG_BACKUPS, DEFAULT_LOG_MAX_BYTES};
pub use redact::{is_sensitive_key, redact_json_value, RedactionContext};
pub use repair::{repair, RepairAction, RepairIssue, RepairReport};
pub use runtime_ops::{
    apply_profile, apply_profile_default, rollback_runtime, verify_runtime, ProfileApplyReport,
    RollbackReport, RuntimeVerifyReport,
};
pub use server::{Daemon, DaemonInfo, DaemonOptions};
pub use steam::{create_steam_shortcut, SteamShortcutReport};
pub use supervisor::{
    execute_launch, load_history, report_file, run_launch_blocking, validate_launch_request,
    AcceptedLaunch, CancelFlag, CancelResponse, LaunchArtifacts, LaunchContext, LaunchList,
    LaunchProgress, LaunchReport, LaunchRequest, LaunchState, LaunchSummary, StateTransition,
    Supervisor, DEFAULT_GRACE_PERIOD, LAUNCH_SCHEMA, MAX_HISTORY,
};
pub use web::{StaticWeb, INDEX_CSP, SESSION_PLACEHOLDER};
