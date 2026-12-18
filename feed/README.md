# Plin Open Tables Feed

The Open Tables feed is an **opt-in, off-by-default** curated channel for
original or explicitly licensed **ROM-free** virtual pinball tables. The Plin
bundle remains content-free: feed entries are downloaded and installed only at
runtime by the user, and Plin never scrapes, mirrors, proxies, or re-hosts
community files or unlicensed metadata/media.

`plin-open-tables` owns manifest parsing, Ed25519 verification, curation-policy
guards, guarded HTTPS download, private staging, SHA-256/size verification,
atomic activation, and provenance/attribution records. `plin` exposes these
operations; `plind` and the UI API use the same crate in later steps.

**Plin never writes `.info`.** VPinFE owns `.info` and the table manifest. Plin
preserves any pre-existing `.info` sentinel untouched during install,
update, and uninstall.

## Directory layout

- `feed/schema/feed-v1.json` — JSON Schema documentation for manifest schema 1.
- `feed/keys/` — committed **production public keys only** plus key-custody
  notes (`README.md`).
- `feed/curation/CHECKLIST.md` — human curation, evidence, and offline signing
  checklist.
- `feed/fixtures/` — clearly marked non-production test keys and fixture feeds.
  Test private keys live only under `feed/fixtures/keys/` and are marked
  `"test_only": true`. No test key is trusted for production feed IDs.

## Manifest contract

Top-level fields (schema `1`, strict JSON: unknown and duplicate fields are
rejected, floating-point numbers are rejected):

| Field | Contract |
|---|---|
| `schema` | Must be `1`. |
| `feed_id` | `plin-open-tables` for production; test feeds must use a `test.` prefix (for example `test.open-tables`) and test-only keys. |
| `feed_version` | Positive integer, monotonic per `feed_id`. A lower version is rejected; the same version is accepted only when the stored manifest digest matches. |
| `generated_at` | Non-empty timestamp string without control characters (for example `2026-12-18T12:00:00Z`). |
| `entries` | 1,000 entries maximum (default limit). Duplicate entry IDs are rejected. |
| `signatures` | At least one detached Ed25519 signature over the canonical payload. |

Entry fields: `id` (safe lowercase ID `[a-z0-9][a-z0-9._-]*`, no `..`, no
leading dot, separators, or traversal), `title`, non-empty `authors`, SPDX
`license`, `license_url`, `evidence_url`, `source_url`, `download_url`,
lowercase 64-hex `sha256`, `size_bytes` (1 byte to 512 MiB), strict semver
`version`, the four required-true attestations `rom_free`,
`automation_allowed`, `redistribution_allowed`, `third_party_assets_cleared`,
`attribution`, and `compatibility` (`runtime` must be `vpx109` until another
runtime is supported, strict semver `min_runtime_version`, and
`required_plugins`).

All four URLs must parse, contain no credentials/userinfo/control characters,
use HTTPS under the production policy, and must not target a denied host.
`download_url` must additionally end in an allowlisted `.vpx` basename with no
encoded path separators, traversal segments, or double extensions.

### Limits (defaults; injectable in tests)

- Manifest: 2 MiB maximum, 1,000 entries maximum.
- Table payload: 512 MiB maximum; exact `size_bytes` and `sha256` verified.
- Sidecars: 256 KiB each and 1 MiB total (`.txt`, `.md`, `.json`, `.toml`,
  `.ini` only).
- Redirects: up to 5, manually followed and revalidated at every hop.

### SPDX license allowlist

Only these SPDX identifiers are accepted for installable entries; empty values,
unknown identifiers, and `LicenseRef-*` expressions are rejected:

- `CC0-1.0`
- `CC-BY-4.0`
- `CC-BY-SA-4.0`
- `MIT`
- `Apache-2.0`
- `GPL-3.0-or-later`

The list is defined in `ALLOWED_LICENSES` in
`rust/crates/plin-open-tables/src/manifest.rs`; keep this document and the code
in sync.

## Payload and download guards

- **Production network policy:** HTTPS only; no userinfo/credentials or
  control characters; every hostname resolution and redirect Location is
  revalidated. Literal or resolved non-public IPs are rejected, including
  loopback, RFC 1918 private, link-local/metadata (`169.254.169.254`,
  `fe80::/10`), CGNAT (`100.64.0.0/10`), documentation/benchmarking/reserved,
  multicast/broadcast/unspecified, IPv6 ULA (`fc00::/7`), and IPv4-mapped
  private/metadata addresses.
- **Denied hosts:** suffix matching after lowercase, trailing-dot removal, and
  IDNA/punycode normalization, plus exact label matching, blocks VPUniverse,
  VPForums, VPinMediaDB, VPS DB, and VPinPlay domains:
  `vpuniverse.com`, `vpforums.com`, `vpforums.org`, `vpinmediadb.net`,
  `vpinmediadb.com`, `vpinmediadb.org`, `vpinmediadb.io`, `vpsdb.com`,
  `vpsdb.net`, `vpsdb.org`, `vpsdb.io`, `vpinplay.com`, `vpinplay.net`,
  `vpinplay.io`, and DNS labels `vpuniverse`, `vpforums`, `vpinmediadb`,
  `vpsdb`, `vpinplay`.
- **Redirects:** followed manually up to 5 hops; every hop is checked for
  scheme, credentials, denylisted host, DNS resolution, and public IP before a
  request. Fragments are stripped. Non-HTTP(S) schemes are rejected.
- **Allowlist:** `.vpx` tables and text/metadata sidecars `.txt`, `.md`,
  `.json`, `.toml`, `.ini` only. Archives (`.zip`, `.vpxz`, nested archives),
  executables/scripts (`.exe`, `.sh`, `.bat`, `.vbs`, and similar), double
  extensions, symlinks, hard links, hidden filenames, and unknown types are
  rejected. No archive extraction is ever performed.
- **Streaming caps:** `Content-Length` is checked when present and streamed
  bytes are hard-capped. The payload is written to a unique 0700 directory under
  `<data_dir>/feed/staging/`, hashed while streaming, and re-verified on disk
  before activation.
- **Activation:** Plin pins the data, feed, library, `open-tables`, entry, and
  provenance directories with `O_DIRECTORY | O_NOFOLLOW` descriptors and uses
  `*at` syscalls (`openat`, `mkdirat`, `renameat`, `renameat2(NOREPLACE)`,
  `unlinkat`, `statat`) for all activation, provenance, state, and rollback
  operations. Directory identities are revalidated after download and before
  metadata writes, so a parent/entry/provenance symlink swap is rejected
  without writing or deleting through the swapped path. The verified `.vpx`
  file is atomically renamed into
  `<data_dir>/library/open-tables/<entry-id>/<safe-filename>.vpx`; existing
  destinations are rejected for fresh installs, while updates require a
  strictly greater entry version and are rolled back via the pinned descriptors
  on failure. Provenance is written atomically through the pinned provenance
  directory descriptor to `<data_dir>/feed/provenance/<entry-id>.json`, and
  `installed.json`/`state.json` are updated atomically through the pinned feed
  directory descriptor. Failed installs clean staging and leave active installs
  and `.info` untouched.
- **Feed lock:** state mutations, installs, updates, and uninstalls acquire a
  non-blocking exclusive advisory `flock` on the persistent
  `<data_dir>/feed/.feed.lock` file for the full operation. The OS releases the
  lock automatically on descriptor close or crash; there is no PID-based stale
  takeover or unlink-on-drop race.

The test-only loopback HTTP allowance is a library API
(`NetworkPolicy::test_fixture_loopback`) used only by fixture tests. It is not
exposed as a CLI flag or environment variable.

## Opt-in, automation, and state

The feed is disabled by default and no entry is installed on startup.

```sh
plin feed validate <manifest> [--keys-dir <dir>] [--json]
plin feed list <manifest> [--keys-dir <dir>] [--json]
plin feed enable --accept-policy [--automation] [--data-dir <dir>] [--json]
plin feed status [--data-dir <dir>] [--keys-dir <dir>] [--json]
plin feed install <manifest> <entry-id> [--auto] [--data-dir <dir>] [--keys-dir <dir>] [--json]
plin feed uninstall <entry-id> [--data-dir <dir>] [--json]
plin feed disable [--data-dir <dir>] [--json]
```

- `validate`, `list`, and `status` are read-only and perform no network I/O;
  they work while the feed is disabled.
- `enable` requires `--accept-policy`. Manual installs require `enabled`;
  `--auto` or automated updates additionally require `--automation` opt-in.
- Per-feed version cursors and installed records live in
  `<data_dir>/feed/state.json` and `<data_dir>/feed/installed.json` (default
  `<data_dir>` = `$XDG_DATA_HOME/plin`).
- Entry version updates require a strictly greater semver; downgrade/equal
  requires `plin feed uninstall <entry-id>` first.
- Uninstall removes only the recorded table file and provenance/installed
  record, preserving `.info` and other files.

## Trust model and key rotation

- Manifests are signed with Ed25519 over RFC 8785 JCS JSON canonicalization
  with the top-level `signatures` field removed (recursively sorted object
  keys, integer numbers only, JCS string escaping).
- Signatures use canonical standard padded base64 of exactly 64 bytes and
  `algorithm: "ed25519"`. `key_id` is a non-empty safe identifier.
- At least one signature must verify against a trusted key. Unknown/retired key
  IDs are ignored when a valid trusted signature exists; unsupported algorithms
  and malformed signatures are rejected.
- `plin-open-tables` is the production feed ID and must be signed only by
  production (non-test-only) keys. Test feeds must use a `test.` feed ID and
  test-only keys. Production keys cannot validate test feeds and test keys can
  never be trusted for the production feed ID.
- Key rotation adds a new public key file under `feed/keys/` with a new
  `key_id`, embeds it in `EMBEDDED_PRODUCTION_KEY_FILES` in
  `rust/crates/plin-open-tables/src/keys.rs`, and signs during an overlap window
  with both old and new keys. Old public keys remain trusted until the rotation
  window closes, then are removed from the embedded ring.

### Key files

Public key file format (for example `feed/keys/plin-feed-2026-01.json`):

```json
{
  "key_id": "plin-feed-2026-01",
  "algorithm": "ed25519",
  "public_key": "<standard padded base64 of 32-byte Ed25519 public key>",
  "test_only": false
}
```

Test key files under `feed/fixtures/keys/` may additionally contain
`"private_key"` (or `"seed"`): standard padded base64 of the 32-byte Ed25519
seed, and **must** be marked `"test_only": true`. Loading a trust store rejects
private key material outside `feed/fixtures/keys/` and rejects test-only keys
in embedded production key files.

The production private key for `plin-feed-2026-01` is stored offline outside
the repository at:

```text
/home/gnuton/.config/plin/keys/plin-feed-2026-01.key  (mode 0600, directory 0700)
```

It uses the same JSON fields with `"test_only": false` and
`"private_key": "<base64 32-byte seed>"` and must never be committed, placed in
CI secrets/environment variables, or included in artifacts. See
`feed/keys/README.md` and `feed/curation/CHECKLIST.md`.

## Offline signing procedure

The repository includes the offline helper binary `plin-feed-sign`. It reads
unsigned or already-signed feed JSON plus a key file, validates manifest fields
and curation policy, adds or replaces the signature for the key's `key_id`,
verifies the result, and atomically writes the signed JSON. It never logs
private key material and is never invoked automatically by CI or tests.

```sh
# Test fixture example (committed test-only key)
cargo run --locked --manifest-path rust/Cargo.toml \
  -p plin-open-tables --bin plin-feed-sign -- \
  feed/fixtures/unsigned-feed.json \
  feed/fixtures/keys/test-key-2026-01.json \
  /tmp/plin-test-signed.json

# Production curation example (offline maintainer machine only)
cargo run --locked --manifest-path rust/Cargo.toml \
  -p plin-open-tables --bin plin-feed-sign -- \
  /path/to/unsigned-production-feed.json \
  /home/gnuton/.config/plin/keys/plin-feed-2026-01.key \
  /path/to/signed-production-feed.json
```

The unsigned input may omit `signatures` or set it to `[]`. A curator follows
`feed/curation/CHECKLIST.md`, records evidence and reviewer sign-off, signs
offline, and then validates the signed feed:

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed validate /path/to/signed-production-feed.json --json
```

## Tests and verification

Feed tests use committed test-only keys and injected transports or a local
loopback fixture server; they never make live network requests.

```sh
bash scripts/ci/test-feed.sh
cargo test --locked --manifest-path rust/Cargo.toml -p plin-open-tables
cargo test --locked --manifest-path rust/Cargo.toml -p plin-cli
```
