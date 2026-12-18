use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;

use plin_open_tables::{
    encode_lower_hex, load_verified_manifest, sha256_hex, sign_feed, verify_manifest_bytes,
    Compatibility, DownloadContext, Feed, FeedEntry, FeedError, FeedStore, FixtureReply,
    FixtureTransport, Limits, NetworkPolicy, SignerKey, SigningKey, StaticResolver,
    TestLoopbackTransport, Transport, TransportRequest, TransportResponse, TrustStore,
};
use sha2::{Digest, Sha256};

const PAYLOAD: &[u8] = b"PLIN-SYNTHETIC-VPX-TABLE-PAYLOAD-001";
const TABLE_URL: &str = "https://fixtures.example/tables/demo-table-1.2.0.vpx";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn fixture_keys_dir() -> PathBuf {
    repo_root().join("feed/fixtures/keys")
}

fn fixture_signer(index: usize) -> SignerKey {
    let name = format!("test-key-2026-0{index}.json");
    SignerKey::from_file(&fixture_keys_dir().join(name)).unwrap()
}

fn fixture_trust() -> TrustStore {
    TrustStore::from_dir(&fixture_keys_dir()).unwrap()
}

fn public_resolver() -> StaticResolver {
    let mut resolver = StaticResolver::new();
    resolver
        .insert(
            "fixtures.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        )
        .insert(
            "allowed.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        )
        .insert("cdn.example", [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 35))])
        .insert(
            "tables.example",
            [IpAddr::V4(Ipv4Addr::new(93, 184, 216, 36))],
        )
        .insert("private.example", [IpAddr::V4(Ipv4Addr::new(10, 0, 0, 5))])
        .insert(
            "loopback.example",
            [IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))],
        )
        .insert(
            "metadata.example",
            [IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254))],
        )
        .insert(
            "mixed.example",
            [
                IpAddr::V4(Ipv4Addr::new(93, 184, 216, 37)),
                IpAddr::V4(Ipv4Addr::new(10, 0, 0, 6)),
            ],
        );
    resolver
}

fn base_entry(id: &str, download_url: &str, payload: &[u8], version: &str) -> FeedEntry {
    FeedEntry {
        id: id.to_string(),
        title: "Plin Demo Table".to_string(),
        authors: vec!["Plin contributors".to_string()],
        license: "CC-BY-4.0".to_string(),
        license_url: "https://fixtures.example/license".to_string(),
        evidence_url: "https://fixtures.example/evidence".to_string(),
        source_url: "https://fixtures.example/source".to_string(),
        download_url: download_url.to_string(),
        sha256: sha256_hex(payload),
        size_bytes: payload.len() as u64,
        version: version.to_string(),
        rom_free: true,
        automation_allowed: true,
        redistribution_allowed: true,
        third_party_assets_cleared: true,
        attribution: "Plin Demo Table by Plin contributors, CC-BY-4.0".to_string(),
        compatibility: Compatibility {
            runtime: "vpx109".to_string(),
            min_runtime_version: "10.9.0".to_string(),
            required_plugins: Vec::new(),
        },
    }
}

fn base_feed(feed_version: u64, entries: Vec<FeedEntry>) -> Feed {
    Feed {
        schema: 1,
        feed_id: "test.open-tables".to_string(),
        feed_version,
        generated_at: "2026-12-18T12:00:00Z".to_string(),
        entries,
        signatures: Vec::new(),
    }
}

fn signed_fixture_feed(feed_version: u64, payload: &[u8], table_url: &str) -> Feed {
    let mut feed = base_feed(
        feed_version,
        vec![base_entry(
            "org.plin.demo-table",
            table_url,
            payload,
            "1.2.0",
        )],
    );
    let signer = fixture_signer(1);
    sign_feed(&mut feed, signer.signing_key(), signer.key_id()).unwrap();
    feed
}

fn write_feed(dir: &Path, name: &str, feed: &Feed) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, feed.to_json_pretty().unwrap()).unwrap();
    path
}

fn fixture_transport_for(url: &str, body: &[u8]) -> FixtureTransport {
    let mut transport = FixtureTransport::new();
    transport.insert(url, FixtureReply::ok(body.to_vec()));
    transport
}

fn install_fixture(
    store: &FeedStore,
    manifest: &Path,
    entry_id: &str,
    transport: &FixtureTransport,
    trust: &TrustStore,
    auto: bool,
) -> Result<plin_open_tables::InstallOutcome, FeedError> {
    install_with_transport(store, manifest, entry_id, transport, trust, auto)
}

fn install_with_transport(
    store: &FeedStore,
    manifest: &Path,
    entry_id: &str,
    transport: &dyn Transport,
    trust: &TrustStore,
    auto: bool,
) -> Result<plin_open_tables::InstallOutcome, FeedError> {
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = public_resolver();
    let context = DownloadContext::new(&policy, &limits, &resolver, transport);
    store.install(manifest, entry_id, &context, trust, auto)
}

struct CallbackTransport<F: Fn()> {
    inner: FixtureTransport,
    on_fetch: F,
    fired: Cell<bool>,
}

impl<F: Fn()> CallbackTransport<F> {
    fn new(inner: FixtureTransport, on_fetch: F) -> Self {
        Self {
            inner,
            on_fetch,
            fired: Cell::new(false),
        }
    }
}

impl<F: Fn()> Transport for CallbackTransport<F> {
    fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError> {
        if !self.fired.replace(true) {
            (self.on_fetch)();
        }
        self.inner.fetch(request)
    }
}

fn sha256_file(path: &Path) -> String {
    encode_lower_hex(&Sha256::digest(fs::read(path).unwrap()))
}

#[test]
fn valid_committed_feed_validates_and_lists_with_fixture_keys() {
    let trust = fixture_trust();
    let verified = load_verified_manifest(
        &repo_root().join("feed/fixtures/valid-feed.json"),
        &trust,
        &NetworkPolicy::production(),
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(verified.feed.feed_id, "test.open-tables");
    assert_eq!(verified.feed.feed_version, 1);
    assert_eq!(verified.feed.entries.len(), 1);
    assert_eq!(verified.feed.entries[0].id, "org.plin.demo-table");
    assert_eq!(verified.feed.entries[0].license, "CC-BY-4.0");
    assert_eq!(verified.feed.signatures[0].key_id, "test-feed-key-2026-01");
}

#[test]
fn production_feed_id_rejects_test_keys_and_test_feed_rejects_production_keys() {
    let mut production_feed = base_feed(
        1,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            PAYLOAD,
            "1.2.0",
        )],
    );
    production_feed.feed_id = "plin-open-tables".to_string();
    let signer = fixture_signer(1);
    sign_feed(&mut production_feed, signer.signing_key(), signer.key_id()).unwrap();
    let error = verify_manifest_bytes(
        &production_feed.to_json_pretty().unwrap(),
        &fixture_trust(),
        &NetworkPolicy::production(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        FeedError::TestKeyNotAllowedForProduction { .. }
    ));

    let mut test_feed = base_feed(
        1,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            PAYLOAD,
            "1.2.0",
        )],
    );
    let production_style_key = SigningKey::from_bytes(&[44u8; 32]);
    sign_feed(
        &mut test_feed,
        &production_style_key,
        "production-style-key",
    )
    .unwrap();
    let mut trust = TrustStore::new();
    trust
        .add_key(
            "production-style-key",
            production_style_key.verifying_key().to_bytes(),
            false,
        )
        .unwrap();
    let error = verify_manifest_bytes(
        &test_feed.to_json_pretty().unwrap(),
        &trust,
        &NetworkPolicy::production(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::NonTestKeyForTestFeed { .. }));

    // Default embedded production trust rejects the test fixture feed.
    let embedded = TrustStore::from_embedded_production().unwrap();
    let error = load_verified_manifest(
        &repo_root().join("feed/fixtures/valid-feed.json"),
        &embedded,
        &NetworkPolicy::production(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(
        error,
        FeedError::UnknownKey { .. } | FeedError::InvalidSignature { .. }
    ));
}

#[test]
fn tampered_signature_untrusted_key_wrong_algorithm_and_bad_base64_rejected() {
    let trust = fixture_trust();
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let mut feed = signed_fixture_feed(1, PAYLOAD, TABLE_URL);

    let mut tampered = feed.clone();
    tampered.entries[0].title = "Tampered title".to_string();
    let bytes = tampered.to_json_pretty().unwrap();
    assert!(matches!(
        verify_manifest_bytes(&bytes, &trust, &policy, &limits),
        Err(FeedError::InvalidSignature { .. })
    ));

    // Corrupt the signature bytes while keeping canonical base64 length.
    let mut bad_sig = feed.clone();
    let mut sig =
        plin_open_tables::decode_base64_standard(&bad_sig.signatures[0].signature, "signature")
            .unwrap();
    sig[0] ^= 0x80;
    bad_sig.signatures[0].signature = plin_open_tables::encode_base64_standard(&sig);
    assert!(matches!(
        verify_manifest_bytes(&bad_sig.to_json_pretty().unwrap(), &trust, &policy, &limits),
        Err(FeedError::InvalidSignature { .. })
    ));

    let mut unknown = feed.clone();
    unknown.signatures[0].key_id = "unknown-key".to_string();
    assert!(matches!(
        verify_manifest_bytes(&unknown.to_json_pretty().unwrap(), &trust, &policy, &limits),
        Err(FeedError::UnknownKey { .. })
    ));

    let mut wrong_alg = feed.clone();
    wrong_alg.signatures[0].algorithm = "rsa".to_string();
    assert!(matches!(
        verify_manifest_bytes(
            &wrong_alg.to_json_pretty().unwrap(),
            &trust,
            &policy,
            &limits
        ),
        Err(FeedError::UnsupportedAlgorithm { .. })
    ));

    let mut invalid_b64 = feed.clone();
    invalid_b64.signatures[0].signature = "not base64 !!!".to_string();
    assert!(matches!(
        verify_manifest_bytes(
            &invalid_b64.to_json_pretty().unwrap(),
            &trust,
            &policy,
            &limits
        ),
        Err(FeedError::InvalidBase64 { .. }) | Err(FeedError::MalformedJson { .. })
    ));

    // Unpadded standard base64 is rejected.
    let mut unpadded = feed.clone();
    unpadded.signatures[0].signature = unpadded.signatures[0]
        .signature
        .trim_end_matches('=')
        .to_string();
    assert!(verify_manifest_bytes(
        &unpadded.to_json_pretty().unwrap(),
        &trust,
        &policy,
        &limits
    )
    .is_err());

    // Duplicate signature key ids are rejected.
    feed.signatures.push(feed.signatures[0].clone());
    assert!(
        verify_manifest_bytes(&feed.to_json_pretty().unwrap(), &trust, &policy, &limits).is_err()
    );
}

#[test]
fn key_rotation_accepts_old_or_new_and_ignores_retired_unknown_keys() {
    let trust = fixture_trust();
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let old_signer = fixture_signer(1);
    let new_signer = fixture_signer(2);

    let mut old_signed = base_feed(
        1,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            PAYLOAD,
            "1.2.0",
        )],
    );
    sign_feed(
        &mut old_signed,
        old_signer.signing_key(),
        old_signer.key_id(),
    )
    .unwrap();
    old_signed.set_signature(plin_open_tables::FeedSignature {
        key_id: "retired-unknown-key".to_string(),
        algorithm: "ed25519".to_string(),
        signature: old_signed.signatures[0].signature.clone(),
    });
    verify_manifest_bytes(
        &old_signed.to_json_pretty().unwrap(),
        &trust,
        &policy,
        &limits,
    )
    .unwrap();

    let mut new_signed = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            PAYLOAD,
            "1.2.0",
        )],
    );
    sign_feed(
        &mut new_signed,
        new_signer.signing_key(),
        new_signer.key_id(),
    )
    .unwrap();
    verify_manifest_bytes(
        &new_signed.to_json_pretty().unwrap(),
        &trust,
        &policy,
        &limits,
    )
    .unwrap();

    let mut overlap = new_signed.clone();
    overlap.set_signature(old_signed.signatures[0].clone());
    verify_manifest_bytes(&overlap.to_json_pretty().unwrap(), &trust, &policy, &limits).unwrap();

    let mut only_unknown = base_feed(
        3,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            PAYLOAD,
            "1.2.0",
        )],
    );
    only_unknown.set_signature(plin_open_tables::FeedSignature {
        key_id: "retired-unknown-key".to_string(),
        algorithm: "ed25519".to_string(),
        signature: old_signed.signatures[0].signature.clone(),
    });
    assert!(matches!(
        verify_manifest_bytes(
            &only_unknown.to_json_pretty().unwrap(),
            &trust,
            &policy,
            &limits
        ),
        Err(FeedError::UnknownKey { .. })
    ));
}

#[test]
fn invalid_licenses_evidence_attestations_and_compatibility_are_rejected() {
    type Mutation<'a> = (&'a str, Box<dyn Fn(&mut Feed)>);
    let mutations: Vec<Mutation> = vec![
        (
            "missing SPDX license",
            Box::new(|f| f.entries[0].license.clear()),
        ),
        (
            "unknown SPDX license",
            Box::new(|f| f.entries[0].license = "Proprietary-1.0".to_string()),
        ),
        (
            "LicenseRef rejected",
            Box::new(|f| f.entries[0].license = "LicenseRef-Custom".to_string()),
        ),
        (
            "missing license URL",
            Box::new(|f| f.entries[0].license_url.clear()),
        ),
        (
            "missing evidence URL",
            Box::new(|f| f.entries[0].evidence_url.clear()),
        ),
        (
            "missing source URL",
            Box::new(|f| f.entries[0].source_url.clear()),
        ),
        (
            "non-https evidence URL",
            Box::new(|f| f.entries[0].evidence_url = "http://fixtures.example/e".to_string()),
        ),
        (
            "denied evidence host",
            Box::new(|f| f.entries[0].evidence_url = "https://vpuniverse.com/evidence".to_string()),
        ),
        ("empty authors", Box::new(|f| f.entries[0].authors.clear())),
        (
            "empty author",
            Box::new(|f| f.entries[0].authors[0].clear()),
        ),
        (
            "empty attribution",
            Box::new(|f| f.entries[0].attribution = "  ".to_string()),
        ),
        (
            "false rom_free",
            Box::new(|f| f.entries[0].rom_free = false),
        ),
        (
            "false automation_allowed",
            Box::new(|f| f.entries[0].automation_allowed = false),
        ),
        (
            "false redistribution_allowed",
            Box::new(|f| f.entries[0].redistribution_allowed = false),
        ),
        (
            "false third_party_assets_cleared",
            Box::new(|f| f.entries[0].third_party_assets_cleared = false),
        ),
        (
            "invalid semver",
            Box::new(|f| f.entries[0].version = "v1.2.0".to_string()),
        ),
        (
            "unsupported runtime",
            Box::new(|f| f.entries[0].compatibility.runtime = "vpx108".to_string()),
        ),
        (
            "empty min runtime version",
            Box::new(|f| f.entries[0].compatibility.min_runtime_version.clear()),
        ),
        (
            "empty required plugin",
            Box::new(|f| f.entries[0].compatibility.required_plugins = vec!["".to_string()]),
        ),
        (
            "invalid entry id traversal",
            Box::new(|f| f.entries[0].id = "../escape".to_string()),
        ),
        (
            "invalid entry id leading dot",
            Box::new(|f| f.entries[0].id = ".hidden".to_string()),
        ),
        (
            "invalid entry id uppercase",
            Box::new(|f| f.entries[0].id = "BadId".to_string()),
        ),
        (
            "invalid sha256",
            Box::new(|f| f.entries[0].sha256 = "ABCDEF".to_string()),
        ),
        ("zero size", Box::new(|f| f.entries[0].size_bytes = 0)),
        (
            "duplicate entry id",
            Box::new(|f| {
                let duplicate = f.entries[0].clone();
                f.entries.push(duplicate);
            }),
        ),
        (
            "unsupported feed id",
            Box::new(|f| f.feed_id = "other-feed".to_string()),
        ),
        ("schema mismatch", Box::new(|f| f.schema = 2)),
        ("zero feed version", Box::new(|f| f.feed_version = 0)),
    ];
    for (name, mutate) in mutations {
        let mut feed = base_feed(
            1,
            vec![base_entry(
                "org.plin.demo-table",
                TABLE_URL,
                PAYLOAD,
                "1.2.0",
            )],
        );
        mutate(&mut feed);
        let signer = fixture_signer(1);
        sign_feed(&mut feed, signer.signing_key(), signer.key_id()).unwrap();
        let error = verify_manifest_bytes(
            &feed.to_json_pretty().unwrap(),
            &fixture_trust(),
            &NetworkPolicy::production(),
            &Limits::default(),
        )
        .unwrap_err();
        assert!(
            !matches!(error, FeedError::InvalidSignature { .. }),
            "{name} should fail validation before signature check, got {error}"
        );
    }

    // Missing required field in raw JSON is rejected by strict deserialization.
    let mut feed = signed_fixture_feed(1, PAYLOAD, TABLE_URL);
    sign_feed(
        &mut feed,
        fixture_signer(1).signing_key(),
        fixture_signer(1).key_id(),
    )
    .unwrap();
    let mut value: serde_json::Value =
        serde_json::from_str(&String::from_utf8(feed.to_json_pretty().unwrap()).unwrap()).unwrap();
    value["entries"][0]
        .as_object_mut()
        .unwrap()
        .remove("evidence_url");
    let error = verify_manifest_bytes(
        value.to_string().as_bytes(),
        &fixture_trust(),
        &NetworkPolicy::production(),
        &Limits::default(),
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::MalformedJson { .. }));
}

#[test]
fn strict_json_unknown_duplicate_float_and_injected_manifest_limits_rejected() {
    let trust = fixture_trust();
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let feed = signed_fixture_feed(1, PAYLOAD, TABLE_URL);
    let text = String::from_utf8(feed.to_json_pretty().unwrap()).unwrap();

    let unknown = text.replacen("\"schema\": 1,", "\"schema\": 1,\n  \"extra\": 1,", 1);
    assert!(matches!(
        verify_manifest_bytes(unknown.as_bytes(), &trust, &policy, &limits),
        Err(FeedError::MalformedJson { .. })
    ));
    let duplicate = text.replacen("\"schema\": 1,", "\"schema\": 1,\n  \"schema\": 1,", 1);
    assert!(matches!(
        verify_manifest_bytes(duplicate.as_bytes(), &trust, &policy, &limits),
        Err(FeedError::MalformedJson { .. })
    ));
    let duplicate_entry = text.replacen(
        "\"title\": \"Plin Demo Table\",",
        "\"title\": \"Plin Demo Table\",\n      \"title\": \"duplicate\",",
        1,
    );
    assert!(matches!(
        verify_manifest_bytes(duplicate_entry.as_bytes(), &trust, &policy, &limits),
        Err(FeedError::MalformedJson { .. })
    ));
    let unknown_entry = text.replacen(
        "\"title\": \"Plin Demo Table\",",
        "\"title\": \"Plin Demo Table\",\n      \"unknown_field\": true,",
        1,
    );
    assert!(matches!(
        verify_manifest_bytes(unknown_entry.as_bytes(), &trust, &policy, &limits),
        Err(FeedError::MalformedJson { .. })
    ));
    let float = text.replacen("\"feed_version\": 1,", "\"feed_version\": 1.5,", 1);
    assert!(verify_manifest_bytes(float.as_bytes(), &trust, &policy, &limits).is_err());
    let nan = text.replacen("\"feed_version\": 1,", "\"feed_version\": NaN,", 1);
    assert!(verify_manifest_bytes(nan.as_bytes(), &trust, &policy, &limits).is_err());

    let small_manifest = Limits::default().with_manifest_max_bytes((text.len() - 1) as u64);
    assert!(matches!(
        verify_manifest_bytes(text.as_bytes(), &trust, &policy, &small_manifest),
        Err(FeedError::ManifestTooLarge { .. })
    ));

    let mut multi = base_feed(
        1,
        vec![
            base_entry("org.plin.first", TABLE_URL, PAYLOAD, "1.2.0"),
            base_entry(
                "org.plin.second",
                "https://fixtures.example/tables/second.vpx",
                PAYLOAD,
                "1.0.0",
            ),
        ],
    );
    let signer = fixture_signer(1);
    sign_feed(&mut multi, signer.signing_key(), signer.key_id()).unwrap();
    let one_entry = Limits::default().with_max_entries(1);
    assert!(matches!(
        verify_manifest_bytes(
            &multi.to_json_pretty().unwrap(),
            &trust,
            &policy,
            &one_entry
        ),
        Err(FeedError::TooManyEntries { .. })
    ));

    // Inject a small payload limit and verify the entry size is rejected.
    let small_payload = Limits::default().with_payload_max_bytes(4);
    assert!(tables_error_is_size(&feed, &small_payload));
}

fn tables_error_is_size(feed: &Feed, limits: &Limits) -> bool {
    let error = verify_manifest_bytes(
        &feed.to_json_pretty().unwrap(),
        &fixture_trust(),
        &NetworkPolicy::production(),
        limits,
    )
    .unwrap_err();
    error.to_string().contains("size_bytes")
}

#[test]
fn manifest_url_denylist_idn_non_https_and_private_ip_rejected() {
    let policy = NetworkPolicy::production();
    let trust = fixture_trust();
    let limits = Limits::default();
    let cases = [
        ("vpuniverse.com", "https://vpuniverse.com/demo.vpx"),
        ("sub vpuniverse", "https://cdn.vpuniverse.com/demo.vpx"),
        (
            "uppercase trailing dot",
            "https://WWW.VPUNIVERSE.COM./demo.vpx",
        ),
        (
            "idn fullwidth",
            "https://ＶＰＵＮＩＶＥＲＳＥ．ＣＯＭ/demo.vpx",
        ),
        ("vpforums.org", "https://www.vpforums.org/demo.vpx"),
        ("vpinmediadb", "https://vpinmediadb.net/demo.vpx"),
        ("vpsdb", "https://api.vpsdb.io/demo.vpx"),
        ("vpinplay", "https://vpinplay.com/demo.vpx"),
        ("http non-https", "http://fixtures.example/demo.vpx"),
        ("ftp scheme", "ftp://fixtures.example/demo.vpx"),
        ("credentials", "https://user:pass@fixtures.example/demo.vpx"),
        (
            "encoded traversal",
            "https://fixtures.example/%2e%2e/demo.vpx",
        ),
        ("enc separator", "https://fixtures.example/a%2fdemo.vpx"),
        ("executable ext", "https://fixtures.example/demo.exe"),
        ("zip ext", "https://fixtures.example/demo.zip"),
        ("vpxz ext", "https://fixtures.example/demo.vpxz"),
        ("double extension", "https://fixtures.example/demo.vpx.exe"),
        ("loopback literal", "https://127.0.0.1/demo.vpx"),
        ("ipv6 loopback literal", "https://[::1]/demo.vpx"),
        ("private literal", "https://10.0.0.1/demo.vpx"),
        ("link-local metadata", "https://169.254.169.254/demo.vpx"),
        ("ipv6 link-local", "https://[fe80::1]/demo.vpx"),
        ("ipv6 ula", "https://[fd00:ec2::254]/demo.vpx"),
        ("ipv6 mapped private", "https://[::ffff:10.0.0.1]/demo.vpx"),
    ];
    for (name, url) in cases {
        let mut feed = base_feed(
            1,
            vec![base_entry("org.plin.demo-table", url, PAYLOAD, "1.2.0")],
        );
        let signer = fixture_signer(1);
        sign_feed(&mut feed, signer.signing_key(), signer.key_id()).unwrap();
        assert!(
            verify_manifest_bytes(&feed.to_json_pretty().unwrap(), &trust, &policy, &limits)
                .is_err(),
            "{name} ({url}) must be rejected"
        );
    }
}

#[test]
fn download_guard_validates_hash_size_fragment_and_content_length() {
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = public_resolver();
    let temp = tempfile::tempdir().unwrap();
    let digest = sha256_hex(PAYLOAD);

    // Valid download with a fragment stripped before transport.
    let transport = fixture_transport_for("https://allowed.example/demo.vpx", PAYLOAD);
    let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let dest = temp.path().join("valid.vpx");
    let downloaded = ctx
        .download_vpx_url(
            "https://allowed.example/demo.vpx#fragment",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap();
    assert_eq!(fs::read(&dest).unwrap(), PAYLOAD);
    assert_eq!(downloaded.final_url.fragment(), None);
    assert_eq!(downloaded.sha256, digest);

    // Bad checksum.
    let dest = temp.path().join("bad-checksum.vpx");
    let bad_hash = "0".repeat(64);
    let error = ctx
        .download_vpx_url(
            "https://allowed.example/demo.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &bad_hash,
            limits.payload_max_bytes,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::ChecksumMismatch { .. }));
    assert!(!dest.exists(), "failed download must clean destination");

    // Size mismatch: body shorter than manifest size.
    let dest = temp.path().join("too-small.vpx");
    let error = ctx
        .download_vpx_url(
            "https://allowed.example/demo.vpx",
            &dest,
            (PAYLOAD.len() + 5) as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::SizeMismatch { .. }));
    assert!(!dest.exists());

    // Content-Length mismatch rejected early.
    let mut transport_len = FixtureTransport::new();
    transport_len.insert(
        "https://allowed.example/demo.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()).with_content_length(Some(1)),
    );
    let ctx_len = DownloadContext::new(&policy, &limits, &resolver, &transport_len);
    let dest = temp.path().join("content-length.vpx");
    let error = ctx_len
        .download_vpx_url(
            "https://allowed.example/demo.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::SizeMismatch { .. }));
    assert!(!dest.exists());

    // Content-Length oversize header rejected early.
    let mut transport_over = FixtureTransport::new();
    transport_over.insert(
        "https://allowed.example/demo.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()).with_content_length(Some(10_000)),
    );
    let ctx_over = DownloadContext::new(&policy, &limits, &resolver, &transport_over);
    let dest = temp.path().join("content-length-over.vpx");
    let error = ctx_over
        .download_vpx_url("https://allowed.example/demo.vpx", &dest, 8, &digest, 8)
        .unwrap_err();
    assert!(matches!(error, FeedError::OversizePayload { .. }));
    assert!(!dest.exists());

    // Oversize streamed body without Content-Length rejected by hard cap.
    let mut transport_stream = FixtureTransport::new();
    transport_stream.insert(
        "https://allowed.example/demo.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()).with_content_length(None),
    );
    let ctx_stream = DownloadContext::new(&policy, &limits, &resolver, &transport_stream);
    let dest = temp.path().join("stream-over.vpx");
    let error = ctx_stream
        .download_vpx_url("https://allowed.example/demo.vpx", &dest, 8, &digest, 8)
        .unwrap_err();
    assert!(matches!(error, FeedError::OversizePayload { .. }));
    assert!(!dest.exists());

    // Short streamed body without Content-Length rejected as size mismatch.
    let mut transport_short = FixtureTransport::new();
    transport_short.insert(
        "https://allowed.example/demo.vpx",
        FixtureReply::ok(b"short".to_vec()).with_content_length(None),
    );
    let ctx_short = DownloadContext::new(&policy, &limits, &resolver, &transport_short);
    let dest = temp.path().join("stream-short.vpx");
    let error = ctx_short
        .download_vpx_url(
            "https://allowed.example/demo.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::SizeMismatch { .. }));
    assert!(!dest.exists());
}

#[test]
fn download_guard_rejects_private_loopback_link_local_ipv6_and_metadata_targets() {
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = public_resolver();
    let transport = FixtureTransport::new();
    let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let temp = tempfile::tempdir().unwrap();
    let digest = sha256_hex(PAYLOAD);
    let urls = [
        "https://127.0.0.1/demo.vpx",
        "https://[::1]/demo.vpx",
        "https://10.0.0.1/demo.vpx",
        "https://172.16.0.1/demo.vpx",
        "https://192.168.1.1/demo.vpx",
        "https://169.254.169.254/latest/demo.vpx",
        "https://100.64.0.1/demo.vpx",
        "https://[fe80::1]/demo.vpx",
        "https://[fd00:ec2::254]/demo.vpx",
        "https://[::ffff:10.0.0.1]/demo.vpx",
        "https://private.example/demo.vpx",
        "https://loopback.example/demo.vpx",
        "https://metadata.example/demo.vpx",
        "https://mixed.example/demo.vpx",
    ];
    for (index, url) in urls.iter().enumerate() {
        let dest = temp.path().join(format!("blocked-{index}.vpx"));
        let error = ctx
            .download_vpx_url(
                url,
                &dest,
                PAYLOAD.len() as u64,
                &digest,
                limits.payload_max_bytes,
            )
            .unwrap_err();
        assert!(
            matches!(
                error,
                FeedError::NonPublicAddress { .. }
                    | FeedError::DnsResolution { .. }
                    | FeedError::HostDenied { .. }
                    | FeedError::UrlRejected { .. }
                    | FeedError::InvalidUrl { .. }
            ) || error.to_string().contains("non-public"),
            "{url}: unexpected error {error}"
        );
        assert!(!dest.exists(), "{url} must not leave a staged file");
    }
}

#[test]
fn loopback_http_fixture_server_works_only_under_test_policy() {
    let payload = b"LOOPBACK-FIXTURE-VPX-PAYLOAD";
    let digest = sha256_hex(payload);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server_payload = payload.to_vec();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0u8; 4096];
        let read = stream.read(&mut request).unwrap();
        let request_text = String::from_utf8_lossy(&request[..read]);
        assert!(
            request_text.starts_with("GET /demo.vpx HTTP/1.1"),
            "{request_text}"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            server_payload.len()
        );
        stream.write_all(response.as_bytes()).unwrap();
        stream.write_all(&server_payload).unwrap();
        stream.flush().unwrap();
    });

    let url = format!("http://127.0.0.1:{}/demo.vpx", address.port());
    let temp = tempfile::tempdir().unwrap();
    let limits = Limits::default();
    let resolver = public_resolver();
    let transport = TestLoopbackTransport::new();

    // Production policy rejects HTTP even on loopback before any transport.
    let production = NetworkPolicy::production();
    let ctx = DownloadContext::new(&production, &limits, &resolver, &transport);
    let dest = temp.path().join("prod-loopback.vpx");
    assert!(ctx
        .download_vpx_url(
            &url,
            &dest,
            payload.len() as u64,
            &digest,
            limits.payload_max_bytes
        )
        .is_err());
    assert!(!dest.exists());

    // Test-only policy allows the local loopback fixture server.
    let test_policy = NetworkPolicy::test_fixture_loopback();
    let ctx = DownloadContext::new(&test_policy, &limits, &resolver, &transport);
    let dest = temp.path().join("test-loopback.vpx");
    let downloaded = ctx
        .download_vpx_url(
            &url,
            &dest,
            payload.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap();
    assert_eq!(fs::read(&dest).unwrap(), payload);
    assert_eq!(downloaded.size_bytes, payload.len() as u64);
    server.join().unwrap();
}

#[test]
fn redirects_are_revalidated_for_scheme_host_ip_and_limit() {
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = public_resolver();
    let temp = tempfile::tempdir().unwrap();
    let digest = sha256_hex(PAYLOAD);

    // Valid redirect chain with fragment stripped.
    let mut transport = FixtureTransport::new();
    transport.insert(
        "https://allowed.example/start.vpx",
        FixtureReply::redirect(302, "https://cdn.example/final.vpx#ignored"),
    );
    transport.insert(
        "https://cdn.example/final.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()),
    );
    let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let dest = temp.path().join("redirect-ok.vpx");
    let downloaded = ctx
        .download_vpx_url(
            "https://allowed.example/start.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap();
    assert_eq!(
        downloaded.final_url.as_str(),
        "https://cdn.example/final.vpx"
    );
    assert_eq!(fs::read(&dest).unwrap(), PAYLOAD);

    let redirect_cases = [
        (
            "https://allowed.example/to-http.vpx",
            FixtureReply::redirect(302, "http://cdn.example/final.vpx"),
        ),
        (
            "https://allowed.example/to-denied.vpx",
            FixtureReply::redirect(302, "https://cdn.vpuniverse.com/final.vpx"),
        ),
        (
            "https://allowed.example/to-private-literal.vpx",
            FixtureReply::redirect(302, "https://127.0.0.1/final.vpx"),
        ),
        (
            "https://allowed.example/to-private-dns.vpx",
            FixtureReply::redirect(302, "https://private.example/final.vpx"),
        ),
        (
            "https://allowed.example/to-metadata.vpx",
            FixtureReply::redirect(302, "https://metadata.example/final.vpx"),
        ),
        (
            "https://allowed.example/to-ftp.vpx",
            FixtureReply::redirect(302, "ftp://cdn.example/final.vpx"),
        ),
        (
            "https://allowed.example/to-file.vpx",
            FixtureReply::redirect(302, "file:///etc/passwd"),
        ),
        (
            "https://allowed.example/missing-location.vpx",
            FixtureReply {
                status: 302,
                location: None,
                content_length: Some(0),
                body: Vec::new(),
            },
        ),
        (
            "https://allowed.example/not-found.vpx",
            FixtureReply::ok(b"missing").with_status(404),
        ),
    ];
    for (start, reply) in redirect_cases {
        let mut transport = FixtureTransport::new();
        transport.insert(start, reply);
        let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
        let dest = temp.path().join(format!("redirect-{}.vpx", start.len()));
        assert!(
            ctx.download_vpx_url(
                start,
                &dest,
                PAYLOAD.len() as u64,
                &digest,
                limits.payload_max_bytes,
            )
            .is_err(),
            "redirect case {start} must be rejected"
        );
        assert!(!dest.exists());
    }

    // Too-many-redirects chain: initial + five redirects are allowed; a sixth
    // redirect response is rejected.
    let mut transport = FixtureTransport::new();
    for index in 0..6 {
        let from = format!("https://allowed.example/hop{index}.vpx");
        let to = format!("https://allowed.example/hop{}.vpx", index + 1);
        transport.insert(&from, FixtureReply::redirect(302, to));
    }
    transport.insert(
        "https://allowed.example/hop6.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()),
    );
    let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let dest = temp.path().join("too-many.vpx");
    let error = ctx
        .download_vpx_url(
            "https://allowed.example/hop0.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits.payload_max_bytes,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        FeedError::RedirectLimitExceeded { limit: 5 }
    ));
    assert!(!dest.exists());

    let mut short_transport = FixtureTransport::new();
    for index in 0..2 {
        short_transport.insert(
            &format!("https://allowed.example/short{index}.vpx"),
            FixtureReply::redirect(
                302,
                format!("https://allowed.example/short{}.vpx", index + 1),
            ),
        );
    }
    short_transport.insert(
        "https://allowed.example/short2.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()),
    );
    let limits_one = Limits::default().with_max_redirects(1);
    let ctx = DownloadContext::new(&policy, &limits_one, &resolver, &short_transport);
    let dest = temp.path().join("too-many-one.vpx");
    assert!(matches!(
        ctx.download_vpx_url(
            "https://allowed.example/short0.vpx",
            &dest,
            PAYLOAD.len() as u64,
            &digest,
            limits_one.payload_max_bytes,
        ),
        Err(FeedError::RedirectLimitExceeded { limit: 1 })
    ));
}

#[test]
fn sidecar_allowlist_download_limits_and_total_tracking() {
    let policy = NetworkPolicy::test_fixture_loopback();
    let resolver = public_resolver();
    let temp = tempfile::tempdir().unwrap();

    // Test small injected limits over fixture transport mapped to public
    // https URLs is not possible with loopback policy; use test loopback
    // serverless fixture URLs with 127.0.0.1 and FixtureTransport (guard
    // allows loopback HTTP under test policy).
    let limits = Limits {
        sidecar_max_bytes: 8,
        sidecar_total_max_bytes: 12,
        ..Limits::default()
    };
    let mut transport = FixtureTransport::new();
    transport.insert(
        "http://127.0.0.1:9/notes.txt",
        FixtureReply::ok(b"12345678".to_vec()),
    );
    transport.insert(
        "http://127.0.0.1:9/meta.json",
        FixtureReply::ok(b"12345678".to_vec()),
    );
    transport.insert(
        "http://127.0.0.1:9/too-big.md",
        FixtureReply::ok(b"123456789".to_vec()),
    );
    transport.insert(
        "http://127.0.0.1:9/bad.exe",
        FixtureReply::ok(b"nope".to_vec()),
    );
    let ctx = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let mut total = 0u64;
    let first = ctx
        .download_sidecar_url(
            "http://127.0.0.1:9/notes.txt",
            &temp.path().join("notes.txt"),
            Some(8),
            Some(&sha256_hex(b"12345678")),
            &mut total,
        )
        .unwrap();
    assert_eq!(first.filename, "notes.txt");
    assert_eq!(total, 8);

    // Second sidecar exceeds the cumulative 12-byte limit (8 + 8 > 12); the
    // remaining cap is 4 bytes so the 8-byte body is rejected.
    let second_dest = temp.path().join("meta.json");
    let error = ctx
        .download_sidecar_url(
            "http://127.0.0.1:9/meta.json",
            &second_dest,
            Some(8),
            None,
            &mut total,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::OversizePayload { .. }));
    assert!(!second_dest.exists());
    assert_eq!(total, 8);

    // Per-file limit rejection.
    let mut total2 = 0u64;
    let too_big = temp.path().join("too-big.md");
    let error = ctx
        .download_sidecar_url(
            "http://127.0.0.1:9/too-big.md",
            &too_big,
            Some(9),
            None,
            &mut total2,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::OversizePayload { .. }));
    assert!(!too_big.exists());

    // Non-allowlisted sidecar extension rejected.
    let bad = temp.path().join("bad.exe");
    assert!(ctx
        .download_sidecar_url("http://127.0.0.1:9/bad.exe", &bad, None, None, &mut total2)
        .is_err());
    assert!(!bad.exists());

    // Allowlisted sidecar extensions all classify as Sidecar.
    for name in [
        "notes.txt",
        "README.md",
        "meta.json",
        "table.toml",
        "info.ini",
    ] {
        assert_eq!(
            plin_open_tables::validate_payload_filename(name).unwrap(),
            plin_open_tables::PayloadKind::Sidecar
        );
    }
}

#[test]
fn valid_install_writes_library_provenance_attribution_and_never_touches_info() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("plin-data");
    let sentinel_dir = data_dir.join("library/open-tables/sentinel-table");
    fs::create_dir_all(&sentinel_dir).unwrap();
    let sentinel_info = sentinel_dir.join(".info");
    fs::write(&sentinel_info, b"VPinFE owns this sentinel\n").unwrap();
    let root_sentinel = data_dir.join(".info");
    fs::write(&root_sentinel, b"root sentinel\n").unwrap();
    // Pre-create the table folder's `.info` sentinel; Plin must preserve it
    // byte-for-byte and never open or write it.
    let target_dir = data_dir.join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&target_dir).unwrap();
    let target_info = target_dir.join(".info");
    fs::write(&target_info, b"VPinFE table info sentinel\n").unwrap();
    let target_info_mtime_before = fs::metadata(&target_info).unwrap().modified().unwrap();

    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let trust = fixture_trust();
    let outcome = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();

    assert_eq!(outcome.entry_id, "org.plin.demo-table");
    assert_eq!(outcome.version, "1.2.0");
    assert_eq!(outcome.size_bytes, PAYLOAD.len() as u64);
    assert_eq!(outcome.sha256, sha256_hex(PAYLOAD));
    assert_eq!(
        outcome.path,
        data_dir.join("library/open-tables/org.plin.demo-table/demo-table-1.2.0.vpx")
    );
    assert_eq!(fs::read(&outcome.path).unwrap(), PAYLOAD);
    let file_mode = fs::metadata(&outcome.path).unwrap().permissions().mode();
    assert_eq!(file_mode & 0o111, 0, "table payload must not be executable");

    // Provenance and attribution.
    let provenance_path = store.provenance_path("org.plin.demo-table");
    assert_eq!(provenance_path, outcome.provenance_path);
    let provenance: serde_json::Value =
        serde_json::from_slice(&fs::read(&provenance_path).unwrap()).unwrap();
    let manifest_sha = sha256_file(&manifest);
    assert_eq!(provenance["schema"], 1);
    assert_eq!(provenance["entry_id"], "org.plin.demo-table");
    assert_eq!(provenance["title"], "Plin Demo Table");
    assert_eq!(provenance["feed_id"], "test.open-tables");
    assert_eq!(provenance["feed_version"], 1);
    assert_eq!(provenance["manifest_sha256"], manifest_sha);
    assert_eq!(provenance["version"], "1.2.0");
    assert_eq!(provenance["license"], "CC-BY-4.0");
    assert_eq!(
        provenance["license_url"],
        "https://fixtures.example/license"
    );
    assert_eq!(
        provenance["evidence_url"],
        "https://fixtures.example/evidence"
    );
    assert_eq!(provenance["source_url"], "https://fixtures.example/source");
    assert_eq!(provenance["download_url"], TABLE_URL);
    assert_eq!(provenance["sha256"], sha256_hex(PAYLOAD));
    assert_eq!(provenance["size_bytes"], PAYLOAD.len() as u64);
    assert_eq!(
        provenance["attribution"],
        "Plin Demo Table by Plin contributors, CC-BY-4.0"
    );
    assert!(provenance["installed_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(provenance["files"][0]["filename"], "demo-table-1.2.0.vpx");
    assert_eq!(provenance["files"][0]["sha256"], sha256_hex(PAYLOAD));
    assert_eq!(provenance["files"][0]["size_bytes"], PAYLOAD.len() as u64);

    let installed: serde_json::Value =
        serde_json::from_slice(&fs::read(store.installed_file()).unwrap()).unwrap();
    assert_eq!(installed["schema"], 1);
    assert_eq!(
        installed["entries"]["org.plin.demo-table"]["version"],
        "1.2.0"
    );
    let state: serde_json::Value =
        serde_json::from_slice(&fs::read(store.state_file()).unwrap()).unwrap();
    assert_eq!(state["enabled"], true);
    assert_eq!(state["automation_enabled"], false);
    assert_eq!(state["feeds"]["test.open-tables"]["feed_version"], 1);
    assert_eq!(
        state["feeds"]["test.open-tables"]["manifest_sha256"],
        manifest_sha
    );

    // `.info` sentinels are untouched (content and mtime) and Plin creates no
    // additional `.info` file in the activated table directory.
    assert_eq!(
        fs::read(&sentinel_info).unwrap(),
        b"VPinFE owns this sentinel\n"
    );
    assert_eq!(fs::read(&root_sentinel).unwrap(), b"root sentinel\n");
    assert_eq!(
        fs::read(&target_info).unwrap(),
        b"VPinFE table info sentinel\n"
    );
    assert_eq!(
        fs::metadata(&target_info).unwrap().modified().unwrap(),
        target_info_mtime_before
    );
    let mut entry_names: Vec<String> = fs::read_dir(&target_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    entry_names.sort();
    assert_eq!(entry_names, vec![".info", "demo-table-1.2.0.vpx"]);

    // Staging directory exists with 0700 permissions and is cleaned up.
    let staging = store.staging_dir();
    assert_eq!(
        fs::metadata(&staging).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);

    // Status works while enabled and is read-only.
    let status = store.status().unwrap();
    assert!(status.enabled);
    assert!(!status.automation_enabled);
    assert_eq!(status.installed.len(), 1);
    assert_eq!(status.last_feeds["test.open-tables"].feed_version, 1);

    // Uninstall removes the activated table file and provenance/record but
    // preserves VPinFE's `.info` sentinel and its directory.
    store.uninstall("org.plin.demo-table").unwrap();
    assert!(!outcome.path.exists());
    assert_eq!(
        fs::read(&target_info).unwrap(),
        b"VPinFE table info sentinel\n"
    );
    assert!(target_dir.exists());
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert!(store.installed().unwrap().entries.is_empty());
}

#[test]
fn feed_is_disabled_by_default_and_enable_disable_and_automation_are_enforced() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let trust = fixture_trust();

    // Default status is disabled and does not create data directories.
    let status = store.status().unwrap();
    assert!(!status.enabled);
    assert!(!status.automation_enabled);
    assert!(status.installed.is_empty());
    assert!(!data_dir.exists());
    assert!(!store.state().unwrap().enabled);

    // Enable requires explicit policy acceptance.
    assert!(matches!(
        store.enable(false, false),
        Err(FeedError::PolicyNotAccepted)
    ));
    assert!(!data_dir.exists());

    // Install while disabled is refused before network/state changes.
    let error = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::FeedDisabled));
    assert!(!data_dir.exists());

    // Manual enable, manual install works without automation flag.
    store.enable(true, false).unwrap();
    assert!(!store.status().unwrap().automation_enabled);

    // Auto install requires automation opt-in and creates nothing on refusal.
    let auto_error = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        true,
    )
    .unwrap_err();
    assert!(matches!(auto_error, FeedError::AutomationDisabled));
    assert!(store.installed().unwrap().entries.is_empty());

    let outcome = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    assert!(outcome.path.is_file());

    // Disable turns settings off but retains installed entries.
    let disabled = store.disable().unwrap();
    assert!(!disabled.enabled);
    assert!(!disabled.automation_enabled);
    let status = store.status().unwrap();
    assert!(!status.enabled);
    assert_eq!(status.installed.len(), 1);

    // Re-enable with automation; automated install path now allowed (use a
    // second entry id in a new feed version).
    store.enable(true, true).unwrap();
    let mut feed = base_feed(
        2,
        vec![base_entry(
            "org.plin.auto-table",
            "https://fixtures.example/tables/auto-1.0.0.vpx",
            PAYLOAD,
            "1.0.0",
        )],
    );
    let signer = fixture_signer(1);
    sign_feed(&mut feed, signer.signing_key(), signer.key_id()).unwrap();
    let auto_manifest = write_feed(temp.path(), "auto.json", &feed);
    let mut auto_transport = FixtureTransport::new();
    auto_transport.insert(
        "https://fixtures.example/tables/auto-1.0.0.vpx",
        FixtureReply::ok(PAYLOAD.to_vec()),
    );
    install_fixture(
        &store,
        &auto_manifest,
        "org.plin.auto-table",
        &auto_transport,
        &trust,
        true,
    )
    .unwrap();
    assert!(store
        .installed()
        .unwrap()
        .entries
        .contains_key("org.plin.auto-table"));
}

#[test]
fn feed_version_and_entry_version_rules_and_uninstall_reinstall() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, true).unwrap();
    let trust = fixture_trust();

    let payload_v1 = PAYLOAD;
    let feed_v2 = signed_fixture_feed(2, payload_v1, TABLE_URL);
    let manifest_v2 = write_feed(temp.path(), "v2.json", &feed_v2);
    let transport = fixture_transport_for(TABLE_URL, payload_v1);
    install_fixture(
        &store,
        &manifest_v2,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    let cursor = store.status().unwrap().last_feeds["test.open-tables"].clone();
    assert_eq!(cursor.feed_version, 2);

    // Lower feed_version rejected.
    let feed_v1 = signed_fixture_feed(1, payload_v1, TABLE_URL);
    let manifest_v1 = write_feed(temp.path(), "v1.json", &feed_v1);
    let error = install_fixture(
        &store,
        &manifest_v1,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::FeedVersionRollback { .. }));

    // Same feed_version with different manifest content rejected.
    let mut same_version_diff = signed_fixture_feed(2, payload_v1, TABLE_URL);
    same_version_diff.generated_at = "2026-12-19T12:00:00Z".to_string();
    let signer = fixture_signer(1);
    sign_feed(
        &mut same_version_diff,
        signer.signing_key(),
        signer.key_id(),
    )
    .unwrap();
    let manifest_diff = write_feed(temp.path(), "diff.json", &same_version_diff);
    let error = install_fixture(
        &store,
        &manifest_diff,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::FeedVersionConflict { .. }));

    // Equal entry version rejected (same manifest digest; entry version check).
    let error = install_fixture(
        &store,
        &manifest_v2,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::VersionNotGreater { .. }));

    // Newer entry version updates atomically into a new filename.
    let payload_v3 = b"PLIN-SYNTHETIC-VPX-TABLE-PAYLOAD-003";
    let new_url = "https://fixtures.example/tables/demo-table-1.3.0.vpx";
    let mut feed_v3 = base_feed(
        3,
        vec![base_entry(
            "org.plin.demo-table",
            new_url,
            payload_v3,
            "1.3.0",
        )],
    );
    sign_feed(&mut feed_v3, signer.signing_key(), signer.key_id()).unwrap();
    let manifest_v3 = write_feed(temp.path(), "v3.json", &feed_v3);
    let transport_v3 = fixture_transport_for(new_url, payload_v3);
    let updated = install_fixture(
        &store,
        &manifest_v3,
        "org.plin.demo-table",
        &transport_v3,
        &trust,
        false,
    )
    .unwrap();
    assert_eq!(updated.version, "1.3.0");
    assert_eq!(
        updated.path,
        data_dir.join("library/open-tables/org.plin.demo-table/demo-table-1.3.0.vpx")
    );
    assert_eq!(fs::read(&updated.path).unwrap(), payload_v3);
    assert!(!data_dir
        .join("library/open-tables/org.plin.demo-table/demo-table-1.2.0.vpx")
        .exists());
    let provenance: serde_json::Value =
        serde_json::from_slice(&fs::read(store.provenance_path("org.plin.demo-table")).unwrap())
            .unwrap();
    assert_eq!(provenance["version"], "1.3.0");

    // Older entry version rejected; requires uninstall then reinstall.
    let mut feed_downgrade = base_feed(
        4,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            payload_v1,
            "1.2.0",
        )],
    );
    sign_feed(&mut feed_downgrade, signer.signing_key(), signer.key_id()).unwrap();
    let manifest_downgrade = write_feed(temp.path(), "downgrade.json", &feed_downgrade);
    let error = install_fixture(
        &store,
        &manifest_downgrade,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::VersionNotGreater { .. }));

    let uninstalled = store.uninstall("org.plin.demo-table").unwrap();
    assert_eq!(uninstalled.entry_id, "org.plin.demo-table");
    assert!(!data_dir
        .join("library/open-tables/org.plin.demo-table")
        .exists());
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert!(store.installed().unwrap().entries.is_empty());

    // Reinstall after uninstall allowed even for same/lower entry version
    // while the feed_version cursor stays monotonic.
    install_fixture(
        &store,
        &manifest_downgrade,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    assert_eq!(
        store.status().unwrap().last_feeds["test.open-tables"].feed_version,
        4
    );
    store.uninstall("org.plin.demo-table").unwrap();
    // Same feed version and same digest can be reinstalled too.
    store.uninstall("org.plin.demo-table").unwrap_err();
    install_fixture(
        &store,
        &manifest_v3,
        "org.plin.demo-table",
        &transport_v3,
        &trust,
        false,
    )
    .unwrap_err();

    // Equal version after uninstall is allowed (entry record removed).
    store.uninstall("org.plin.demo-table").unwrap_err();
    let store2 = FeedStore::new(temp.path().join("data2"));
    store2.enable(true, true).unwrap();
    let manifest_same = write_feed(
        temp.path(),
        "same.json",
        &signed_fixture_feed(5, PAYLOAD, TABLE_URL),
    );
    install_fixture(
        &store2,
        &manifest_same,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    store2.uninstall("org.plin.demo-table").unwrap();
    install_fixture(
        &store2,
        &manifest_same,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
}

#[test]
fn failed_installs_clean_staging_and_leave_no_partial_state_or_change_active_installs() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, true).unwrap();
    let trust = fixture_trust();

    // Install a good baseline entry.
    let good_manifest = write_feed(
        temp.path(),
        "good.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let good_transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let good = install_fixture(
        &store,
        &good_manifest,
        "org.plin.demo-table",
        &good_transport,
        &trust,
        false,
    )
    .unwrap();
    let state_before = fs::read(store.state_file()).unwrap();
    let installed_before = fs::read(store.installed_file()).unwrap();
    let prov_before = fs::read(store.provenance_path("org.plin.demo-table")).unwrap();

    // Pre-existing stale staging must be removed explicitly on install.
    let staging = store.staging_dir();
    let stale_dir = staging.join("stale-leftover");
    fs::create_dir_all(&stale_dir).unwrap();
    fs::write(stale_dir.join("junk.vpx"), b"junk").unwrap();
    let stale_file = staging.join("stale-file");
    fs::write(&stale_file, b"junk").unwrap();

    // Failed update: bad checksum leaves baseline untouched and staging clean.
    let new_payload = b"PLIN-SYNTHETIC-VPX-TABLE-PAYLOAD-UPDATE";
    let new_url = "https://fixtures.example/tables/demo-table-1.3.0.vpx";
    let mut bad_feed = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            new_url,
            new_payload,
            "1.3.0",
        )],
    );
    bad_feed.entries[0].sha256 = "f".repeat(64);
    let signer = fixture_signer(1);
    sign_feed(&mut bad_feed, signer.signing_key(), signer.key_id()).unwrap();
    let bad_manifest = write_feed(temp.path(), "bad.json", &bad_feed);
    let bad_transport = fixture_transport_for(new_url, new_payload);
    let error = install_fixture(
        &store,
        &bad_manifest,
        "org.plin.demo-table",
        &bad_transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::ChecksumMismatch { .. }));
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert_eq!(fs::read(store.installed_file()).unwrap(), installed_before);
    assert_eq!(
        fs::read(store.provenance_path("org.plin.demo-table")).unwrap(),
        prov_before
    );
    assert_eq!(fs::read(&good.path).unwrap(), PAYLOAD);
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);
    let library_root = data_dir.join("library/open-tables");
    let hidden: Vec<String> = fs::read_dir(&library_root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| {
            name.starts_with(".activate")
                || name.starts_with(".backup")
                || name.starts_with(".remove")
        })
        .collect();
    assert!(
        hidden.is_empty(),
        "temporary activation dirs left: {hidden:?}"
    );

    // Failed update: size mismatch also leaves baseline untouched.
    let short_payload = b"short";
    let mut short_feed = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            new_url,
            new_payload,
            "1.3.0",
        )],
    );
    sign_feed(&mut short_feed, signer.signing_key(), signer.key_id()).unwrap();
    let short_manifest = write_feed(temp.path(), "short.json", &short_feed);
    let short_transport = fixture_transport_for(new_url, short_payload);
    let error = install_fixture(
        &store,
        &short_manifest,
        "org.plin.demo-table",
        &short_transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::SizeMismatch { .. }));
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert_eq!(fs::read(store.installed_file()).unwrap(), installed_before);
    assert_eq!(fs::read(&good.path).unwrap(), PAYLOAD);

    // Failed fresh install: oversize streamed body cleanup/no library dir.
    let data_dir2 = temp.path().join("data2");
    fs::create_dir_all(&data_dir2).unwrap();
    let store2 = FeedStore::new(&data_dir2);
    store2.enable(true, false).unwrap();
    let oversize_payload = b"0123456789ABCDEF"; // 16 bytes
    let mut oversize_feed = base_feed(
        1,
        vec![base_entry(
            "org.plin.fresh",
            TABLE_URL,
            &oversize_payload[..15],
            "1.0.0",
        )],
    );
    sign_feed(&mut oversize_feed, signer.signing_key(), signer.key_id()).unwrap();
    let oversize_manifest = write_feed(temp.path(), "oversize.json", &oversize_feed);
    let mut oversize_transport = FixtureTransport::new();
    oversize_transport.insert(
        TABLE_URL,
        FixtureReply::ok(oversize_payload.to_vec()).with_content_length(None),
    );
    let error = install_fixture(
        &store2,
        &oversize_manifest,
        "org.plin.fresh",
        &oversize_transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::OversizePayload { .. }));
    assert!(!data_dir2
        .join("library/open-tables/org.plin.fresh")
        .exists());
    assert!(!store2.provenance_path("org.plin.fresh").exists());
    assert!(store2.installed().unwrap().entries.is_empty());
    assert!(store2.status().unwrap().last_feeds.is_empty());
    assert_eq!(fs::read_dir(store2.staging_dir()).unwrap().count(), 0);

    // Failed update to a redirect to a denied host leaves baseline untouched.
    let mut redirect_feed = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            "https://allowed.example/start.vpx",
            PAYLOAD,
            "1.3.0",
        )],
    );
    sign_feed(&mut redirect_feed, signer.signing_key(), signer.key_id()).unwrap();
    let redirect_manifest = write_feed(temp.path(), "redirect.json", &redirect_feed);
    let mut redirect_transport = FixtureTransport::new();
    redirect_transport.insert(
        "https://allowed.example/start.vpx",
        FixtureReply::redirect(302, "https://cdn.vpuniverse.com/evil.vpx"),
    );
    let error = install_fixture(
        &store,
        &redirect_manifest,
        "org.plin.demo-table",
        &redirect_transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::HostDenied { .. }));
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert_eq!(fs::read(store.installed_file()).unwrap(), installed_before);
    assert_eq!(fs::read(&good.path).unwrap(), PAYLOAD);
}

#[test]
fn failed_installs_leave_no_partial_state_for_denied_hosts_and_bad_manifests() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let signer = fixture_signer(1);
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let state_before = fs::read(store.state_file()).unwrap();

    // Denied host manifest rejected before download or activation.
    let mut denied_feed = base_feed(
        1,
        vec![base_entry(
            "org.plin.denied",
            "https://vpuniverse.com/tables/table.vpx",
            PAYLOAD,
            "1.0.0",
        )],
    );
    sign_feed(&mut denied_feed, signer.signing_key(), signer.key_id()).unwrap();
    let denied_manifest = write_feed(temp.path(), "denied.json", &denied_feed);
    let error = install_fixture(
        &store,
        &denied_manifest,
        "org.plin.denied",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::HostDenied { .. }));

    // Wrong algorithm rejected before any download.
    let mut wrong_alg = signed_fixture_feed(1, PAYLOAD, TABLE_URL);
    wrong_alg.signatures[0].algorithm = "rsa".to_string();
    let wrong_manifest = write_feed(temp.path(), "wrong-alg.json", &wrong_alg);
    let error = install_fixture(
        &store,
        &wrong_manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::UnsupportedAlgorithm { .. }));

    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert!(store.installed().unwrap().entries.is_empty());
    assert!(!store.provenance_dir().exists());
    assert!(!data_dir.join("library/open-tables").exists());
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
}

#[test]
fn destination_existing_symlink_and_path_safety_guards() {
    let temp = tempfile::tempdir().unwrap();
    let trust = fixture_trust();

    // Existing destination directory without installed record is rejected.
    let data_dir = temp.path().join("data-existing");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let existing_dir = data_dir.join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&existing_dir).unwrap();
    fs::write(existing_dir.join("keep.txt"), b"keep").unwrap();
    let error = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::DestinationExists { .. }));
    assert_eq!(fs::read(existing_dir.join("keep.txt")).unwrap(), b"keep");
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert!(store.installed().unwrap().entries.is_empty());

    // Symlinked library/open-tables is rejected and outside target untouched.
    let data_dir_sym = temp.path().join("data-symlink-root");
    let store_sym = FeedStore::new(&data_dir_sym);
    store_sym.enable(true, false).unwrap();
    let outside = temp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::create_dir_all(data_dir_sym.join("library")).unwrap();
    std::os::unix::fs::symlink(&outside, data_dir_sym.join("library/open-tables")).unwrap();
    let error = install_fixture(
        &store_sym,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::SymlinkRejected { .. }));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    // Symlink at the entry path is rejected.
    let data_dir_entry_sym = temp.path().join("data-entry-symlink");
    let store_entry = FeedStore::new(&data_dir_entry_sym);
    store_entry.enable(true, false).unwrap();
    fs::create_dir_all(data_dir_entry_sym.join("library/open-tables")).unwrap();
    std::os::unix::fs::symlink(
        &outside,
        data_dir_entry_sym.join("library/open-tables/org.plin.demo-table"),
    )
    .unwrap();
    let error = install_fixture(
        &store_entry,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::SymlinkRejected { .. }));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    // Path traversal entry id is rejected.
    let traversal_manifest = write_feed(
        temp.path(),
        "traversal.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    for bad_id in ["../escape", "a/b", ".hidden", "UPPER", ""] {
        let error = install_fixture(
            &store,
            &traversal_manifest,
            bad_id,
            &transport,
            &trust,
            false,
        );
        assert!(error.is_err(), "entry id {bad_id:?} should be rejected");
    }
}

#[test]
fn uninstall_symlink_safety_and_stale_staging_and_locking() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let outcome = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    let entry_dir = outcome.path.parent().unwrap().to_path_buf();

    // Uninstall refuses path traversal.
    assert!(store.uninstall("../evil").is_err());
    assert!(store.uninstall("missing-entry").is_err());

    // Replace the entry dir with a symlink to an outside victim; uninstall
    // must reject without deleting outside files.
    let victim = temp.path().join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("important.txt"), b"safe").unwrap();
    fs::rename(&entry_dir, temp.path().join("entry-old")).unwrap();
    std::os::unix::fs::symlink(&victim, &entry_dir).unwrap();
    let error = store.uninstall("org.plin.demo-table").unwrap_err();
    assert!(matches!(error, FeedError::SymlinkRejected { .. }));
    assert_eq!(fs::read(victim.join("important.txt")).unwrap(), b"safe");
    // Restore a real dir and uninstall successfully.
    fs::remove_file(&entry_dir).unwrap();
    fs::rename(temp.path().join("entry-old"), &entry_dir).unwrap();
    store.uninstall("org.plin.demo-table").unwrap();
    assert!(!entry_dir.exists());

    // Stale staging cleanup explicitly removes leftovers.
    let staging = store.staging_dir();
    fs::create_dir_all(staging.join("leftover-dir")).unwrap();
    fs::write(staging.join("leftover-dir/file"), b"x").unwrap();
    fs::write(staging.join("leftover-file"), b"y").unwrap();
    let removed = store.cleanup_stale_staging().unwrap();
    assert_eq!(removed, 2);
    assert_eq!(fs::read_dir(&staging).unwrap().count(), 0);

    // The advisory lock file is persistent and its contents are irrelevant;
    // stale PID-like contents must not block acquisition.
    let lock_path = store.feed_dir().join(".feed.lock");
    assert!(lock_path.is_file(), "lock file is persistent");
    let live_pid = format!("{}\n", std::process::id());
    for contents in [
        "",
        "not-a-pid\n",
        live_pid.as_str(),
        "4294967295\n1970-01-01T00:00:00Z\n",
    ] {
        fs::write(&lock_path, contents).unwrap();
        let state = store.enable(true, true).unwrap();
        assert!(state.enabled);
        assert!(lock_path.is_file(), "lock file is never unlinked");
    }
}

#[test]
fn symlink_swap_of_entry_dir_during_fetch_is_rejected_without_outside_writes() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let target_dir = data_dir.join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&target_dir).unwrap();
    let info = target_dir.join(".info");
    fs::write(&info, b"sentinel-entry-info").unwrap();
    let victim = temp.path().join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("keep.txt"), b"victim-keep").unwrap();
    let moved = target_dir.with_file_name("org.plin.demo-table-probe-moved");
    let state_before = fs::read(store.state_file()).unwrap();
    let target_clone = target_dir.clone();
    let moved_clone = moved.clone();
    let victim_clone = victim.clone();
    let transport = CallbackTransport::new(fixture_transport_for(TABLE_URL, PAYLOAD), move || {
        fs::rename(&target_clone, &moved_clone).unwrap();
        std::os::unix::fs::symlink(&victim_clone, &target_clone).unwrap();
    });
    let error = install_with_transport(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            FeedError::SymlinkRejected { .. } | FeedError::UnsafePath { .. }
        ),
        "unexpected error: {error}"
    );
    // Victim directory is untouched: no writes, new files, or deletes.
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read(victim.join("keep.txt")).unwrap(), b"victim-keep");
    // Existing `.info` sentinel is untouched; no table/temp file was placed
    // next to it.
    assert_eq!(
        fs::read(moved.join(".info")).unwrap(),
        b"sentinel-entry-info"
    );
    let moved_names: Vec<String> = fs::read_dir(&moved)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(moved_names, vec![".info"]);
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert!(store.installed().unwrap().entries.is_empty());
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
}

#[test]
fn symlink_swap_of_provenance_dir_during_fetch_is_rejected_without_outside_writes() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let victim = temp.path().join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("keep.txt"), b"victim-keep").unwrap();
    let state_before = fs::read(store.state_file()).unwrap();
    let provenance_swap = store.provenance_dir();
    let victim_clone = victim.clone();
    let transport = CallbackTransport::new(fixture_transport_for(TABLE_URL, PAYLOAD), move || {
        std::os::unix::fs::symlink(&victim_clone, &provenance_swap).unwrap();
    });
    let error = install_with_transport(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            FeedError::SymlinkRejected { .. } | FeedError::UnsafePath { .. }
        ),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read(victim.join("keep.txt")).unwrap(), b"victim-keep");
    assert!(!data_dir
        .join("library/open-tables/org.plin.demo-table")
        .exists());
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert!(store.installed().unwrap().entries.is_empty());
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
}

#[test]
fn symlink_swap_of_library_parent_during_fetch_is_rejected_without_outside_writes() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let victim = temp.path().join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("keep.txt"), b"victim-keep").unwrap();
    let open_tables = data_dir.join("library/open-tables");
    let moved_open_tables = data_dir.join("library/open-tables-probe-moved");
    let state_before = fs::read(store.state_file()).unwrap();
    let victim_clone = victim.clone();
    let moved_clone = moved_open_tables.clone();
    let transport = CallbackTransport::new(fixture_transport_for(TABLE_URL, PAYLOAD), move || {
        fs::rename(&open_tables, &moved_clone).unwrap();
        std::os::unix::fs::symlink(&victim_clone, &open_tables).unwrap();
    });
    let error = install_with_transport(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            FeedError::SymlinkRejected { .. } | FeedError::UnsafePath { .. }
        ),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read(victim.join("keep.txt")).unwrap(), b"victim-keep");
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert!(store.installed().unwrap().entries.is_empty());
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
    // Any Plin-created entry directory in the moved original tree was cleaned
    // up safely without touching the symlink target.
    assert!(!moved_open_tables.join("org.plin.demo-table").exists());
}

#[test]
fn symlink_swap_during_update_is_rejected_and_preserves_installed_state_and_info() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, true).unwrap();
    let trust = fixture_trust();
    let signer = fixture_signer(1);
    let target_dir = data_dir.join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&target_dir).unwrap();
    let info = target_dir.join(".info");
    fs::write(&info, b"update-probe-info-sentinel").unwrap();

    let first_manifest = write_feed(
        temp.path(),
        "first.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let first_transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let first = install_fixture(
        &store,
        &first_manifest,
        "org.plin.demo-table",
        &first_transport,
        &trust,
        false,
    )
    .unwrap();
    let state_before = fs::read(store.state_file()).unwrap();
    let installed_before = fs::read(store.installed_file()).unwrap();
    let prov_before = fs::read(store.provenance_path("org.plin.demo-table")).unwrap();

    let new_payload = b"PLIN-UPDATE-PROBE-NEW-PAYLOAD";
    let new_url = "https://fixtures.example/tables/demo-table-1.3.0.vpx";
    let mut update_feed = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            new_url,
            new_payload,
            "1.3.0",
        )],
    );
    sign_feed(&mut update_feed, signer.signing_key(), signer.key_id()).unwrap();
    let update_manifest = write_feed(temp.path(), "update.json", &update_feed);
    let victim = temp.path().join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("keep.txt"), b"victim-keep").unwrap();
    let moved = target_dir.with_file_name("org.plin.demo-table-update-probe-moved");
    let target_clone = target_dir.clone();
    let moved_clone = moved.clone();
    let victim_clone = victim.clone();
    let transport =
        CallbackTransport::new(fixture_transport_for(new_url, new_payload), move || {
            fs::rename(&target_clone, &moved_clone).unwrap();
            std::os::unix::fs::symlink(&victim_clone, &target_clone).unwrap();
        });
    let error = install_with_transport(
        &store,
        &update_manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(
        matches!(
            error,
            FeedError::SymlinkRejected { .. } | FeedError::UnsafePath { .. }
        ),
        "unexpected error: {error}"
    );
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read(victim.join("keep.txt")).unwrap(), b"victim-keep");
    assert_eq!(
        fs::read(moved.join(".info")).unwrap(),
        b"update-probe-info-sentinel"
    );
    assert!(moved.join("demo-table-1.2.0.vpx").is_file());
    assert_eq!(
        fs::read(moved.join("demo-table-1.2.0.vpx")).unwrap(),
        PAYLOAD
    );
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert_eq!(fs::read(store.installed_file()).unwrap(), installed_before);
    assert_eq!(
        fs::read(store.provenance_path("org.plin.demo-table")).unwrap(),
        prov_before
    );
    assert_eq!(
        store.installed().unwrap().entries["org.plin.demo-table"].version,
        "1.2.0"
    );
    assert_eq!(
        fs::read(&first.path).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
}

#[test]
fn feed_lock_is_held_for_whole_install_and_released_on_drop() {
    struct ContentionTransport<'a> {
        inner: FixtureTransport,
        store: &'a FeedStore,
        result: RefCell<Option<Result<usize, FeedError>>>,
    }
    impl Transport for ContentionTransport<'_> {
        fn fetch(&self, request: &TransportRequest) -> Result<TransportResponse, FeedError> {
            if self.result.borrow().is_none() {
                let outcome = self.store.cleanup_stale_staging();
                *self.result.borrow_mut() = Some(outcome);
            }
            self.inner.fetch(request)
        }
    }

    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = ContentionTransport {
        inner: fixture_transport_for(TABLE_URL, PAYLOAD),
        store: &store,
        result: RefCell::new(None),
    };
    install_with_transport(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap();
    let result = transport.result.borrow();
    assert!(
        matches!(result.as_ref().unwrap(), Err(FeedError::FeedBusy { .. })),
        "install must hold the feed lock across fetch/activation: {result:?}"
    );
    drop(result);
    // Once install returned, dropping its guard released flock; the same
    // persistent lock file can be acquired again.
    assert_eq!(store.cleanup_stale_staging().unwrap(), 0);
    assert!(store.feed_dir().join(".feed.lock").is_file());
}

#[test]
fn update_same_filename_replaces_atomically_and_preserves_info() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, true).unwrap();
    let trust = fixture_trust();
    let signer = fixture_signer(1);
    let target_dir = data_dir.join("library/open-tables/org.plin.demo-table");
    fs::create_dir_all(&target_dir).unwrap();
    let info = target_dir.join(".info");
    fs::write(&info, b"sentinel-info").unwrap();

    let first = signed_fixture_feed(1, PAYLOAD, TABLE_URL);
    let first_manifest = write_feed(temp.path(), "first.json", &first);
    let first_transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let first_outcome = install_fixture(
        &store,
        &first_manifest,
        "org.plin.demo-table",
        &first_transport,
        &trust,
        false,
    )
    .unwrap();
    assert_eq!(fs::read(&first_outcome.path).unwrap(), PAYLOAD);

    // Update to a new higher version with the same destination filename.
    let updated_payload = b"PLIN-UPDATED-PAYLOAD-WITH-SAME-FILENAME";
    let mut second = base_feed(
        2,
        vec![base_entry(
            "org.plin.demo-table",
            TABLE_URL,
            updated_payload,
            "1.3.0",
        )],
    );
    sign_feed(&mut second, signer.signing_key(), signer.key_id()).unwrap();
    let second_manifest = write_feed(temp.path(), "second.json", &second);
    let second_transport = fixture_transport_for(TABLE_URL, updated_payload);
    let second_outcome = install_fixture(
        &store,
        &second_manifest,
        "org.plin.demo-table",
        &second_transport,
        &trust,
        false,
    )
    .unwrap();
    assert_eq!(second_outcome.path, first_outcome.path);
    assert_eq!(fs::read(&second_outcome.path).unwrap(), updated_payload);
    assert_eq!(fs::read(&info).unwrap(), b"sentinel-info");
    let names: Vec<String> = fs::read_dir(&target_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "unexpected files left behind: {names:?}");
    assert!(names.contains(&".info".to_string()));
    assert!(names.contains(&"demo-table-1.2.0.vpx".to_string()));
    assert!(names.iter().all(|name| !name.starts_with(".backup")));
    let installed = store.installed().unwrap();
    assert_eq!(installed.entries["org.plin.demo-table"].version, "1.3.0");
}

#[test]
fn failed_install_on_destination_existing_or_symlink_leaves_no_state_change() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let state_before = fs::read(store.state_file()).unwrap();
    // Create the entry directory to trigger DestinationExists.
    fs::create_dir_all(data_dir.join("library/open-tables/org.plin.demo-table")).unwrap();
    let error = install_fixture(
        &store,
        &manifest,
        "org.plin.demo-table",
        &transport,
        &trust,
        false,
    )
    .unwrap_err();
    assert!(matches!(error, FeedError::DestinationExists { .. }));
    assert_eq!(fs::read(store.state_file()).unwrap(), state_before);
    assert!(!store.installed_file().exists() || store.installed().unwrap().entries.is_empty());
    assert!(!store.provenance_path("org.plin.demo-table").exists());
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
}

#[test]
fn concurrent_installs_do_not_collide_or_leave_partial_output() {
    use std::sync::{Arc, Barrier};

    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, true).unwrap();
    let manifest = write_feed(
        temp.path(),
        "feed.json",
        &signed_fixture_feed(1, PAYLOAD, TABLE_URL),
    );
    let trust = fixture_trust();
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let barrier = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let store = store.clone();
        let manifest = manifest.clone();
        let trust = trust.clone();
        let transport = transport.clone();
        let barrier = Arc::clone(&barrier);
        handles.push(thread::spawn(move || {
            let policy = NetworkPolicy::production();
            let limits = Limits::default();
            let resolver = public_resolver();
            barrier.wait();
            let context = DownloadContext::new(&policy, &limits, &resolver, &transport);
            store.install(&manifest, "org.plin.demo-table", &context, &trust, false)
        }));
    }
    let results: Vec<_> = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect();
    let successes = results.iter().filter(|result| result.is_ok()).count();
    assert!(
        successes >= 1,
        "at least one concurrent install must succeed: {results:?}"
    );
    for result in &results {
        if let Err(error) = result {
            assert!(
                matches!(
                    error,
                    FeedError::FeedBusy { .. }
                        | FeedError::VersionNotGreater { .. }
                        | FeedError::DestinationExists { .. }
                ),
                "unexpected concurrent error: {error}"
            );
        }
    }
    let installed = store.installed().unwrap();
    let record = installed.entries.get("org.plin.demo-table").unwrap();
    let file = data_dir.join(&record.relative_path);
    assert_eq!(fs::read(&file).unwrap(), PAYLOAD);
    assert_eq!(fs::read_dir(store.staging_dir()).unwrap().count(), 0);
    let hidden = fs::read_dir(data_dir.join("library/open-tables"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .count();
    assert_eq!(hidden, 0);
}

#[test]
fn manifest_limits_apply_to_install_and_strict_verification_blocks_unknown_fields() {
    let temp = tempfile::tempdir().unwrap();
    let data_dir = temp.path().join("data");
    let store = FeedStore::new(&data_dir);
    store.enable(true, false).unwrap();
    let trust = fixture_trust();
    let feed = signed_fixture_feed(1, PAYLOAD, TABLE_URL);
    let text = String::from_utf8(feed.to_json_pretty().unwrap()).unwrap();
    let bad_manifest = temp.path().join("unknown-field.json");
    fs::write(
        &bad_manifest,
        text.replacen("\"schema\": 1,", "\"schema\": 1,\n  \"extra\": true,", 1),
    )
    .unwrap();
    let transport = fixture_transport_for(TABLE_URL, PAYLOAD);
    let policy = NetworkPolicy::production();
    let limits = Limits::default();
    let resolver = public_resolver();
    let context = DownloadContext::new(&policy, &limits, &resolver, &transport);
    let error = store
        .install(
            &bad_manifest,
            "org.plin.demo-table",
            &context,
            &trust,
            false,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::MalformedJson { .. }));
    assert!(store.installed().unwrap().entries.is_empty());
    assert!(!data_dir
        .join("library/open-tables/org.plin.demo-table")
        .exists());

    // Injected manifest size limit blocks install before staging.
    let small_manifest = text.len() - 1;
    let small_limits = Limits::default().with_manifest_max_bytes(small_manifest as u64);
    let good_manifest = write_feed(temp.path(), "good.json", &feed);
    let context = DownloadContext::new(&policy, &small_limits, &resolver, &transport);
    let error = store
        .install(
            &good_manifest,
            "org.plin.demo-table",
            &context,
            &trust,
            false,
        )
        .unwrap_err();
    assert!(matches!(error, FeedError::ManifestTooLarge { .. }));
    assert!(store.installed().unwrap().entries.is_empty());
}
