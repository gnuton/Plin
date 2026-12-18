# Changelog

All notable changes to Plin are documented here. Dates use UTC.

## [0.1.0-alpha.1] - 2026-12-18

Scoped **walking-skeleton** slice of Phase 0/1 work. This is a tested
integration slice with fixtures and fake stubs; it does not close Phase 0,
RG-0, or RG-1, and it is not yet a playable bundle.

### Added

- Rust workspace (`plin-core`, `plin-config`, `plin-vpx`, `plin-display`,
  `plin-runtime`, `plin-open-tables`, `plind`, `plin-cli`) pinned to Rust
  1.100.1 with committed `rust/Cargo.lock`.
- Schema-1 TOML config validation, snapshots/atomic writes, EDID-set profile
  matching, and deterministic precedence resolution; example
  `config/examples/cabinet.toml`.
- `vpx109` adapter with golden INI/argv generation, display/session probe
  artifacts, and signed runtime manifest verification/rollback.
- Opt-in, off-by-default Open Tables feed: strict manifest parsing, Ed25519
  verification, curation policy guards, download/payload guards, staged atomic
  install, provenance, and CLI commands. Test-only keys/fixtures live under
  `feed/fixtures/`; production public key ring is under `feed/keys/`.
- `plind` loopback HTTP/JSON + SSE and Unix-socket daemon with per-session
  bearer token, Host/Origin/CSRF guards, launch state machine/supervisor
  against a fake VPX stub, diagnostics export, backup/restore, repair,
  host-plan, Steam shortcut helpers, and same-origin control UI serving.
- Svelte 5 + TypeScript + Vite setup/control UI (`web/`) with setup guide,
  display profiles, opt-in feed UI, diagnostics export, gamepad navigation,
  component tests, and production build.
- `plin` CLI: `validate-config`, `detect`, `feed ...`, `launch`,
  `diagnostics export`, `profile apply`, `runtime verify`, `rollback`,
  `backup`, `restore`, `repair`, `host-plan`, and `steam-shortcut`.
- Local CI source-of-truth scripts split into `format-rust.sh` (TI-01),
  `lint-rust.sh` (TI-02), `test-rust.sh` (TI-03), and `rust.sh` wrapper;
  `test-web.sh` (TI-06–08), `test-scripts.sh` (TI-09), `test-feed.sh` (TI-10),
  `test-daemon.sh` (TI-11), and `package-loop.sh` (TI-12).
- Offline release packaging: `generate-notices.sh` (with stdlib Python helper)
  producing deterministic `legal/NOTICES.txt`, `legal/SBOM.json`, and
  `legal/license-inventory.json` from committed inventory/lockfiles;
  `build-release.sh` producing portable tarball, Debian `.deb`, web-only
  archive, `release-manifest.json`, and `SHA256SUMS`; `package-loop.sh`
  extract/smoke/forbidden-file verification.
- Systemd user unit `packaging/systemd/plin.service` and offline
  `plin-feed-sign` binary included in artifacts without any keys/fixtures.
- Static, honest scaffolds for deferred work: `runtime/` Containerfile,
  `versions.lock`, and fixture-tested `scripts/audit-elf.sh` (VG-1);
  `frontend/vpinfe/upstream.lock` pinning VPinFE v3.0.0 (VG-3);
  original `frontend/theme-plin/` skeleton; `frontend/plin-bridge/` interface
  skeleton; and non-buildable `packaging/flatpak/io.github.gnuton.Plin.yml`
  prototype with R1 permission set (VG-4).
- Project docs: expanded `README.md`, `CONTRIBUTING.md`, and this changelog.
- GitHub Actions workflows: `.github/workflows/ci.yml` (push branches, PR,
  manual, reusable `workflow_call`; jobs `inventory`, `docs`, `workflow-lint`,
  `rust`, `web`, `scripts`, `feed`, `daemon`, `packaging`) and
  `.github/workflows/release.yml` (tag push `v*` and `workflow_dispatch` with
  `dry_run` default true; `guard` -> reused CI `verify` -> `package` ->
  conditional `publish` with job-scoped `contents: write`). Actions are pinned
  by full commit SHA; Rust 1.100.1, Node 22, pnpm 10.34.9, and Cargo/pnpm cache
  keys follow the pinned toolchains/lockfiles.
- Local CI parity/guard scripts: `check-docs-links.sh` (TI-14),
  `lint-workflows.sh` (TI-13, pinned actionlint v1.7.12 with verified SHA-256
  download/cache), `check-test-inventory.sh` (TI-15, docs/05 inventory and
  Supporting scripts parity), `release-guard.sh` (tag format/version ancestry
  and dry-run/publish outputs), and `verify.sh` (sequential aggregate with
  elapsed-time PASS/FAIL summary). `test-scripts.sh` now covers positive and
  negative fixtures for these scripts.

### Notes

- Release output directories reject stale/unexpected entries and file/symlink
  `--out` paths without deleting unrelated files; `package-loop.sh` enforces
  the five-name output allowlist and exact `SHA256SUMS` contents.
- GitHub Releases normalize `~` in asset names to `.`, so the Debian artifact
  filename is `plin_0.1.0.alpha.1-1_amd64.deb` while its control `Version`
  remains `0.1.0~alpha.1-1`; published `SHA256SUMS` and
  `release-manifest.json` reference the downloadable asset filename.
- Preliminary legal artifacts are explicitly marked walking-skeleton pending
  VG-6/AC-10 and are not a completed legal audit. Unknown/transitive
  dependencies are marked `NOASSERTION` / see upstream.
- Deferred beyond this slice: real VPX 10.9 build and glibc 2.35 gate (VG-1),
  real VPinFE/Chromium build and integration (VG-3), real Flatpak/OSTree/
  AppImage builds (VG-4), hardware/display/input validation gates, the optional
  GHCR container image (no verified Dockerfile yet), and VG-6 final legal
  audit.
- Local checks pass before commit. Release target `v0.1.0-alpha.1` is the
  walking-skeleton prerelease; GitHub Actions CI, the release dry-run, and the
  prerelease publish are exercised from the verified `main` commit, with run
  and release evidence recorded on GitHub.
