# CI/CD and Verification Operations

- **Status:** Execution contract for the scoped walking skeleton, amended 2026-12-18
- **Product:** Plin (working name), Linux virtual pinball bundle
- **Repository:** `https://github.com/gnuton/Plin.git` (public)
- **Related:** [01-requirements.md](01-requirements.md), [03-architecture-decision.md](03-architecture-decision.md), [04-delivery-plan.md](04-delivery-plan.md)

This document is the operational contract for GitHub Actions workflows, the test inventory, iteration loops, Open Tables feed signing and curation, and the boundary between the walking skeleton implemented in this cycle and work deferred to real Phase 0/1 validation. It is a scoped slice of Phase 0/1 work, not Phase 0 closure and not the full RG-1 release gate.

## 1. Workflows

Two workflow files live under `.github/workflows/`. Both invoke scripts in `scripts/ci/` so local runs and CI use the same commands. Workflows must not duplicate test logic that is not also available as a local script.

### 1.1 `.github/workflows/ci.yml`

**Triggers**

- `push` to any branch, including `main` (`branches: ['**']`, no tag trigger)
- `pull_request`
- `workflow_dispatch`
- `workflow_call` so the release workflow reuses the exact CI checks

**Permissions, secrets, and concurrency**

- Top-level `permissions: contents: read`.
- No repository secrets or personal access tokens are used in CI.
- `concurrency: group: ci-${{ github.workflow }}-${{ github.ref }}`, `cancel-in-progress: true`.

**Pinned tools and caches**

- Rust version pinned in root `rust-toolchain.toml`; `rust/Cargo.lock` committed.
- Node version pinned in `.nvmrc` and `web/.node-version`; pnpm version pinned in `web/package.json` `packageManager`; `web/pnpm-lock.yaml` committed.
- Lockfile enforcement: dependency-resolving Rust commands use `--locked` (`cargo build --locked`, `cargo clippy --locked`, `cargo test --locked`). `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` does not accept `--locked`, so the format script runs it and then checks `git diff --exit-code -- rust/Cargo.lock` (failing if the lockfile is missing or changed). Every local and CI web install runs `pnpm install --frozen-lockfile` in `web/` before typecheck, test, and build, and CI checks `git diff --exit-code -- web/pnpm-lock.yaml`. A missing or out-of-date lockfile fails CI.
- GitHub Actions pinned by full commit SHA and updated by reviewed changes.
- Caches are keyed by lockfile hash and toolchain version: Cargo registry/target cache keyed on `rust/Cargo.lock` and the Rust toolchain; pnpm store cache keyed on `web/pnpm-lock.yaml`. Caches never contain staging data, test keys used for production, or release artifacts.
- Required runner tools: `bash`, `git`, `tar`, `gzip`, `sha256sum`, `dpkg-deb`, Rust with `rustfmt` and `clippy`, Node and pnpm, and a pinned `actionlint` binary or action. `scripts/ci/lint-workflows.sh` uses pinned `actionlint` v1.7.12 for linux/amd64, verifies the pinned tarball and binary SHA-256 values, and caches the binary under `$RUNNER_TOOL_CACHE` or `/tmp/opencode` (download on cache miss is tool setup only; shellcheck integration runs automatically when shellcheck is available).

**Jobs**

| Job | Runner | Local source of truth | What runs |
|---|---|---|---|
| `inventory` | `ubuntu-latest` | `scripts/ci/check-test-inventory.sh` | Verifies every local test target is registered in the inventory and invoked by a workflow job, and that workflow jobs do not invoke unregistered scripts |
| `docs` | `ubuntu-latest` | `scripts/ci/check-docs-links.sh` | Checks relative Markdown links across `docs/`, README/CHANGELOG/CONTRIBUTING, and feed/runtime/frontend/packaging Markdown |
| `workflow-lint` | `ubuntu-latest` | `scripts/ci/lint-workflows.sh` | Runs pinned `actionlint` on `.github/workflows/*.yml` |
| `rust` | `ubuntu-latest` | `scripts/ci/format-rust.sh`, `scripts/ci/lint-rust.sh`, `scripts/ci/test-rust.sh` | `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` with `rust/Cargo.lock` unchanged check, `cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings`, `cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --locked` |
| `web` | `ubuntu-latest` | `scripts/ci/test-web.sh` | `(cd web && pnpm install --frozen-lockfile)`, `pnpm --dir web typecheck`, `pnpm --dir web test`, `pnpm --dir web build` |
| `scripts` | `ubuntu-latest` | `scripts/ci/test-scripts.sh` | Shell syntax checks and script tests, including CLI smoke tests |
| `feed` | `ubuntu-latest` | `scripts/ci/test-feed.sh` | Open Tables feed security fixtures against a local loopback fixture server with committed test keys and no live network |
| `daemon` | `ubuntu-latest` | `scripts/ci/test-daemon.sh` | Daemon API/SSE/auth, launch state machine, supervisor timeout/crash/hang cleanup tests with the fake VPX stub |
| `packaging` | `ubuntu-latest` | `scripts/ci/package-loop.sh` | Builds portable tarball and `.deb`, extracts/installs into a temporary prefix, smoke-checks binaries, web bundle, units, notices, and SBOM, and rejects forbidden files |

`ci.yml` must keep all jobs required for merge to `main`; a job may not be marked optional while the test inventory lists its check as required. A local aggregate script `scripts/ci/verify.sh` runs the same required checks in sequence for use before pushing.

### 1.2 `.github/workflows/release.yml`

**Triggers**

- `push` for tags matching `v*`
- `workflow_dispatch` with boolean input `dry_run` defaulting to `true`

**Permissions and concurrency**

- Top-level `permissions: contents: read`.
- The publish job uses job-scoped `permissions: contents: write`.
- The optional container image job, if present and verified, uses job-scoped `permissions: contents: read` and `packages: write`.
- All publishing uses the ephemeral `GITHUB_TOKEN`; no PATs, deploy keys, or signing secrets are stored.
- `concurrency: group: release-${{ github.ref }}`, `cancel-in-progress: false`.

**Tag guard and dry-run contract**

- A `guard` job (through `scripts/ci/release-guard.sh`) validates that any tag push matches `^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$`, that the tag version (without leading `v`) equals the workspace version in `rust/Cargo.toml`, and that the tagged commit is contained in `origin/main` history. Malformed tags, version mismatches, and tags not reachable from `main` fail before build or publish.
- On `workflow_dispatch`, `dry_run` defaults to `true`: all checks and packaging run, artifacts upload as workflow artifacts, and no GitHub Release or container image is published. Setting `dry_run: false` requires the selected ref to be a valid `v*` tag that passes the tag guard.
- On a `v*` tag push, the workflow runs as a real publish after the guard passes.
- Job graph: `guard` -> `verify` (calls `ci.yml` through `workflow_call`) -> `package` -> `publish` when publishing; optional `image` depends on `package` and runs only when a verified Dockerfile and image smoke test exist. A dry run stops after packaging checks and artifact upload.

**Release flow**

1. Run CI checks through `workflow_call`.
2. Build release binaries with `cargo build --locked --release` using the pinned Rust toolchain and lockfile.
3. Run `(cd web && pnpm install --frozen-lockfile)` and build the production web bundle with pinned Node, pnpm, and the lockfile.
4. Run `scripts/ci/build-release.sh` to produce:
   - portable tarball
   - `.deb`
   - `SHA256SUMS`
   - web bundle archive
   - offline notices and SBOM from committed license inventory
5. Run package-loop smoke checks on those exact artifacts.
6. When publishing, create a GitHub Release through the API with `GITHUB_TOKEN`. Release tags with a semver prerelease suffix such as `v0.1.0-alpha.1` are marked prerelease. Upload the artifacts from step 4 to the release.
7. Optional GHCR container image: only if a reviewed Dockerfile and image smoke test exist in the repository. The image job builds, tests, and pushes a pinned tag and records the digest. If no verified image exists, the job is skipped and the release proceeds without it.
8. Dry-run runs stop after packaging checks and upload artifacts to the workflow run without creating a tag, release, or image.

Artifacts never include production feed signing private keys, repository secrets, third-party tables, ROMs, media dumps, caches, or staging directories. Checksums are SHA-256. Production feed signing is an offline maintainer operation outside CI and is not performed by the release workflow.

## 2. Test inventory

Every required check is listed here and invoked by a named workflow job. The local script is the source of truth. Adding a local test target requires updating this table, the local script or test runner, and the workflow invocation in the same change; `scripts/ci/check-test-inventory.sh` enforces parity (FR-8.4).

| ID | Required check | Local source of truth | Workflow job | Required on PR/push |
|---|---|---|---|---|
| TI-01 | Rust formatting (`cargo fmt --manifest-path rust/Cargo.toml --all -- --check`; `rust/Cargo.lock` unchanged check) | `scripts/ci/format-rust.sh` | `rust` | Yes |
| TI-02 | Rust lint (`cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings`) | `scripts/ci/lint-rust.sh` | `rust` | Yes |
| TI-03 | Rust unit and contract tests (`cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --locked`) | `scripts/ci/test-rust.sh` | `rust` | Yes |
| TI-04 | Config schema, precedence, atomic write, snapshot, and recovery tests | `scripts/ci/test-rust.sh` (`plin-config`) | `rust` | Yes |
| TI-05 | Golden VPX argument/INI generation and profile/EDID matching tests | `scripts/ci/test-rust.sh` (`plin-vpx`, `plin-core`) | `rust` | Yes |
| TI-06 | Web typecheck | `scripts/ci/test-web.sh` | `web` | Yes |
| TI-07 | Web component tests | `scripts/ci/test-web.sh` | `web` | Yes |
| TI-08 | Web production build | `scripts/ci/test-web.sh` | `web` | Yes |
| TI-09 | Shell/script tests and CLI smoke tests | `scripts/ci/test-scripts.sh` | `scripts` | Yes |
| TI-10 | Open Tables feed security fixtures (valid signed install plus FR-4.11 rejection cases, local server, test keys, no live network) | `scripts/ci/test-feed.sh` | `feed` | Yes |
| TI-11 | Daemon API/SSE/auth and supervisor state machine tests with fake VPX stub | `scripts/ci/test-daemon.sh` | `daemon` | Yes |
| TI-12 | Packaging loop: tarball and `.deb` build, extract/install in temp prefix, binary/web/unit/notices/SBOM smoke checks, forbidden-file rejection | `scripts/ci/package-loop.sh` | `packaging` | Yes |
| TI-13 | Workflow lint (`actionlint`) | `scripts/ci/lint-workflows.sh` | `workflow-lint` | Yes |
| TI-14 | Documentation relative link check | `scripts/ci/check-docs-links.sh` | `docs` | Yes |
| TI-15 | Test inventory parity (local targets match workflow jobs) | `scripts/ci/check-test-inventory.sh` | `inventory` | Yes |

### Supporting scripts

Scripts under `scripts/ci/` invoked by the workflows outside the TI-01 to TI-15 test targets are registered here; `scripts/ci/check-test-inventory.sh` rejects any direct workflow invocation of an unregistered script and checks these helpers exist and are executable.

| Local script | Used by | Purpose |
|---|---|---|
| `scripts/ci/release-guard.sh` | `release.yml` (`guard`) | Validates tag format, workspace version match, `origin/main` ancestry, and dry-run/publish semantics; emits release workflow outputs |
| `scripts/ci/build-release.sh` | `release.yml` (`package`) | Builds release binaries, web bundle, notices/SBOM inputs, portable tarball, `.deb`, web archive, manifest, and `SHA256SUMS` |
| `scripts/ci/generate-notices.sh` | invoked by `build-release.sh` and local packaging flows | Regenerates deterministic offline notices, SBOM, and license inventory from committed inputs |
| `scripts/ci/rust.sh` | local wrapper for the `rust` CI job scripts | Runs `format-rust.sh`, `lint-rust.sh`, and `test-rust.sh` in sequence |

No required check may depend on live external test services or network access (package/tool setup such as `pnpm install --frozen-lockfile` from the committed lockfile or the checksum-verified actionlint download on cache miss is the only setup network use). Feed tests use `127.0.0.1` fixture endpoints and committed test keys. Packaging tests run offline against committed sources and test fixtures. The `web` job and local web scripts run `pnpm install --frozen-lockfile` in `web/` before TI-06 to TI-08. The `rust` job and local Rust scripts use `--locked` for dependency-resolving commands (build, clippy, test) and check that `rust/Cargo.lock` is unchanged after `cargo fmt`; any lockfile drift fails CI.

## 3. Loop contract

### 3.1 Inner coding loop

1. Implement the smallest coherent change for the current step.
2. Run formatter and linter for touched languages.
3. Run targeted tests for the changed component.
4. Run the relevant local script from `scripts/ci/` and then `scripts/ci/verify.sh` before declaring the step ready for review.
5. Fix failures and repeat until the local checks are green.
6. Record exact commands, exit status, and any skipped check with a reason.

### 3.2 Fresh review loop

1. A fresh reviewer with no prior context reviews the step against `01-requirements.md`, `03-architecture-decision.md`, `04-delivery-plan.md`, and this document.
2. The reviewer checks correctness, security guards, test coverage, docs consistency, and scope claims.
3. The implementer fixes every finding and a new reviewer re-reviews. The reviewer issues a verdict of PASS or CHANGES_REQUIRED with file and line references.
4. Maximum three review cycles per step. If the step is still failing after three cycles, escalate with the unresolved findings, evidence, and proposed decision instead of silently expanding scope.
5. Only a PASS verdict advances to the next sequential step.

### 3.3 Packaging loop

1. Build every planned artifact from the same pinned inputs: binaries, web bundle, portable tarball, `.deb`, checksums, notices, SBOM.
2. Extract or install each artifact into a temporary prefix.
3. Smoke-check binaries, web bundle assets, packaged units, notices, SBOM, and checksums.
4. Reject forbidden files: ROMs or community tables, unlicensed media, nested archives, executables or scripts outside allowlisted entry points, private keys, secrets, caches, and staging data.
5. Fix and rerun until clean. Package-loop results are recorded as evidence and must match what the release workflow builds.

### 3.4 CI parity loop

1. Each local script target in the inventory maps to a workflow job that invokes it.
2. Run `scripts/ci/check-test-inventory.sh` locally and in CI; a mismatch fails the step.
3. Keep toolchain versions, lockfiles, and action pins identical between local documentation and workflows.
4. Enforce lockfile parity in local scripts and CI: `cargo build --locked`, `cargo clippy --locked`, and `cargo test --locked` for dependency-resolving Rust commands; `cargo fmt --manifest-path rust/Cargo.toml --all -- --check` (which does not accept `--locked`) is followed by a check that `rust/Cargo.lock` is unchanged; every web install uses `pnpm install --frozen-lockfile` in `web/`. Lockfile changes require an intentional committed lockfile update; drift fails CI.
5. If a CI-only failure appears, reproduce locally or add the missing local check before changing the workflow.
6. No local-only required test and no workflow-only hidden check.

### 3.5 Evidence recording

Each step records: implementer summary, commands run, test and package-loop results, review verdicts with dates, deferred items, and commit SHA. Evidence stays in the step report, commit messages, and pull request description. Secrets, tokens, production private keys, and sensitive logs never enter the record.

## 4. Open Tables feed curation and signing key custody

### 4.1 Feed boundary

- The feed is opt-in and off by default. No table is downloaded or installed on application start.
- Only original or explicitly licensed ROM-free tables are eligible.
- Community sites such as VPUniverse and VPForums remain manual browser links and manual imports. The feed does not scrape, mirror, proxy, or re-host community-site files or unlicensed metadata/media.
- Automatic installation or update requires explicit user opt-in for automation and a signed entry that declares and evidences an allowed license, automation permission, redistribution permission, ROM-free status, no uncleared third-party assets, and a trusted Ed25519 signature.
- The bundle itself stays content-free; feed entries are installed at runtime into the user's library. `plin-open-tables` never writes `.info`; the VPinFE library manager writes `.info` when importing an activated table.

### 4.2 Curation checklist and required evidence

Each entry must include: `id`, `title`, `authors`, SPDX `license`, `license_url`, `evidence_url`, `source_url`, `download_url`, `sha256`, `size_bytes`, `version`, `rom_free`, `automation_allowed`, `redistribution_allowed`, `third_party_assets_cleared`, `attribution`, and compatibility/runtime fields. Top-level feed fields include `schema`, `feed_id`, `feed_version` (monotonic integer), `generated_at`, `entries`, and `signatures`.

A curator records in `feed/curation/`:

- the license text or written permission and its SPDX identifier;
- evidence of redistribution and automation permission from the author or rights holder;
- source URL and evidence URL reachability and content;
- ROM-free attestation and confirmation of no uncleared third-party assets;
- payload hash and size matches the staged file;
- attribution text and compatibility/runtime metadata;
- allowed payload type (`.vpx` plus text/metadata sidecars only) and no nested archive, executable, script, or symlink;
- reviewer identity, review date, and decision.

Curation is a documented human policy gate. It reduces risk but cannot mechanically prove non-infringement; final legal review remains part of VG-6.

### 4.3 Signing key custody and rotation

- Production public keys are committed under `feed/keys/` and referenced by `key_id`.
- The production Ed25519 private key is kept offline outside the repository. It is never committed, stored in CI secrets, passed to workflow jobs, or placed in artifacts.
- The manifest is signed with Ed25519 over canonical JSON (RFC 8785 JCS with the `signatures` field removed); the signature and `key_id` are embedded in `signatures`.
- CI and tests use only clearly labeled non-production test keys committed under `feed/fixtures/keys/`. Test keys are never trusted for production feed IDs or endpoints.
- Key rotation: add the new public key with a new `key_id` and overlapping validity before signing a feed with it; keep the old public key trusted until the rotation window closes; reject unknown or retired `key_id` values; verify rotation with committed fixtures.
- Rollback protection: `feed_version` must strictly increase per `feed_id` over the locally accepted version; entry `version` must be greater than the installed version for updates; downgrade requires explicit uninstall and reinstall. Reject duplicate IDs and version rollback with no partial install.
- Signing tooling in the repository must not accept or log private key material in CI runs; production signing is an offline maintainer procedure documented in `feed/curation/`.

## 5. Walking skeleton implemented now versus deferred

### 5.1 Implemented in this execution slice

This is the scope contract for steps 2 to 9; step 1 is documentation only. Completion claims require passing tests and recorded CI/review evidence.

- Documentation amendments in `00-problem-statement.md`, `01-requirements.md`, `02-options-research.md`, `03-architecture-decision.md`, `04-delivery-plan.md`, `README.md`, and this document.
- Requirements FR-4.10, FR-4.11, FR-8.4 and acceptance scenario AC-12.
- Public repository bootstrap, Rust workspace, pinned toolchain and lockfiles, config schema/validation/atomic snapshots, base CLI scaffolding, and local `scripts/ci/` source-of-truth runners.
- `vpx109` adapter with golden INI generation, EDID/profile matching, display/session probe, and runtime manifest verification using fixture runtime data.
- `plin-open-tables` feed parsing, Ed25519 verification with committed public and test keys, curation policy guards, local fixture HTTP server tests, staged atomic install with rollback, provenance and attribution records, and CLI/API exposure. It never writes `.info`.
- `plind` daemon with loopback HTTP/JSON, SSE, Unix socket, launch state machine and watchdog against a fake VPX stub, CLI commands, and diagnostics export.
- Svelte/TypeScript setup and control UI with setup, feed opt-in/browse/install, diagnostics, and controller navigation; production build.
- Packaging scripts for the portable tarball, `.deb`, `SHA256SUMS`, web bundle, offline notices, and SBOM, plus package-loop smoke checks.
- GitHub Actions `ci.yml` and `release.yml`, test inventory parity, actionlint, docs link check, and dry-run release path.
- After main is green, tag `v0.1.0-alpha.1` exercises the release workflow and publishes a prerelease with the built artifacts.

### 5.2 Deferred beyond this slice

- Real VPX 10.9 source build, glibc 2.35 portability, plugin load verification, and real runtime ELF/SBOM gate (VG-1).
- Real VPinFE 3.0.0 vendor build with pinned Chromium, bridge and patch validation, and VG-3 navigation/memory/fps gates.
- Real Flatpak, OSTree, and AppImage production builds and clean-host install verification (VG-4). This slice packages only the portable tarball, `.deb`, web bundle, checksums, notices, and SBOM.
- Kiosk session, display/focus, Steam Deck, hardware, input/audio, and Definition of Done validation gates (VG-2, VG-5, VG-7, hardware matrix).
- VG-6 final legal audit, counsel sign-off, naming clearance, and publication of production curated feed entries under offline signing and curation sign-off.

The walking skeleton uses fixtures and fake stubs. It does not claim real engine, frontend, package-channel, hardware, or legal validation, and it does not close Phase 0 or RG-0.

## 6. Push and release checklist for the final step

- [ ] Steps 1 to 8 passed fresh review with recorded evidence; no unresolved P0/P1 findings. Step 9 runs the same fresh-review loop on the recorded push and release evidence after this checklist, and any findings are fixed and re-reviewed before the cycle closes.
- [ ] `git status` is clean; only intended source, tests, docs, and fixtures are staged; no build outputs, caches, secrets, production private keys, ROMs, community tables, or unlicensed media.
- [ ] `scripts/ci/verify.sh` passes locally on `main`.
- [ ] Lockfile enforcement holds: `cargo build --locked`/`cargo clippy --locked`/`cargo test --locked` and `cd web && pnpm install --frozen-lockfile` are used by local scripts and CI, and `rust/Cargo.lock` and `web/pnpm-lock.yaml` are unchanged after all checks.
- [ ] GitHub Actions `ci.yml` is green on the pushed `main` commit; all inventory jobs ran and passed.
- [ ] `workflow_dispatch` run of `release.yml` with default `dry_run: true` produces expected workflow artifacts, checksums, notices, and SBOM without creating a release or pushing an image.
- [ ] Optional container image job is skipped unless a reviewed Dockerfile and image smoke test exist; if skipped, the reason is recorded.
- [ ] Tag `v0.1.0-alpha.1` is created on the green `main` commit and pushed; the tag guard passes.
- [ ] Release workflow publishes a prerelease containing the portable tarball, `.deb`, `SHA256SUMS`, web bundle, notices, and SBOM; assets and checksums are verified from the GitHub Release.
- [ ] Permissions are limited to `GITHUB_TOKEN` with job-scoped `contents: write` (and `packages: write` only for a verified image job); no PATs or repository secrets exist.
- [ ] Remote is the public repository `https://github.com/gnuton/Plin.git`; no force push; final report records commit SHA, workflow run links, artifact hashes, dry-run and publish evidence, and deferred items.
