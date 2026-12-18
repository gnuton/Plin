use std::path::Path;
use std::process::ExitCode;

use plin_config::{Config, ConfigError};
use plin_core::XdgPaths;
use serde::Serialize;

#[derive(Debug, Serialize)]
struct ErrorEntry {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    message: String,
}

#[derive(Debug, Serialize)]
struct ValidReport {
    valid: bool,
    path: String,
    schema: u32,
    default_profile: String,
    profiles: Vec<String>,
    errors: Vec<ErrorEntry>,
}

#[derive(Debug, Serialize)]
struct InvalidReport {
    valid: bool,
    path: String,
    errors: Vec<ErrorEntry>,
}

pub fn run(path: &Path, json: bool) -> ExitCode {
    match Config::load_strict(path) {
        Ok(config) => {
            let profiles: Vec<String> = config.profiles.keys().cloned().collect();
            if json {
                let report = ValidReport {
                    valid: true,
                    path: path.display().to_string(),
                    schema: config.schema,
                    default_profile: config.preferences.default_profile.clone(),
                    profiles,
                    errors: Vec::new(),
                };
                match serde_json::to_string_pretty(&report) {
                    Ok(output) => println!("{output}"),
                    Err(error) => {
                        eprintln!("error: failed to encode JSON report: {error}");
                        return ExitCode::from(1);
                    }
                }
            } else {
                println!(
                    "Valid schema-{} configuration: {} (default profile: {}; {} profile(s))",
                    config.schema,
                    path.display(),
                    config.preferences.default_profile,
                    config.profiles.len()
                );
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            if json {
                let report = InvalidReport {
                    valid: false,
                    path: path.display().to_string(),
                    errors: error_entries(&error),
                };
                match serde_json::to_string_pretty(&report) {
                    Ok(output) => println!("{output}"),
                    Err(json_error) => {
                        eprintln!("error: failed to encode JSON report: {json_error}");
                    }
                }
            } else {
                if error.issues().is_empty() {
                    eprintln!("error: invalid configuration {}: {error}", path.display());
                } else {
                    eprintln!("error: invalid configuration {}", path.display());
                    for issue in error.issues() {
                        eprintln!("  {issue}");
                    }
                }
                eprintln!(
                    "hint: run `plin validate-config {}` after fixing the file, or inspect XDG config paths such as {}",
                    path.display(),
                    XdgPaths::from_env()
                        .map(|paths| paths.config_file().display().to_string())
                        .unwrap_or_else(|_| "$XDG_CONFIG_HOME/plin/config.toml".to_string())
                );
            }
            ExitCode::from(1)
        }
    }
}

fn error_entries(error: &ConfigError) -> Vec<ErrorEntry> {
    let issues = error.issues();
    if issues.is_empty() {
        vec![ErrorEntry {
            kind: error.kind(),
            path: None,
            message: error.to_string(),
        }]
    } else {
        issues
            .iter()
            .map(|issue| ErrorEntry {
                kind: "validation",
                path: Some(issue.path.clone()),
                message: issue.message.clone(),
            })
            .collect()
    }
}
