# Open Tables Production Public Keys

This directory contains **public keys only**, committed for the Open Tables
production feed ID `plin-open-tables`. The CLI embeds these files at build time
with `include_str!` from `EMBEDDED_PRODUCTION_KEY_FILES` in
`rust/crates/plin-open-tables/src/keys.rs`. Tests and local `--keys-dir` runs
override the embedded ring with test-only fixtures.

## Current key ring

| Key ID | File | Algorithm | Status |
|---|---|---|---|
| `plin-feed-2026-01` | `plin-feed-2026-01.json` | `ed25519` | Active production public key |

Key file format:

```json
{
  "key_id": "plin-feed-2026-01",
  "algorithm": "ed25519",
  "public_key": "<standard padded base64 of 32 bytes>",
  "test_only": false
}
```

Private key material is never placed in this directory or anywhere in the
repository.

## Production private key custody

The matching private key for `plin-feed-2026-01` is kept offline outside the
repository at:

```text
/home/gnuton/.config/plin/keys/plin-feed-2026-01.key
```

Requirements for that file:

- Mode `0600` (directory mode `0700`).
- JSON format with `"key_id": "plin-feed-2026-01"`,
  `"algorithm": "ed25519"`, `"public_key": "<base64 32 bytes>"`,
  `"test_only": false`, and `"private_key": "<standard padded base64 of the
  32-byte Ed25519 seed>"` (the parser also accepts the field name `"seed"`).
- Never committed to git, copied into CI secrets or environment variables,
  passed to workflow jobs, or included in release artifacts.
- Used only by the offline `plin-feed-sign` helper on a maintainer machine, as
  documented in `feed/README.md` and `feed/curation/CHECKLIST.md`.

Test keypairs live only under `feed/fixtures/keys/`, contain `"private_key"`,
and are marked `"test_only": true`. Trust-store loading rejects private key
material outside `feed/fixtures/keys/` and rejects test-only keys in embedded
production key files.

## Rotation

1. Generate a new Ed25519 keypair offline; store the new private key at a new
   offline path outside the repository with mode `0600`.
2. Add the new public key JSON file here with a new `key_id`.
3. Add the new `(path, include_str!(...))` entry to
   `EMBEDDED_PRODUCTION_KEY_FILES` in
   `rust/crates/plin-open-tables/src/keys.rs` and update
   `feed/keys/README.md`.
4. During the overlap window, sign production manifests with both old and new
   keys (the verifier accepts any valid trusted signature and ignores unknown
   or retired keys when a valid trusted signature exists).
5. After the overlap window, remove the retired public key from this directory
   and the embedded ring in a reviewed change.

Never generate, store, or use a production private key in CI, tests, or the
repository. Tests must use `feed/fixtures/keys/` only.
