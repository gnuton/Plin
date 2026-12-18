# Plin (working name)

Plin is a planned Linux virtual pinball bundle for Steam Deck, desktop Linux,
and home pinball cabinets. This repository currently contains a **scoped
walking skeleton**: Rust configuration/core/daemon/CLI crates, a Svelte
setup/control UI, package/release scripts, and static scaffolds for deferred
runtime/frontend/Flatpak work. It is not yet a playable bundle.

- **Repository:** <https://github.com/gnuton/Plin.git>
- **Status:** walking skeleton (a slice of Phase 0/1 work; it does not close
  Phase 0, RG-0, or RG-1). Scoped walking-skeleton steps 1–9 are complete;
  GitHub Actions workflows are defined in `.github/workflows/` and the local
  aggregate is `scripts/ci/verify.sh`. Release target `v0.1.0-alpha.1` is the
  walking-skeleton prerelease built and published by the release workflow from
  the verified `main` commit.
- **License:** GPL-3.0-or-later (`LICENSE`); see `NOTICE` and `legal/`
- **Pinned toolchains:** Rust 1.100.1 (`rust-toolchain.toml`), Node 22
  (`.nvmrc`, `web/.node-version`), pnpm 10.34.9 (`web/package.json`)

## What exists now

- `plin-core` (library): shared `PlinError`/`Result`, version helper, XDG path
  model, display roles, stable table IDs, EDID SHA-256 fingerprints, safe
  atomic file writes, and UTC timestamp helpers.
- `plin-config` (library): schema-1 TOML configuration types, strict
  validation with field paths, `config.toml.bak` snapshot recovery, atomic
  saves, EDID-set profile resolution, and deterministic precedence resolution
  (`resolve_profile`, `resolve_table`).
- `plin-open-tables` (library + `plin-feed-sign` offline helper): strict
  schema-1 Open Tables manifest validation, RFC 8785 JCS canonicalization and
  Ed25519 verification, SPDX/license/attestation curation policy, host/IP/URL
  and redirect download guards, payload allowlist, private staging, atomic
  install/uninstall with provenance and attribution, and opt-in feed state.
- `plin-vpx`, `plin-display`, and `plin-runtime`: `vpx109` adapter and golden
  INI/argv generation, EDID/session detection and display/compositor artifacts,
  and signed runtime manifest verification, atomic store install, and rollback.
- `plind` (library + `plind` binary): loopback HTTP/JSON + SSE and Unix-socket
  daemon with per-session bearer token, Host/Origin/CSRF guards, launch state
  machine and process-group supervisor against the fake VPX stub, Open Tables
  feed endpoints, redacted diagnostics export, and content-free backup/restore,
  repair, host-plan, and Steam shortcut helpers. `--web-dir web/dist` serves
  the built control UI same-origin from an allowlisted static tree, injects the
  per-session token into the index placeholder, and enforces CSP, loopback
  Host/Origin checks, `nosniff`, and no-store/immutable caching rules.
- `web/`: Svelte 5 + TypeScript + Vite setup/control UI served by `plind`
  (dashboard, setup guide, read-only display profiles, opt-in Open Tables
  feed with explicit policy acceptance/validation/confirmed manual installs,
  redacted diagnostics export, gamepad navigation helper, and component
  tests). Production build/tests use no external network, fonts, or CDNs.
- `plin-cli` (`plin` binary): `--version`, `validate-config`, `detect`,
  `feed validate|list|status|enable|disable|install|uninstall`, `launch`,
  `diagnostics export`, `profile apply`, `runtime verify`, `rollback`,
  `backup`, `restore`, `repair`, `host-plan`, and `steam-shortcut`.
- `config/examples/cabinet.toml`: example schema-1 cabinet configuration.
- `feed/`: feed policy, production public key ring (public only), curation
  checklist, JSON Schema, and test-only fixtures (`feed/fixtures/`).
- **Packaging:** `scripts/ci/build-release.sh` builds release binaries, the
  production web bundle, offline notices/SBOM, portable tarball, Debian `.deb`,
  web-only archive, `release-manifest.json`, and `SHA256SUMS`;
  `scripts/ci/generate-notices.sh` generates `legal/NOTICES.txt` and
  `legal/SBOM.json` from committed inventory/lockfiles;
  `scripts/ci/package-loop.sh` extracts and smoke-checks every artifact and
  rejects forbidden files/secrets. `packaging/systemd/plin.service` is the
  systemd user unit.
- **Static scaffolds (not built/tested as real components):**
  - `runtime/`: Ubuntu 22.04/glibc 2.35 Containerfile scaffold, `versions.lock`,
    and fixture-tested `scripts/audit-elf.sh` for the deferred VG-1 VPX build.
  - `frontend/vpinfe/`: `upstream.lock` pinning VPinFE v3.0.0 (MIT) with
    integration build steps deferred to VG-3; VPinFE/Chromium are not vendored.
  - `frontend/theme-plin/`: original GPL-3.0-or-later theme skeleton (no
    community assets), contract alignment deferred to VG-3.
  - `frontend/plin-bridge/`: deferred Python interface/bridge contract skeleton.
  - `packaging/flatpak/`: non-buildable prototype manifest with the R1 default
    permissions; Flatpak build deferred to VG-4.
- `legal/`: preliminary offline compliance artifacts
  (`license-inventory.json`, `NOTICES.txt`, `SBOM.json`) marked pending VG-6.
- `docs/`: architecture, requirements, delivery plan, CI/CD contract, and
  research.

Deferred beyond this slice: real VPX 10.9 build/glibc 2.35 gate (VG-1), real
VPinFE 3.0.0/Chromium build and integration (VG-3), real Flatpak/OSTree/AppImage
builds (VG-4), display/hardware/input validation gates, VG-6 final legal audit,
and the optional GHCR container image (no verified Dockerfile yet). Publishing
and verifying the `v0.1.0-alpha.1` walking-skeleton prerelease is the final
Step 9 action on GitHub Actions for this slice.

## Quickstart (current walking skeleton)

Prerequisites: Linux x86_64, a C linker driver such as `cc`, and Rust 1.100.1
with `rustfmt` and `clippy` (rustup reads `rust-toolchain.toml`). Web and
packaging work also need Node 22, pnpm 10.34.9, Python 3.11+, `tar`, `gzip`,
`sha256sum`, `dpkg-deb`, and binutils (`objdump`/`readelf`).

```sh
# Validate the example configuration
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  validate-config config/examples/cabinet.toml

# Machine-readable validation
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  validate-config config/examples/cabinet.toml --json

# Lightweight environment detection
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  detect --json

# Open Tables feed: validate/list fixture with test keys (read-only, no network)
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed validate feed/fixtures/valid-feed.json --keys-dir feed/fixtures/keys --json

# Opt-in feed state (disabled by default; installs require an enabled feed)
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed status --data-dir /tmp/plin-data --json
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed enable --accept-policy --data-dir /tmp/plin-data --json

# Headless supervised launch against the fake VPX stub (synthetic table path)
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  launch /path/to/table.vpx --table-id vps:1 \
  --vpx-bin rust/crates/plind/tests/fixtures/fake_vpx.py --json

# Redacted diagnostics export and content-free backup/restore
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  diagnostics export --json
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  backup --json

# Control UI: locked install, tests, and production build (Node 22 / pnpm 10)
pnpm --dir web install --frozen-lockfile
pnpm --dir web run dev   # dev shell shows "Not served by plind" (no fake token)
bash scripts/ci/test-web.sh
pnpm --dir web run build

# Daemon (prints connection info without token; token is in the 0600 state file)
cargo run --locked --manifest-path rust/Cargo.toml -p plind --bin plind -- \
  --listen-port 0

# Serve the built UI same-origin with the real API (open the printed loopback URL)
cargo run --locked --manifest-path rust/Cargo.toml -p plind --bin plind -- \
  --listen-port 0 --web-dir web/dist
```

The production web build (`web/dist`) is gitignored; build it before passing
`--web-dir web/dist` to `plind`. Runtime `verify` requires `--keys-dir` with
trusted runtime public key JSON files; no runtime trust keys are embedded in
this walking skeleton.

## Local CI scripts

Run from any directory; scripts resolve the repository root yourself.

```sh
bash scripts/ci/format-rust.sh        # TI-01 cargo fmt + rust/Cargo.lock unchanged
bash scripts/ci/lint-rust.sh          # TI-02 clippy -D warnings (--locked)
bash scripts/ci/test-rust.sh          # TI-03 Rust workspace tests (--locked)
bash scripts/ci/rust.sh               # wrapper running format + lint + test
bash scripts/ci/test-web.sh           # TI-06..08 locked pnpm, typecheck, tests, build
bash scripts/ci/test-scripts.sh       # TI-09 shell tests, ELF-audit fixture, CLI smoke
bash scripts/ci/test-feed.sh          # TI-10 feed security fixtures (local only)
bash scripts/ci/test-daemon.sh        # TI-11 daemon/supervisor/CLI tests
bash scripts/ci/package-loop.sh       # TI-12 build + extract/smoke package loop
bash scripts/ci/lint-workflows.sh     # TI-13 pinned actionlint v1.7.12
bash scripts/ci/check-docs-links.sh   # TI-14 relative Markdown link check
bash scripts/ci/check-test-inventory.sh # TI-15 docs/05 parity with CI workflows
bash scripts/ci/release-guard.sh      # release tag/dry-run guard (env inputs)
bash scripts/ci/verify.sh             # run all required checks in sequence
```

`scripts/ci/test-web.sh`, `test-feed.sh`, `test-daemon.sh`, `test-scripts.sh`,
`check-docs-links.sh`, and `check-test-inventory.sh` use temporary
directories/loopback fixtures and no live network. `lint-workflows.sh`
downloads the pinned `actionlint` v1.7.12 linux/amd64 release binary on cache
miss into `/tmp/opencode` or `$RUNNER_TOOL_CACHE`, verifies its pinned SHA-256,
and runs real actionlint (with shellcheck integration when shellcheck is
present). `verify.sh --list` prints the check list; `verify.sh` runs every
required check and summarizes elapsed time, failing non-zero if any check
fails.

## GitHub Actions CI and release workflows

- `.github/workflows/ci.yml`: runs on `push` to branches, `pull_request`,
  `workflow_dispatch`, and `workflow_call` with top-level
  `permissions: contents: read` and CI concurrency cancellation. Jobs
  `inventory`, `docs`, `workflow-lint`, `rust` (format/lint/test scripts), `web`,
  `scripts`, `feed`, `daemon`, and `packaging` invoke the local scripts above.
  Actions are pinned by full commit SHA; Rust 1.100.1, Node 22 (`.nvmrc`), and
  pnpm 10.34.9 are installed from pinned configuration, with Cargo/pnpm caches
  keyed on lockfiles and toolchains.
- `.github/workflows/release.yml`: runs on `push` tags `v*` and
  `workflow_dispatch` with boolean `dry_run` defaulting to `true`. `guard`
  validates tag format, workspace version, and `origin/main` ancestry through
  `scripts/ci/release-guard.sh`; `verify` reuses `ci.yml` via `workflow_call`;
  `package` runs `build-release.sh --out dist` and
  `package-loop.sh --out dist --skip-build` and uploads the five artifacts as a
  workflow artifact; `publish` runs only on a real tag push or tag dispatch with
  `dry_run: false`, verifies the downloaded artifacts/checksums, and creates a
  GitHub Release (prerelease for alpha tags) with `GITHUB_TOKEN` and job-scoped
  `permissions: contents: write`. No PATs, deploy keys, or production signing
  keys are used. Dry-run branch dispatches package artifacts without requiring
  a tag and never publish.
- The optional GHCR container image job is omitted because no reviewed
  Dockerfile/image smoke test exists yet. The scheduled dry-run and
  `v0.1.0-alpha.1` walking-skeleton prerelease publish exercise these
  workflows from the verified `main` commit; run and release URLs are recorded
  on GitHub, not in this file.

## Packaging and release artifacts

```sh
# Regenerate deterministic offline legal artifacts from committed inputs
bash scripts/ci/generate-notices.sh

# Build release binaries, web bundle, and all walking-skeleton artifacts
bash scripts/ci/build-release.sh --out dist

# Build and smoke-check every artifact (also supports --skip-build)
bash scripts/ci/package-loop.sh --out dist
bash scripts/ci/package-loop.sh --out dist --skip-build
```

Output-directory contract: `--out` may be nonexistent, empty, or contain only
the exact five current-version artifact names from a previous run
(`plin-<version>-linux-x86_64.tar.gz`, `plin_<debian-filename-version>_amd64.deb`,
`plin-web-<version>.tar.gz`, `release-manifest.json`, `SHA256SUMS`). A file or
symlink at `--out`, or any other/stale entry, is rejected with a clear error
and preserved; unrelated files are never deleted. `package-loop.sh` enforces
the same entry allowlist in build and `--skip-build` modes, requires
`SHA256SUMS` to contain exactly the four expected artifact lines (no
missing/extra/duplicate entries), and supports re-running on an existing valid
output directory.

Artifacts written under `dist/` (gitignored; version derived from
`rust/Cargo.toml`; current workspace version `0.1.0-alpha.1` maps to Debian
control version `0.1.0~alpha.1-1`):

- `plin-0.1.0-alpha.1-linux-x86_64.tar.gz` — portable root containing
  `bin/{plin,plind,plin-feed-sign}`, `lib/plin/web/` production bundle,
  `share/plin/systemd/plin.service`, `share/plin/docs/`, and
  `share/plin/legal/{NOTICES.txt,SBOM.json,license-inventory.json}`.
- `plin_0.1.0.alpha.1-1_amd64.deb` — Debian package (control `Version:
  0.1.0~alpha.1-1`) installing `/usr/bin/{plin,plind,plin-feed-sign}`,
  `/usr/lib/plin/web/`, `/usr/lib/systemd/user/plin.service`, and
  `/usr/share/doc/plin/` docs/legal files; no maintainer scripts. The artifact
  filename replaces `~` with `.` because GitHub Releases normalizes `~` in
  asset names, keeping published filenames aligned with `SHA256SUMS`.
- `plin-web-0.1.0-alpha.1.tar.gz` — production web bundle only.
- `release-manifest.json` — schema/version/artifacts with sizes/SHA-256,
  commit when available, and deterministic `source_date_epoch` metadata.
- `SHA256SUMS` — checksums for all artifacts above (not itself).

The offline `plin-feed-sign` helper is shipped as a binary only; no signing
keys, test keys, feed fixtures, source tables, ROMs, `node_modules`, source
maps, caches, or staging files are included. Production feed signing remains an
offline maintainer operation using a key outside the repository.

The tarball's `plin.service` and the Debian unit both use
`ExecStart=/usr/bin/plind` (matching the Debian install location). For a
portable extraction outside `/usr`, adjust `ExecStart` to the extracted
`bin/plind` path or install the binaries under `/usr/bin` before using it as a
systemd user unit; portable systemd installation is not exercised by CI. The
Debian control `Depends` uses `libgcc-s1` and `libc6 (>= <max GLIBC required by
the built binaries>)`, computed from the ELF symbol versions (2.39 on the
current glibc 2.43 build host; the runtime build itself targets glibc 2.35 at
VG-1) and recorded in `release-manifest.json`.

Real VPX runtime builds (VG-1), VPinFE/Chromium (VG-3), and real Flatpak/OSTree/
AppImage output (VG-4) are not produced by these scripts. The Flatpak manifest
is a static scaffold that exits non-zero if build attempted; the runtime
Containerfile fails until the full VPX commit SHA and digests are locked at
VG-1.

## Documentation

- [docs/README.md](docs/README.md): documentation index and summary
- [docs/01-requirements.md](docs/01-requirements.md): functional and
  non-functional requirements, acceptance scenarios
- [docs/03-architecture-decision.md](docs/03-architecture-decision.md):
  binding architecture decision, config schema, display tiers, validation gates
- [docs/04-delivery-plan.md](docs/04-delivery-plan.md): walking-skeleton
  execution slice, phases, repository layout, test strategy
- [docs/05-ci-cd-and-verification.md](docs/05-ci-cd-and-verification.md):
  CI/CD workflows, test inventory, iteration loops, feed key custody
- [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md)
- [feed/README.md](feed/README.md) and
  [feed/curation/CHECKLIST.md](feed/curation/CHECKLIST.md)

## License, legal, and naming boundary

Plin code is **GPL-3.0-or-later**. The first release is planned as free and
non-commercial pending a file-level legal audit and counsel review of upstream
components and old-MAME-like license residues; no Steam store listing or
commercial activity is planned before clearance. The preliminary offline
compliance artifacts in `legal/` (`license-inventory.json`, `NOTICES.txt`,
`SBOM.json`) are generated from committed lockfiles/inventory, mark unknown or
transitive packages `NOASSERTION`/see upstream, and are **not** a completed
legal audit (VG-6/AC-10 pending).

This repository and its future artifacts are content-free: no ROMs, community
tables, unlicensed artwork, media, or metadata dumps are bundled. Community
sites such as VPUniverse and VPForums remain manual browser links and manual
imports only. The only planned automated content path is an opt-in,
off-by-default curated Open Tables feed for original or explicitly licensed
ROM-free tables with declared and evidenced permissions plus a trusted Ed25519
signature; production signing private keys stay offline outside the repository.

"Plin" is a **working codename** pending trademark, domain, and package
namespace clearance; it is not a claim of trademark rights, and Plin does not
claim endorsement by or affiliation with Valve, Visual Pinball, VPinFE, or
other upstream projects.
