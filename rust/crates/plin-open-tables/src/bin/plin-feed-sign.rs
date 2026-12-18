//! Offline Open Tables feed signing helper.
//!
//! Usage: `plin-feed-sign <input-feed.json> <key-file.json> <output-feed.json>`
//!
//! Reads an unsigned or already-signed feed manifest plus an Ed25519 key file
//! (`private_key` or `seed`, base64 32-byte seed), validates the manifest
//! fields/curation policy, adds or replaces the signature for the key's
//! `key_id`, and atomically writes the signed manifest. It never prints or
//! logs private key material and is never invoked automatically by tests/CI.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use plin_open_tables::{read_manifest_bytes, sign_feed, Feed, Limits, NetworkPolicy, SignerKey};

const USAGE: &str = "usage: plin-feed-sign <input-feed.json> <key-file.json> <output-feed.json>";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.len() != 3 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let input_path = PathBuf::from(&args[0]);
    let key_path = PathBuf::from(&args[1]);
    let output_path = PathBuf::from(&args[2]);
    match run(&input_path, &key_path, &output_path) {
        Ok((key_id, signature_count)) => {
            println!(
                "signed feed {} with key_id {} ({} signature(s))",
                output_path.display(),
                key_id,
                signature_count
            );
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: signing failed: {error}");
            ExitCode::from(1)
        }
    }
}

fn run(
    input_path: &Path,
    key_path: &Path,
    output_path: &Path,
) -> Result<(String, usize), plin_open_tables::FeedError> {
    let limits = Limits::default();
    let policy = NetworkPolicy::production();
    let bytes = read_manifest_bytes(input_path, &limits)?;
    let mut feed = Feed::from_unsigned_json_bytes(&bytes, &limits)?;
    feed.validate_fields(&limits, &policy)?;
    let key = SignerKey::from_file(key_path)?;
    sign_feed(&mut feed, key.signing_key(), key.key_id())?;
    // Sanity-check the signature with the derived key before writing output.
    let mut trust = plin_open_tables::TrustStore::new();
    trust.add_key(
        key.key_id(),
        key.signing_key().verifying_key().to_bytes(),
        key.test_only(),
    )?;
    let class = plin_open_tables::classify_feed_id(&feed.feed_id)?;
    match (class, key.test_only()) {
        (plin_open_tables::FeedClass::Production, true) => {
            return Err(
                plin_open_tables::FeedError::TestKeyNotAllowedForProduction {
                    key_id: key.key_id().to_string(),
                    feed_id: feed.feed_id,
                },
            )
        }
        (plin_open_tables::FeedClass::Test, false) => {
            return Err(plin_open_tables::FeedError::NonTestKeyForTestFeed {
                key_id: key.key_id().to_string(),
                feed_id: feed.feed_id,
            })
        }
        _ => {}
    }
    feed.verify(&trust, &policy, &limits)?;
    let output = feed.to_json_pretty()?;
    plin_core::atomic_write(output_path, &output)?;
    Ok((key.key_id().to_string(), feed.signatures.len()))
}
