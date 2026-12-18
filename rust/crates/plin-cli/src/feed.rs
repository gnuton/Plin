use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Subcommand};
use plin_core::XdgPaths;
use plin_open_tables::{
    load_verified_manifest, DownloadContext, FeedEntry, FeedError, FeedStore, HttpsTransport,
    InstalledEntry, KeyInfo, Limits, NetworkPolicy, SystemResolver, Transport, TrustStore,
};
use serde::Serialize;

#[derive(Debug, Args)]
pub struct FeedArgs {
    #[command(subcommand)]
    pub command: FeedCommand,
}

#[derive(Debug, Subcommand)]
pub enum FeedCommand {
    /// Validate a signed feed manifest against trusted keys and policy.
    Validate(FeedValidateArgs),
    /// List validated manifest entries without downloading anything.
    List(FeedListArgs),
    /// Show opt-in state, trusted keys, accepted versions, and installed entries.
    Status(FeedStatusArgs),
    /// Explicitly opt in to the Open Tables feed by accepting its policy.
    Enable(FeedEnableArgs),
    /// Turn the Open Tables feed off.
    Disable(FeedDisableArgs),
    /// Download, verify, and atomically install one manifest entry.
    Install(FeedInstallArgs),
    /// Remove an installed entry and its provenance record.
    Uninstall(FeedUninstallArgs),
}

#[derive(Debug, Args)]
pub struct FeedValidateArgs {
    pub manifest: PathBuf,
    #[arg(long)]
    pub keys_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedListArgs {
    pub manifest: PathBuf,
    #[arg(long)]
    pub keys_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedStatusArgs {
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub keys_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedEnableArgs {
    #[arg(long)]
    pub accept_policy: bool,
    #[arg(long)]
    pub automation: bool,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedDisableArgs {
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedInstallArgs {
    pub manifest: PathBuf,
    pub entry_id: String,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub keys_dir: Option<PathBuf>,
    /// Require explicit feed automation opt-in for this install.
    #[arg(long)]
    pub auto: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct FeedUninstallArgs {
    pub entry_id: String,
    #[arg(long)]
    pub data_dir: Option<PathBuf>,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    kind: &'static str,
    message: String,
}

#[derive(Debug, Serialize)]
struct ValidateReport {
    valid: bool,
    path: String,
    feed_id: String,
    feed_version: u64,
    generated_at: String,
    entries: usize,
    manifest_sha256: String,
    signatures: Vec<SignatureSummary>,
    errors: Vec<ErrorBody>,
}

#[derive(Debug, Serialize)]
struct SignatureSummary {
    key_id: String,
    algorithm: String,
}

#[derive(Debug, Serialize)]
struct ListReport {
    valid: bool,
    feed_id: String,
    feed_version: u64,
    generated_at: String,
    manifest_sha256: String,
    entries: Vec<FeedEntry>,
}

#[derive(Debug, Serialize)]
struct StatusReport {
    data_dir: String,
    enabled: bool,
    automation_enabled: bool,
    policy_accepted: bool,
    accepted_policy_at: Option<String>,
    trusted_keys: Vec<KeyInfo>,
    last_feed_versions: std::collections::BTreeMap<String, plin_open_tables::FeedCursor>,
    installed: Vec<InstalledEntry>,
}

#[derive(Debug, Serialize)]
struct EnableReport {
    data_dir: String,
    enabled: bool,
    automation_enabled: bool,
    policy_accepted: bool,
    accepted_policy_at: Option<String>,
}

#[derive(Debug, Serialize)]
struct InstallReport {
    installed: bool,
    #[serde(flatten)]
    outcome: plin_open_tables::InstallOutcome,
}

#[derive(Debug, Serialize)]
struct UninstallReport {
    removed: bool,
    #[serde(flatten)]
    outcome: plin_open_tables::UninstallOutcome,
}

#[derive(Debug, Serialize)]
struct GenericFailure {
    ok: bool,
    error: ErrorBody,
}

pub fn run(args: FeedArgs) -> ExitCode {
    match args.command {
        FeedCommand::Validate(args) => run_validate(&args),
        FeedCommand::List(args) => run_list(&args),
        FeedCommand::Status(args) => run_status(&args),
        FeedCommand::Enable(args) => run_enable(&args),
        FeedCommand::Disable(args) => run_disable(&args),
        FeedCommand::Install(args) => run_install(&args),
        FeedCommand::Uninstall(args) => run_uninstall(&args),
    }
}

fn resolve_data_dir(data_dir: &Option<PathBuf>) -> Result<PathBuf, FeedError> {
    if let Some(path) = data_dir {
        if path.as_os_str().is_empty() {
            return Err(FeedError::InvalidState {
                message: "data directory must not be empty".to_string(),
            });
        }
        return Ok(path.clone());
    }
    Ok(XdgPaths::from_env()?.data_dir())
}

fn load_trust(keys_dir: &Option<PathBuf>) -> Result<TrustStore, FeedError> {
    match keys_dir {
        Some(dir) => TrustStore::from_dir(dir),
        None => TrustStore::from_embedded_production(),
    }
}

fn print_json<T: Serialize>(report: &T) -> Result<(), FeedError> {
    let text = serde_json::to_string_pretty(report).map_err(|error| FeedError::InvalidState {
        message: format!("failed to encode JSON report: {error}"),
    })?;
    println!("{text}");
    Ok(())
}

fn generic_failure(json: bool, error: FeedError, hint: Option<&str>) -> ExitCode {
    if json {
        let report = GenericFailure {
            ok: false,
            error: ErrorBody {
                kind: error.kind(),
                message: error.to_string(),
            },
        };
        if let Err(json_error) = print_json(&report) {
            eprintln!("error: {json_error}");
        }
    } else {
        eprintln!("error: {error}");
        if let Some(hint) = hint {
            eprintln!("hint: {hint}");
        }
    }
    ExitCode::from(1)
}

fn run_validate(args: &FeedValidateArgs) -> ExitCode {
    let trust = match load_trust(&args.keys_dir) {
        Ok(trust) => trust,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    match load_verified_manifest(&args.manifest, &trust, &policy, &limits) {
        Ok(verified) => {
            let signatures = verified
                .feed
                .signatures
                .iter()
                .map(|signature| SignatureSummary {
                    key_id: signature.key_id.clone(),
                    algorithm: signature.algorithm.clone(),
                })
                .collect::<Vec<_>>();
            if args.json {
                let report = ValidateReport {
                    valid: true,
                    path: args.manifest.display().to_string(),
                    feed_id: verified.feed.feed_id.clone(),
                    feed_version: verified.feed.feed_version,
                    generated_at: verified.feed.generated_at.clone(),
                    entries: verified.feed.entries.len(),
                    manifest_sha256: verified.manifest_sha256,
                    signatures,
                    errors: Vec::new(),
                };
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!(
                    "Valid Open Tables feed {} version {} ({} entry/entries, {} signature(s)); manifest sha256 {}",
                    verified.feed.feed_id,
                    verified.feed.feed_version,
                    verified.feed.entries.len(),
                    verified.feed.signatures.len(),
                    verified.manifest_sha256
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if args.json {
                let report = ValidateReport {
                    valid: false,
                    path: args.manifest.display().to_string(),
                    feed_id: String::new(),
                    feed_version: 0,
                    generated_at: String::new(),
                    entries: 0,
                    manifest_sha256: String::new(),
                    signatures: Vec::new(),
                    errors: vec![ErrorBody {
                        kind: error.kind(),
                        message: error.to_string(),
                    }],
                };
                if let Err(json_error) = print_json(&report) {
                    eprintln!("error: {json_error}");
                }
            } else {
                eprintln!(
                    "error: invalid Open Tables feed manifest {}: {error}",
                    args.manifest.display()
                );
            }
            ExitCode::from(1)
        }
    }
}

fn run_list(args: &FeedListArgs) -> ExitCode {
    let trust = match load_trust(&args.keys_dir) {
        Ok(trust) => trust,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    match load_verified_manifest(&args.manifest, &trust, &policy, &limits) {
        Ok(verified) => {
            if args.json {
                let report = ListReport {
                    valid: true,
                    feed_id: verified.feed.feed_id,
                    feed_version: verified.feed.feed_version,
                    generated_at: verified.feed.generated_at,
                    manifest_sha256: verified.manifest_sha256,
                    entries: verified.feed.entries,
                };
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!(
                    "{} version {} ({} entry/entries)",
                    verified.feed.feed_id,
                    verified.feed.feed_version,
                    verified.feed.entries.len()
                );
                for entry in &verified.feed.entries {
                    println!(
                        "{}\t{}\t{}\t{}\t{} bytes\t{}",
                        entry.id,
                        entry.version,
                        entry.license,
                        entry.title,
                        entry.size_bytes,
                        entry.attribution
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => generic_failure(args.json, error, None),
    }
}

fn run_status(args: &FeedStatusArgs) -> ExitCode {
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let trust = match load_trust(&args.keys_dir) {
        Ok(trust) => trust,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let store = FeedStore::new(&data_dir);
    match store.status() {
        Ok(status) => {
            let report = StatusReport {
                data_dir: data_dir.display().to_string(),
                enabled: status.enabled,
                automation_enabled: status.automation_enabled,
                policy_accepted: status.policy_accepted,
                accepted_policy_at: status.accepted_policy_at,
                trusted_keys: trust.keys_info(),
                last_feed_versions: status.last_feeds,
                installed: status.installed,
            };
            if args.json {
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!("data_dir: {}", report.data_dir);
                println!("enabled: {}", report.enabled);
                println!("automation_enabled: {}", report.automation_enabled);
                println!("policy_accepted: {}", report.policy_accepted);
                println!(
                    "trusted_keys: {}",
                    if report.trusted_keys.is_empty() {
                        "none".to_string()
                    } else {
                        report
                            .trusted_keys
                            .iter()
                            .map(|key| {
                                if key.test_only {
                                    format!("{} (test-only)", key.key_id)
                                } else {
                                    key.key_id.clone()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(", ")
                    }
                );
                if report.last_feed_versions.is_empty() {
                    println!("last_feed_versions: none");
                } else {
                    for (feed_id, cursor) in &report.last_feed_versions {
                        println!(
                            "last_feed_version: {} = {} (manifest sha256 {})",
                            feed_id, cursor.feed_version, cursor.manifest_sha256
                        );
                    }
                }
                if report.installed.is_empty() {
                    println!("installed: none");
                } else {
                    for entry in &report.installed {
                        println!(
                            "installed: {} version {} ({}, license {}) at {}",
                            entry.entry_id,
                            entry.version,
                            entry.title,
                            entry.license,
                            entry.relative_path
                        );
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(error) => generic_failure(
            args.json,
            error,
            Some("inspect the Plin data directory or remove corrupt feed state files"),
        ),
    }
}

fn run_enable(args: &FeedEnableArgs) -> ExitCode {
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let store = FeedStore::new(&data_dir);
    match store.enable(args.accept_policy, args.automation) {
        Ok(state) => {
            let report = EnableReport {
                data_dir: data_dir.display().to_string(),
                enabled: state.enabled,
                automation_enabled: state.automation_enabled,
                policy_accepted: state.policy_accepted,
                accepted_policy_at: state.accepted_policy_at,
            };
            if args.json {
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!(
                    "Open Tables feed enabled at {} (policy accepted; automation {})",
                    report.data_dir,
                    if report.automation_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let hint = if matches!(error, FeedError::PolicyNotAccepted) {
                Some("run `plin feed enable --accept-policy` to accept the curation and automation policy")
            } else {
                None
            };
            generic_failure(args.json, error, hint)
        }
    }
}

fn run_disable(args: &FeedDisableArgs) -> ExitCode {
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let store = FeedStore::new(&data_dir);
    match store.disable() {
        Ok(state) => {
            let report = EnableReport {
                data_dir: data_dir.display().to_string(),
                enabled: state.enabled,
                automation_enabled: state.automation_enabled,
                policy_accepted: state.policy_accepted,
                accepted_policy_at: state.accepted_policy_at,
            };
            if args.json {
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!("Open Tables feed disabled at {}", report.data_dir);
            }
            ExitCode::SUCCESS
        }
        Err(error) => generic_failure(args.json, error, None),
    }
}

fn run_install(args: &FeedInstallArgs) -> ExitCode {
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let trust = match load_trust(&args.keys_dir) {
        Ok(trust) => trust,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = SystemResolver;
    let transport = HttpsTransport::new();
    run_install_with(
        args, &data_dir, &trust, &policy, &limits, &resolver, &transport,
    )
}

fn run_install_with(
    args: &FeedInstallArgs,
    data_dir: &Path,
    trust: &TrustStore,
    policy: &NetworkPolicy,
    limits: &Limits,
    resolver: &dyn plin_open_tables::HostResolver,
    transport: &dyn Transport,
) -> ExitCode {
    let store = FeedStore::new(data_dir);
    let context = DownloadContext::new(policy, limits, resolver, transport);
    match store.install(&args.manifest, &args.entry_id, &context, trust, args.auto) {
        Ok(outcome) => {
            let report = InstallReport {
                installed: true,
                outcome: outcome.clone(),
            };
            if args.json {
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!(
                    "Installed {} version {} from feed {} v{} to {}",
                    report.outcome.entry_id,
                    report.outcome.version,
                    report.outcome.feed_id,
                    report.outcome.feed_version,
                    report.outcome.path.display()
                );
                println!(
                    "Attribution: {} (license: {})",
                    report.outcome.attribution, report.outcome.license
                );
                println!("Provenance: {}", report.outcome.provenance_path.display());
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            let hint = match error {
                FeedError::FeedDisabled => {
                    Some("run `plin feed enable --accept-policy` before installing entries")
                }
                FeedError::AutomationDisabled => {
                    Some("re-run with `plin feed enable --accept-policy --automation` for automated installs")
                }
                _ => None,
            };
            generic_failure(args.json, error, hint)
        }
    }
}

fn run_uninstall(args: &FeedUninstallArgs) -> ExitCode {
    let data_dir = match resolve_data_dir(&args.data_dir) {
        Ok(path) => path,
        Err(error) => return generic_failure(args.json, error, None),
    };
    let store = FeedStore::new(&data_dir);
    match store.uninstall(&args.entry_id) {
        Ok(outcome) => {
            let report = UninstallReport {
                removed: true,
                outcome: outcome.clone(),
            };
            if args.json {
                if let Err(error) = print_json(&report) {
                    return generic_failure(false, error, None);
                }
            } else {
                println!(
                    "Uninstalled feed entry {} (removed {})",
                    report.outcome.entry_id,
                    report.outcome.removed_path.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => generic_failure(args.json, error, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plin_open_tables::{
        encode_lower_hex, sign_feed, Feed, FeedEntry, FixtureReply, FixtureTransport,
        StaticResolver, TrustStore,
    };
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::net::{IpAddr, Ipv4Addr};

    fn signing_key(seed: u8) -> plin_open_tables::SigningKey {
        plin_open_tables::SigningKey::from_bytes(&[seed; 32])
    }

    fn fixture_entry(size: u64, sha256: &str) -> FeedEntry {
        FeedEntry {
            id: "org.plin.demo-table".to_string(),
            title: "Plin Demo Table".to_string(),
            authors: vec!["Plin contributors".to_string()],
            license: "CC-BY-4.0".to_string(),
            license_url: "https://fixtures.example/license".to_string(),
            evidence_url: "https://fixtures.example/evidence".to_string(),
            source_url: "https://fixtures.example/source".to_string(),
            download_url: "https://fixtures.example/demo-table-1.2.0.vpx".to_string(),
            sha256: sha256.to_string(),
            size_bytes: size,
            version: "1.2.0".to_string(),
            rom_free: true,
            automation_allowed: true,
            redistribution_allowed: true,
            third_party_assets_cleared: true,
            attribution: "Plin Demo Table by Plin contributors, CC-BY-4.0".to_string(),
            compatibility: plin_open_tables::Compatibility {
                runtime: "vpx109".to_string(),
                min_runtime_version: "10.9.0".to_string(),
                required_plugins: Vec::new(),
            },
        }
    }

    fn signed_fixture_manifest(dir: &Path, payload: &[u8]) -> (PathBuf, TrustStore) {
        let key = signing_key(1);
        let digest = encode_lower_hex(&Sha256::digest(payload));
        let mut feed = Feed {
            schema: 1,
            feed_id: "test.open-tables".to_string(),
            feed_version: 1,
            generated_at: "2026-12-18T12:00:00Z".to_string(),
            entries: vec![fixture_entry(payload.len() as u64, &digest)],
            signatures: Vec::new(),
        };
        sign_feed(&mut feed, &key, "test-key").unwrap();
        let path = dir.join("feed.json");
        fs::write(&path, feed.to_json_pretty().unwrap()).unwrap();
        let mut trust = TrustStore::new();
        trust
            .add_key("test-key", key.verifying_key().to_bytes(), true)
            .unwrap();
        (path, trust)
    }

    #[test]
    fn install_handler_runs_with_injected_transport_under_production_policy() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let payload = b"synthetic-vpx-payload-for-cli-handler-test";
        let (manifest, trust) = signed_fixture_manifest(dir.path(), payload);
        let store = FeedStore::new(&data_dir);
        store.enable(true, false).unwrap();
        let resolver = StaticResolver::new().with_host(
            "fixtures.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        );
        let transport = FixtureTransport::new()
            .with_reply(
                "https://fixtures.example/demo-table-1.2.0.vpx",
                FixtureReply::ok(payload.to_vec()),
            )
            .with_reply(
                "https://fixtures.example/license",
                FixtureReply::ok(b"license"),
            );
        let args = FeedInstallArgs {
            manifest,
            entry_id: "org.plin.demo-table".to_string(),
            data_dir: Some(data_dir.clone()),
            keys_dir: None,
            auto: false,
            json: true,
        };
        let code = run_install_with(
            &args,
            &data_dir,
            &trust,
            &NetworkPolicy::production(),
            &Limits::default(),
            &resolver,
            &transport,
        );
        assert_eq!(code, ExitCode::SUCCESS);
        let installed = store.installed().unwrap();
        assert!(installed.entries.contains_key("org.plin.demo-table"));
        let active = data_dir.join("library/open-tables/org.plin.demo-table/demo-table-1.2.0.vpx");
        assert_eq!(fs::read(active).unwrap(), payload);
        assert!(store.provenance_path("org.plin.demo-table").is_file());
    }

    #[test]
    fn auto_install_requires_automation_opt_in_through_handler() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let payload = b"payload";
        let (manifest, trust) = signed_fixture_manifest(dir.path(), payload);
        let store = FeedStore::new(&data_dir);
        store.enable(true, false).unwrap();
        let resolver = StaticResolver::new().with_host(
            "fixtures.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        );
        let transport = FixtureTransport::new();
        let args = FeedInstallArgs {
            manifest,
            entry_id: "org.plin.demo-table".to_string(),
            data_dir: None,
            keys_dir: None,
            auto: true,
            json: false,
        };
        let code = run_install_with(
            &args,
            &data_dir,
            &trust,
            &NetworkPolicy::production(),
            &Limits::default(),
            &resolver,
            &transport,
        );
        assert_eq!(code, ExitCode::from(1));
        assert!(store.installed().unwrap().entries.is_empty());
    }
}
