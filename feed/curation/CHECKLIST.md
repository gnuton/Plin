# Open Tables Curation and Signing Checklist

Curation is a documented human review gate. It reduces risk but is not a
mechanical proof of non-infringement; final legal review and counsel sign-off
remain part of VG-6 before production feed publication. Every published entry
must have a record with the evidence below and a reviewer decision.

## Entry review

- [ ] **Boundary:** table is original or explicitly licensed, ROM-free, and not
      from a community site or unlicensed metadata/media source (VPUniverse,
      VPForums, VPinMediaDB, VPS DB, VPinPlay, etc.). The feed never scrapes,
      proxies, mirrors, or re-hosts those sites. Community sites remain manual
      browser links and manual imports only.
- [ ] **Identity and attribution:** entry `id` is a safe lowercase ID
      (`[a-z0-9][a-z0-9._-]*`, no `..`, leading dot, or separators), `title`,
      non-empty `authors`, `version` (strict semver), and `attribution` are
      accurate and complete.
- [ ] **SPDX license:** `license` is in the allowed list in `feed/README.md`
      and `ALLOWED_LICENSES` (`CC0-1.0`, `CC-BY-4.0`, `CC-BY-SA-4.0`, `MIT`,
      `Apache-2.0`, `GPL-3.0-or-later`); the license text or written permission
      is recorded. Empty values, unknown identifiers, and `LicenseRef-*` are
      rejected.
- [ ] **Evidence and source URLs:** `license_url`, `evidence_url`, and
      `source_url` are reachable HTTPS URLs with no credentials/userinfo and
      are not on the denied-host list. The evidence shows explicit permission
      for redistribution and automation from the author/rights holder.
- [ ] **Attestations:** all four are declared and true:
      `rom_free`, `automation_allowed`, `redistribution_allowed`,
      `third_party_assets_cleared`. Confirm no ROMs, manufacturer art/logos,
      or uncleared third-party assets are included.
- [ ] **Compatibility:** `compatibility.runtime` is `vpx109`,
      `min_runtime_version` is strict semver, and `required_plugins` are
      accurate.
- [ ] **Payload type and filename:** `download_url` is HTTPS, on a permitted
      host, points to a safe `.vpx` basename with no double extension, encoded
      separators, or traversal; sidecars if any are limited to `.txt`, `.md`,
      `.json`, `.toml`, `.ini`. No archives, executables, scripts, symlinks, or
      hard links.
- [ ] **Payload hash and size:** stage the exact payload, compute SHA-256 and
      byte size, and verify `sha256` (64 lowercase hex) and `size_bytes`
      (1..=512 MiB) in the manifest match the staged file.
- [ ] **Feed version:** `feed_version` is a positive integer strictly greater
      than the last accepted version for `feed_id` (or the same version only
      when reissuing byte-identical manifest content during an approved
      operation), and no entry `id` is duplicated.
- [ ] **Review record:** record reviewer identity, review date, evidence URLs,
      decision, and any conditions in `feed/curation/` (or the private curation
      repository for unpublished evidence).

## Signing key custody

- Production public keys live under `feed/keys/` and are embedded in the CLI.
- The production Ed25519 private key for `plin-feed-2026-01` lives offline
  outside the repository at
  `/home/gnuton/.config/plin/keys/plin-feed-2026-01.key`, mode `0600` inside a
  `0700` directory. Format: JSON with `key_id`, `algorithm: "ed25519"`,
  `public_key` (base64 32 bytes), `test_only: false`, and `private_key`
  (`private_key` or `seed`, standard padded base64 of the 32-byte Ed25519
  seed).
- Never commit the private key, copy it into CI secrets or environment
  variables, pass it to workflow jobs, or include it in release artifacts.
- CI and tests use only committed test keys under `feed/fixtures/keys/`, which
  are marked `"test_only": true` and are rejected for the production feed ID
  `plin-open-tables`.
- Production feed ID manifests must be signed by production keys. Test feeds
  must use a `test.` feed ID and test-only keys.
- Key rotation: add a new public key with a new `key_id` and embed it while
  keeping the old public key trusted; sign with both during the overlap window;
  retire the old public key only after the window closes.

## Offline signing procedure

1. Freeze the unsigned manifest JSON (schema 1 fields; `signatures` may be
   omitted or empty).
2. Run the offline helper on a maintainer machine (never in CI):

   ```sh
   cargo run --locked --manifest-path rust/Cargo.toml \
     -p plin-open-tables --bin plin-feed-sign -- \
     /path/to/unsigned-feed.json \
     /home/gnuton/.config/plin/keys/plin-feed-2026-01.key \
     /path/to/signed-feed.json
   ```

   The helper validates manifest fields/curation policy, signs the RFC 8785 JCS
   canonical payload with Ed25519, verifies its own signature with the derived
   public key, and atomically writes the result. It never prints or logs private
   key material.
3. Validate the signed manifest with only committed production public keys:

   ```sh
   cargo run --locked --manifest-path rust/Cargo.toml \
     -p plin-cli --bin plin -- feed validate /path/to/signed-feed.json --json
   ```

4. Archive the curated review record, signed manifest hash, and validation
   evidence. Do not publish until VG-6 curation and counsel clearance exist.

## Rollback and install checks

- `feed_version` rollback is rejected per `feed_id`; equal versions require the
  identical manifest digest.
- Entry updates require a strictly greater semver; downgrade or equal version
  requires `plin feed uninstall <entry-id>` then reinstall.
- Installs stage into a private 0700 directory under `<data_dir>/feed/staging/`,
  verify exact size and SHA-256, activate atomically, write provenance under
  `<data_dir>/feed/provenance/<entry-id>.json`, and roll back cleanly on any
  failure without modifying active installs or `.info`.
- Plin never writes `.info`; VPinFE imports the activated table and owns
  `.info` and library metadata.
