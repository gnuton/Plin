# Delivery Plan

- **Status:** Draft execution plan tied to [03-architecture-decision.md](03-architecture-decision.md)
- **Date:** 2026-12-18
- **Product:** Plin (working name), Linux virtual pinball bundle
- **Basis:** [00-problem-statement.md](00-problem-statement.md), [01-requirements.md](01-requirements.md), [research notes](research/)
- **CI/CD and verification:** [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md)
- **Repository:** `https://github.com/gnuton/Plin.git` (public)

Estimates are planning ranges, not commitments. Decisions and facts inherit citations from the architecture document.

## 1. Delivery strategy

Aggregate risk drives the critical path: VPX 10.9 glibc portability (VG-1), multi-display/focus behavior (VG-2), VPinFE integration boundary (VG-3), and packaging permissions (VG-4). Phase 0 retires those unknowns with hands-on spikes before feature build. The first public release covers all **M** requirements in `01-requirements.md`; no M requirement is deferred. **S** and **C** requirements split between first release where low-risk and Phase 4 where they depend on upstream/legal milestones.

Delivery principles:

- One canonical runtime artifact per release, built once and consumed by all channels.
- Pin upstream versions (VPX commit, VPinFE tag, Chromium, vpxtool, Flatpak runtime, toolchains) and record provenance in lock files; Rust, Node, and pnpm versions are pinned in repo files.
- Automate requirement acceptance tests (AC-1 to AC-12) on reference hardware; virtual fixtures cover logic and regressions.
- Keep the distribution content-free and free/non-commercial until legal audit; the opt-in curated Open Tables feed is the only automated content path and serves only original or explicitly licensed ROM-free tables. Legal and naming work runs from Phase 0.
- Treat every architecture validation gate as a go/no-go with a written decision record.
- Local scripts under `scripts/ci/` are the test source of truth, and GitHub Actions runs every local test target through the test inventory contract (FR-8.4).

## Current execution slice: tested walking skeleton

Execution for this cycle is a scoped walking skeleton that exercises the architecture and delivery contracts with local fixtures and fake process stubs. It is a slice of Phase 0/1 work, not Phase 0 closure and not the full RG-1 gate. It runs as nine sequential steps; each step uses the loop policy below and must pass a fresh review before the next step starts:

1. **Documentation amendment:** align 00 to 05 and README with the feed, CI/CD, loop policy, and walking-skeleton scope.
2. **Repository bootstrap and config core:** initialize the public repo with remote `https://github.com/gnuton/Plin.git`, Rust workspace, config schema/validation/atomic snapshots, base CLI scaffolding, and local test runner.
3. **VPX adapter, display probe, and runtime manifest:** `vpx109` adapter and golden INI generation, EDID/profile matching, display/session probe, runtime manifest verification, and fixture runtime.
4. **Open Tables feed:** `plin-open-tables` manifest/schema, Ed25519 verification, curation guards, local fixture server, staged atomic install, provenance, CLI/API exposure, and AC-12 security fixtures.
5. **Daemon, API, CLI, and supervisor:** `plind` loopback HTTP/JSON + SSE and Unix socket, launch state machine/watchdog with fake VPX stub, CLI commands, and diagnostics export.
6. **Svelte control UI:** Svelte/TypeScript setup/control UI with setup, feed opt-in/browse/install, diagnostics, and controller navigation; production build.
7. **Packaging and release scripts:** portable tarball and `.deb` assembly, web bundle inclusion, checksums, notices/SBOM from committed inventory, package-loop smoke checks, and release dry-run script.
8. **GitHub Actions and final verification:** `ci.yml` and `release.yml`, test inventory parity, actionlint, docs link check, and full local and CI test run.
9. **Final audit, push, and tag publish:** review evidence audit, secret/private-key/forbidden-file scan, push green `main`, exercise release dry-run, create tag `v0.1.0-alpha.1`, and verify the published prerelease artifacts.

Each step loop is: implement -> format/lint/tests -> fix -> fresh review -> fix and re-review until PASS. Review evidence records commands, results, review verdict, and deferred items.

### Loop policy

- **Inner loop:** implement the smallest coherent change; run format, lint, targeted tests, then the relevant full local test script; fix until green. Record exact commands and exit status.
- **Review loop:** a fresh reviewer with no prior step context checks the change against the docs, requirements, and security policy. The implementer fixes every finding and a new reviewer re-reviews until PASS. Limit three review cycles per step; if still failing, escalate with the unresolved finding and evidence.
- **Packaging loop:** build all planned artifacts, extract or install them into a temporary prefix, smoke-check binaries, web bundle, units, notices, and SBOM, and reject forbidden files (ROMs or community tables, unlicensed media, nested archives, secrets, production private keys, caches). Repeat until the package surface is clean.
- **CI parity loop:** the local script is the source of truth; each workflow job invokes it; `scripts/ci/check-test-inventory.sh` verifies every local test target appears in CI. Fix divergence before a step passes; no local-only required tests.

### Deferred from this slice

The walking skeleton does not claim Phase 0 or RG-1 closure. Deferred until real Phase 0/1 work:

- Real VPX 10.9 source build and glibc 2.35 portability gate (VG-1), real runtime binaries/plugins, and real ELF/SBOM verification.
- Real VPinFE 3.0.0 vendor build with pinned Chromium, bridge and patch validation, and VG-3 navigation/memory/fps gates.
- Real Flatpak, OSTree, and AppImage production builds and clean-host install verification (VG-4); the walking skeleton packages only the portable tarball, `.deb`, web bundle, checksums, notices, and SBOM.
- Kiosk, display/focus, hardware, Steam Deck, input/audio, and Definition of Done validation gates (VG-2, VG-5, VG-7, and hardware matrix).
- VG-6 final legal audit, counsel sign-off, naming clearance, and published production feed entries with production offline signing and curation sign-off.

### Release and publish plan (walking skeleton)

After `main` is green with all required checks:

1. Verify local and GitHub Actions CI, test inventory parity, actionlint, docs link check, and packaging loop artifacts.
2. Exercise `.github/workflows/release.yml` with `workflow_dispatch` and default `dry_run: true`; confirm artifacts and checksums are produced without publishing.
3. Create tag `v0.1.0-alpha.1` on the green `main` commit and push it. The release workflow tag guard accepts `v*` semver tags whose commit is in `main` history.
4. Publish a GitHub Release marked prerelease for alpha tags containing: portable tarball, `.deb`, `SHA256SUMS`, web bundle, offline notices, and SBOM. A GHCR container image is optional and included only if a reviewed, tested Dockerfile and image smoke test exist; otherwise the image job is skipped.
5. Use only `GITHUB_TOKEN` with job-scoped permissions (`contents: write`, plus `packages: write` only for the optional image job). No PATs, repository secrets, or production signing private keys are used in CI.
6. Verify the release assets and checksums from the published GitHub Release and record the dry-run and publish evidence.

## 2. Phase overview

| Phase | Objective | Elapsed shape | Primary requirements | Exit gate |
|---|---|---|---|---|
| **0 Validation** | Retire architecture unknowns, freeze versions, secure hardware and legal position | 4 weeks, parallel spikes | Validates FR-1.2, FR-2.2, FR-5.1, FR-6.6, NFR-1.4, NFR-2.1/2.2, NFR-3.1/3.2, NFR-4.1/4.2, NFR-6.1/6.3 | RG-0: VG-1 to VG-7 pass or approved amendment |
| **1 Walking skeleton** | End-to-end launch of one table on Deck and desktop with pinned runtime, config, supervisor, frontend integration, Open Tables feed fixture path, CI/release scripts, Flatpak prototype | 5–7 weeks | FR-1.1–1.5, FR-2.2/2.4, FR-3.1/3.2/3.4, FR-4.1–4.3, FR-4.10–4.11, FR-5.1–5.3, FR-6.1/6.2/6.4, FR-8.1–8.4, FR-9.1/9.2, NFR-1.2/1.4, NFR-2.1/2.2, NFR-3.1/3.2/3.4, NFR-6.1 | RG-1: AC-1 dry run passes, AC-12 feed fixtures pass, runtime/ELF/SBOM gates pass, CI test inventory and package-loop checks pass |
| **2 MLR beta** | Complete MLR feature set across Deck, desktop, and cabinet; setup wizard, multi-display, kiosk, updates, diagnostics, docs | 10–14 weeks | All remaining M requirements plus S items FR-1.6, FR-1.7, FR-3.7, FR-3.8, FR-6.7, NFR-1.6, NFR-2.5, NFR-3.5, NFR-3.6, NFR-4.5, NFR-5.4, NFR-5.5, NFR-6.5 | RG-2: AC-1 to AC-12 dry runs pass, performance budgets met |
| **3 Hardening and 1.0** | Release candidates, full matrix validation, legal audit, signed artifacts, publication | 4–5 weeks | AC-1 to AC-12 on reference matrix; NFR-6.2, NFR-6.3, NFR-6.4; all M sign-off | RG-3: public 1.0 release |
| **4 Follow-ups** | Version pinning, compatibility adapters, full cabinet I/O, validation, Flathub, optional commercial path | Continuous | FR-1.8(C), FR-3.9(C), FR-4.7(S), FR-4.9(C), FR-5.5(S), FR-5.7(C), FR-6.8(C), FR-7.3(S), FR-9.5(S), theme ecosystem | Per-release RG-4 |

### 2.1 Requirements traceability

| Requirement group | Phase 0 validation | Phase 1 | Phase 2 | Phase 3 / Phase 4 |
|---|---|---|---|---|
| FR-1 installation | Stress FR-1.2 on Deck | FR-1.1–1.5 | FR-1.6(S), FR-1.7(S) | Phase 4: FR-1.8(C) |
| FR-2 setup/detection | Detection probes in VG-2/VG-7 | FR-2.2, FR-2.4 | FR-2.1, FR-2.3, FR-2.5(S) | Phase 3 verification |
| FR-3 frontend | VG-3 navigation/memory | FR-3.1, FR-3.2, FR-3.4 | FR-3.3, FR-3.5, FR-3.6, FR-3.7(S), FR-3.8(S) | Phase 4: FR-3.9(C), theme expansion |
| FR-4 library | Fixture `.info` concurrency in VG-5; feed curation policy and key custody in VG-6 | FR-4.1–4.3, FR-4.10, FR-4.11 | FR-4.4–4.6, FR-4.8 | AC-11 restore/migration; feed license/evidence audit; Phase 4: FR-4.7(S), FR-4.9(C) |
| FR-5 runtime/launch | VG-1, VG-2, VG-5 | FR-5.1–5.3 | FR-5.4, FR-5.6 | AC-1/AC-2 Gaming Mode launch; Phase 4: FR-5.5(S), FR-5.7(C) |
| FR-6 displays | VG-2 full tier probe | FR-6.1, FR-6.2, FR-6.4 | FR-6.3, FR-6.5, FR-6.6, FR-6.7(S) | Phase 4: FR-6.8(C) |
| FR-7 input/audio/cabinet | VG-7 Deck/input/audio/DOF | No FR-7 primary requirement; controller-first navigation baseline under FR-3.1 | FR-7.1, FR-7.2, FR-7.4, FR-7.5; opt-in Tier 2 baseline for Pinscape-class input udev/HID and DOF enable/all-off safety | Phase 4: FR-7.3(S) full raw mapping and tier promotion |
| FR-8 config/CLI | VG-5 config precedence/atomic | FR-8.1–8.4 core CLI and test-inventory contract | All FR-8.3 subcommands implement and contract-test backup, restore, repair, rollback, runtime verify, host-plan, steam-shortcut, and profile apply; CI parity maintained | Phase 3 contract regression |
| FR-9 diagnostics/update | VG-5 crash/cleanup | FR-9.1, FR-9.2 | FR-9.3, FR-9.4 | Phase 4: FR-9.5(S) |
| Open Tables feed and CI contract | VG-6 curation policy and key custody; local script conventions | FR-4.10, FR-4.11, FR-8.4, AC-12 fixture security tests, test inventory, package-loop smoke | Opt-in feed UI/automation, evidence-backed curated entries, full CI matrix | Feed license/evidence audit, signature/key-rotation/rollback drill, actionlint gate; Phase 4 expanded curation and author submission workflow |
| NFR-1 performance | VG-4 frame delta | NFR-1.2, NFR-1.4 | NFR-1.1, NFR-1.3, NFR-1.5, NFR-1.6(S) | Phase 3 measurement campaign |
| NFR-2 reliability | VG-5 crash/corruption | NFR-2.1, NFR-2.2 | NFR-2.3, NFR-2.4, NFR-2.5(S) | Phase 3 soak/power-loss tests |
| NFR-3 security | VG-4, VG-7 permissions | NFR-3.1, NFR-3.2, NFR-3.4 | NFR-3.3, NFR-3.5(S), NFR-3.6(S) | Phase 3 redaction/security audit |
| NFR-4 compatibility | VG-1 glibc, VG-2 displays, VG-4 sandbox | Ubuntu/Debian/Deck smoke | NFR-4.1–4.5 | Phase 3 matrix sign-off |
| NFR-5 usability | VG-3 controller nav baseline | Basic CLI/UI readability | NFR-5.1–5.5 | Phase 3 accessibility/contrast audit; Phase 4 localization |
| NFR-6 maintainability/legal | VG-1 reproducibility, VG-6 legal | NFR-6.1, NFR-6.2 CI | NFR-6.3, NFR-6.4, NFR-6.5(S) | Phase 3 final audit/sign-off |
| AC-1 to AC-12 | AC-1 dry-run plan; AC-5/6/7/11 fixtures; AC-12 feed fixture plan | AC-1 dry run; AC-5/6/7 integration tests; AC-11 snapshot fixture; AC-12 feed fixture security tests | AC-1 to AC-12 dry runs on hardware and fixtures (AC-10 checklist audit) | Phase 3: AC-1 to AC-12 signed, AC-10 final legal audit |

## 3. Phase 0: validation spikes

**Objectives:** prove the runtime can be built and shipped on target glibc, prove display/focus on reference X11 and KWin Wayland, prove VPinFE can be pinned behind Plin ownership, prove Flatpak/native packaging works, establish legal and naming position, acquire hardware.

Pass criteria and failure decisions below mirror [03-architecture-decision.md](03-architecture-decision.md) §12, which is canonical if wording ever diverges.

| Gate | Spike deliverable | Pass criteria | Failure decision |
|---|---|---|---|
| **VG-1** Runtime build | `runtime/Containerfile`, `runtime/versions.lock`, ELF report, SBOM draft, reproducibility hash, `-Ini`/`-TableIni` behavior note | Max `GLIBC` <=2.35, no unresolved `GLIBCXX`; runs on Deck SteamOS, Ubuntu 24.04, Debian 13; all required plugins load; built from pinned 10.9 source; test table launches; `-Ini`/`-TableIni` semantics documented | Verify Steam Linux Runtime/glibc floor, then evaluate glibc 2.31 baseline; hold release until buildable; no fork binaries |
| **VG-2** Display/focus | Display harness: X11 3-screen and Deck Desktop Mode Plasma X11, KWin Wayland 2/3-screen, Deck Gaming Mode and Desktop Mode; test patterns, generated INI/rules, focus timing log | X11 and KWin Wayland (2/3-screen) pass role assignment, reboot persistence, hotplug fallback, focus return <=5 s, frame pacing, 100% scale; Gaming Mode single-display limitation is detected | KWin multi-display becomes Tier 2; amend AC-3/FR-6.6 and architecture before Phase 1; X11 remains Tier 1 multi-display |
| **VG-3** VPinFE integration | Pinned VPinFE 3.0.0 full build, `plin-bridge` prototype, patch list, launch-to-stub test, 1000-table synthetic library, memory/fps capture | External launcher works; no VPinFE VPX/compositor/admin writes after patch; controller navigation and 60 fps target; idle memory <=500 MB with daemon | Timeboxed (2 weeks) ES-DE+VPX Manager or VPinFE headless fallback decision recorded before Phase 1 |
| **VG-4** Packaging/sandbox | Flatpak manifest prototype; native `deb` + host helper skeleton on Debian/Arch X11 cabinet; network-disabled launch and offline install probe | Launch with GPU/audio/input in Flatpak; portal table folder; network-disabled launch works; non-Steam Gaming Mode shortcut; frame delta <=3%; linter clean; helper install/remove idempotent | Fix manifest/package; restrict cabinet I/O to native channel |
| **VG-5** Config/launch contract | Golden INI tests, `.info` concurrency 20-cycle test, truncated config recovery test, kill/hang cleanup test | Last-valid snapshot recovery; `.info` sections preserved; crash return <=5 s; no stray windows or processes | Adjust patch series/ownership before Phase 2 |
| **VG-6** Legal/name/content | Counsel checklist memo, provider permission requests (VPS DB, VPinMediaDB), Open Tables curation policy/evidence checklist and key-custody procedure, theme/demo content license, preliminary trademark search | Written free/non-commercial distribution position; GPL/notice/SBOM plan; feed policy requires evidence-backed entries and no production private key in repo or CI; provider status (permitted or disabled); theme/demo licensed; no blocking mark | Disable blocked providers/components; block public beta; block feed publication until curation evidence and counsel clearance exist; pick fallback codename |
| **VG-7** Input/audio/Deck | Controller and suspend/resume script, audio split test, Pinscape Pico/KL25Z spot check, DOF all-off test | Deck controls work with no config; suspend/resume safe; two PipeWire sinks route correctly; Pinscape basic input verified or moved to Tier 2; DOF all-off works on kill | Narrow Tier 1, move failing hardware to Tier 2/3 with detection |

**Phase 0 also delivers:** reference hardware list with owners and dates; verification that the 00/01 alignment edits in architecture §14 are present, plus any further amendments approved after the gates; updated architecture record with measured glibc/SteamOS/KWin versions; go/no-go memo for each gate.

**Phase 0 exit (RG-0):** all seven gates pass or a written amendment to architecture/requirements is approved before any Phase 1 build work. Versions frozen: VPX commit, VPinFE tag, Chromium build, vpxtool version, Flatpak runtime branch, base container digest.

## 4. Phase 1: walking skeleton

**Objectives:** build the thin end-to-end path from frontend selection to supervised VPX launch and clean return, on Steam Deck and a desktop, with the pinned runtime and canonical config authority.

**Deliverables:**

- Runtime pipeline: pinned build container, `runtime/` build and patch scripts, runtime manifest and signature format, runtime extraction/verification, `vpxtool` wrapper; ELF/GLIBC check and SBOM generation in CI.
- Rust workspace: `plin-config` (TOML schema, JSON Schema generation, precedence, atomic writes, snapshots/migrations), `plin-vpx` (`vpx109` adapter, golden INI generation, capability manifest), `plin-open-tables` (signed feed manifest/schema, Ed25519 verification, curation guards, guarded staged download/install, provenance, never writes `.info`), `plin-core` (table resolution from `.info`, profile matching, diagnostics redaction), `plin-runtime` (install/verify/rollback), `plin-display` (session probe, EDID fingerprints, X11 placement, test pattern), `plind` (API, SSE, single-instance lock, launch state machine, watchdog, logging, feed job runner), `plin-cli` (`detect`, `validate-config`, `launch`, `diagnostics export`, `profile apply`, `runtime verify`, `feed` commands).
- Open Tables feed: `feed/` schema, public key ring, curation policy/checklist, and committed test keys/fixtures; guarded HTTPS download with host/IP/redirect/payload checks (FR-4.11), local fixture server tests with no live network, version rollback and duplicate ID rejection, staged atomic activation with rollback, provenance and attribution records, CLI/API/UI exposure; VPinFE imports staged tables and writes `.info`.
- VPinFE downstream baseline `3.0.0-plin.1`: upstream pin, patch series, `plin-bridge` extension, Plin theme skeleton, external launcher wiring, Manager write-pause, VPinFE VPX/compositor writer disabled.
- Packaging: Flatpak prototype manifest and signed local OSTree repo; `plin steamos add-to-steam` prototype; AppImage build skeleton; native `deb` skeleton; portable tarball; release assembly script with checksums, notices/SBOM, and package-loop smoke tests; offline tarball format.
- Diagnostics: structured JSON logs with rotation, redacted export archive (versions, display/audio/input summary, effective config, recent logs), basic repair hook.
- Tests/CI: unit and contract tests, fake `VPinballX_BGFX` stub, feed security fixtures, X11 virtual-cab rig, runtime smoke test, Flatpak build and linter; local scripts under `scripts/ci/` as source of truth, GitHub Actions `ci.yml`/`release.yml`, test inventory parity (FR-8.4), actionlint, docs link check, package-loop smoke tests.

**Exit criteria (RG-1):** AC-1 dry run on Deck (Gaming Mode shortcut, Desktop Mode install) and desktop (X11) with a Plin-licensed ROM-free test table; AC-12 fixture feed moves through valid signed install and rejection cases; VG-1 ELF gate enforced in CI; test inventory, actionlint, docs link check, and package-loop smoke tests green; release dry-run produces expected artifacts; launch overhead <3 s; crash cleanup test passes; no forbidden Flatpak permissions; `docs/` install draft for all targets.

## 5. Phase 2: MLR feature complete (beta)

**Objectives:** deliver the complete MLR loop across all three profiles and all M requirements, with a beta-quality setup/control UI, display/hardware configuration, cabinet kiosk, safe updates, and complete documentation.

**Deliverables by area:**

- **Setup/control UI (web):** controller-first first-run wizard (Gamepad API, focus states, on-screen controls), detection of GPU/driver/display server/displays/audio/input, suggested profile per target with override, visual display map with identify/test-pattern/rotation preview, audio route test and volume, controller mapping/test, library folder selection via portal, Open Tables feed opt-in browser/validate/install/update with attribution and provenance display, host-helper status, diagnostics viewer/export, repair, update/rollback, per-table overrides editor with reset-to-inherited.
- **Display:** profile matching by EDID set, missing-display warning and fallback, hotplug reapply, KWin Wayland rules + frame-pacing env, Hyprland/Sway rule generation, X11 cabinet 3-display profile, test card/rotation flow, focus lease and restore on all Tier 1 sessions, display-limitation detection (Gaming Mode multi-display, GNOME multi-display, mixed DPI).
- **Frontend/library:** Plin default theme and low-end variant, filters/sorts/favorites/recent/play count/health state, attract mode, loading/launch feedback, controller mapping visible in settings; VPinFE Manager integration for scanning, dependency health, stable table IDs/`.info` manifest, metadata/media import with provider terms enforced, removal vs delete confirmation, library backups; Plin config backup/restore orchestration; whole-machine export manifest.
- **Launch/runtime:** per-table display/input/audio/compat overrides, inheritance reset, runtime health checks, repair action, vpxtool preflight (ROM name/script), crash/hang recovery, diagnostics redaction, log rotation, last-known-good config restoration after repeated failures.
- **CLI parity:** all FR-8.3 subcommands implemented and contract-tested: `detect`, `validate-config`, `launch`, `diagnostics export`, `profile apply`, `runtime verify`, `backup`, `restore`, `repair`, `rollback`, `host-plan`, and `steam-shortcut`.
- **Input/audio/cabinet:** PipeWire sink selection and routing, split playfield/backglass output, per-profile/table volume, controller profiles (Deck/Steam Input template, gamepads, keyboard encoders), cabinet package (`deb`/`rpm`/Arch), `plin-host-helper` allowlisted actions, udev rule templates (VID/PID `uaccess`, systemd 258 syntax), X11 kiosk session/autologin/systemd user units, input lockout, clean shutdown hook and power-loss recovery, offline install bundle. Also ship the opt-in Tier 2 baseline: host-helper udev rules for enabled Pinscape-class hardware, Pinscape basic HID/gamepad input path, DOF enable/disable and all-off safety, and diagnostics. Full raw input mapping, illumination mapping, and tier promotion remain Phase 4.
- **Deck:** Gaming Mode non-Steam shortcut flow, Desktop Mode Plasma X11 multi-display profile (Tier 1), KWin dual-display profile only if VG-2 passes, docked single-display profile, suspend/resume test and resume-safe config writes.
- **Updates/security:** signed runtime manifest, staged runtime activation, previous runtime/config snapshots, release notes display, offline update path, one-action rollback; Open Tables feed opt-in automation controls, curated entry evidence review, key rotation and rollback tests; API token/auth/Origin checks, input/theme/path sanitization, archive traversal guards, secrets/path redaction tests, Flatpak permission rationale, threat model.
- **Legal/docs:** complete SBOM and NOTICE generation, source archive and patch publication process, content policy in app/docs, feed curation evidence records for published entries, naming clearance completion, install/first-run/import/display/backup/diagnostics/uninstall docs per profile, known limitations/support matrix.

**Exit criteria (RG-2):** all M requirements implemented and traced; AC-1 to AC-12 dry runs pass on reference hardware except AC-10 final signature pending Phase 3; performance budgets measured within thresholds; `flatpak-builder-lint` clean; native package install/uninstall clean; no open P0/P1 security defects; provider/content/feed guardrails verified by audit script.

## 6. Phase 3: hardening and 1.0 release

**Objectives:** prove release quality on reference hardware, complete legal audit, sign and publish artifacts, and establish maintenance process.

**Deliverables:**

- Release candidate artifacts: signed Flatpak OSTree repo and offline bundle, portable tarball/AppImage, native `deb`/`rpm`/Arch packages, runtime archive + manifest, source archives/patches, SBOM, NOTICE/licenses.
- Validation campaign: full AC-1 to AC-12 scripted runs on reference matrix; soak tests (1000-table library, repeated launch/crash, 24 h idle, hotplug cycles, suspend/resume loops); config corruption/fuzz; redaction review; signature tamper tests; feed tamper/deny/key-rotation/rollback drill; update/rollback drill; clean-host network-disabled offline install and play; backup/migration across different display layouts.
- Performance verification: navigation fps, startup <=5 s, idle RAM <=500 MB, launch overhead <3 s, frame delta <=3%, 1000-table scan non-blocking.
- Legal/release audit (AC-10): content-free artifact scan, feed license/evidence and signature audit, license/SBOM completeness, source offer links, libwinevbs/B2S/old-MAME file-level review memo, naming/trademark sign-off, no Valve/VPX logos or endorsements.
- Release documentation: release notes, known issues, support matrix, troubleshooting/runbooks, repair/rollback instructions, CONTRIBUTING/test rig docs, maintenance and security response policy.

**Exit criteria (RG-3):** all release gates pass; 1.0 published free/non-commercial from self-hosted channels; rollback and offline reinstall verified from published artifacts; maintenance test plan active for SteamOS updates.

## 7. Phase 4: post-1.0 follow-ups

| Item | Requirements | Entry condition |
|---|---|---|
| VPX 10.9 stable migration, 10.8.0 adapter, per-table/collection runtime pinning, compatibility recommendations | FR-5.5(S), FR-5.7(C) | Upstream stable or validated table demand; adapter contract tests |
| ROM validation explanations, collections, refresh/VRR per role | FR-4.7(S), FR-4.9(C), FR-6.8(C) | vpxtool/PinMAME data sufficient; no copyrighted data bundled |
| Expanded Open Tables curation and author submission workflow | FR-4.10, FR-4.11 (catalog growth and tooling beyond first curated set) | Curation policy proven in release; evidence workflow stable |
| Full cabinet I/O mapping, plunger/nudge/illumination, DOF/PUP/real-DMD tier promotion | FR-7.3(S) and wider theme ecosystem beyond the FR-3.7 baseline | Hardware lab validation and plugin maturity |
| Flathub listing | FR-1.8(C) | Manifest/permission approval, signed build reproducibility |
| OLED/plasma burn-in screensaver and idle power policy | FR-3.9(C) | OLED/plasma hardware validation and power-policy design review |
| In-app bug reporting with opt-in telemetry/diagnostics attachment | FR-9.5(S) | Privacy policy, explicit opt-in, redaction review |
| Steam store evaluation, commercial/licensing path | G7, NFR-6.3 | Counsel clearance of old-MAME files, Steamworks/GPL compatibility, Valve acceptance |
| Distrobox recipe, prebuilt cabinet image/appliance option, HDR/VRR tuning, additional accessibility and localization expansion beyond NFR-5.4/NFR-5.5 | C/S (packaging follow-ups and refinements) | Separate design review and test matrix |

## 8. Workstreams

| Workstream | Phase 0 | Phase 1 | Phase 2 | Phase 3 | Phase 4 |
|---|---|---|---|---|---|
| **Runtime/build** | VG-1 build, baseline, ELF/SBOM, provenance, patch policy | Runtime pipeline, manifest/signing, vpxtool wrapper, plugins smoke | Runtime update/rollback keys, health checks, patch updates, version adapter tests | Reproducible rebuild, ELF/SBOM audit, runtime archive sign-off | 10.9 stable/10.8 adapter, per-table pinning |
| **Frontend/theme** | VG-3 VPinFE pin, patch boundary, bridge prototype, memory/fps baseline | Fork baseline, external launcher, theme skeleton, Manager write pause | Plin default/low-end themes, filters/attract/settings, library workflow, controller UX | Theme accessibility/contrast audit, localization-ready strings | Theme ecosystem, additional launcher entries |
| **Plin backend/UI** | VG-5 config/launch, API/auth sketch, display helper proofs | Rust crates, daemon/supervisor, CLI, basic API, diagnostics export, X11 display | Svelte UI/wizard, profiles, overrides, KWin/Hyprland rules, update/repair, backup/restore, security hardening | AC harness fixes, perf tuning, fuzz/security review | Optional telemetry opt-in, collections, accessibility |
| **Packaging/host helper** | VG-4 Flatpak/native prototypes, permissions, OSTree repo, helper skeleton | Flatpak build, shortcut helper, offline format, `deb` skeleton, release scripts/checksums/SBOM, package-loop smoke | Native packages, kiosk units, udev helper, `rpm`/Arch, offline bundles, uninstall, SteamOS docs | Signed channels, rollback drill, lint/reproducibility, release publishing | Flathub, Distrobox recipe, optional appliance image |
| **Open Tables feed** | Curation policy, evidence checklist, key-custody design (no production private key in repo or CI) | `plin-open-tables`, signed fixture feed, FR-4.11 guards, staged atomic install, provenance, CLI/API exposure, AC-12 fixture tests | Opt-in UI automation controls, evidence-backed curated entries | Feed license/evidence audit, signature/key-rotation and rollback drill | Expanded curation and author submission workflow |
| **CI/CD and release** | Repo bootstrap, local script conventions, workflow skeleton | GitHub Actions `ci.yml`/`release.yml`, test inventory FR-8.4, actionlint, docs link check, package-loop smoke, dry-run release | Full test matrix jobs, SBOM/notice automation, artifact provenance | Tag release, prerelease publish, checksum/signature verification, offline install checks | Maintenance release automation |
| **QA/hardware** | VG-2 display/focus, VG-7 input/audio, acquire reference rigs, virtual-cab design | Unit/contract CI, fake VPX, feed fixture server, X11 virtual-cab rig, AC-1 dry run, AC-12 fixture tests | AC-2 to AC-12 dry runs, hardware matrix, hotplug/suspend/offline/rollback/migration, perf suite | Full matrix campaign, soak, AC-10 final legal audit, release gates | Hardware tier promotions, ongoing regression |
| **Legal/docs** | VG-6 counsel memo, provider permission requests, theme/demo license, trademark search | License inventory/NOTICE skeleton, content-free policy, install draft docs | Full SBOM, source/patch publishing, naming clearance, all profile docs, threat model, support matrix | Final audit, release notes, runbooks, public docs | Steam/commercial review, privacy policy for telemetry, Flathub docs |

## 9. Repository layout proposal

```text
plin/
├─ docs/                     # 00-05, ADRs, runbooks, support matrix (later), research/
├─ rust-toolchain.toml       # Pinned Rust toolchain (repo root)
├─ rust/                     # Cargo workspace, Cargo.lock committed
│  └─ crates/
│     ├─ plin-config/        # schema, TOML + JSON Schema, precedence, snapshots, migrations
│     ├─ plin-vpx/           # vpx109 adapter, capability manifest, golden INI emission
│     ├─ plin-open-tables/   # feed manifest/schema, Ed25519 verify, curation guards, staged install, provenance
│     ├─ plin-display/       # session/EDID probe, X11/KWin/Hyprland/Sway rules, focus
│     ├─ plin-runtime/       # runtime manifests, verify/install/stage/rollback, vpxtool wrapper
│     ├─ plin-core/          # domain types, profile matching, jobs, redaction, diagnostics
│     ├─ plind/              # daemon, HTTP/SSE API, launch supervisor state machine
│     ├─ plin-cli/           # plin binary
│     ├─ plin-host-helper/   # allowlisted privilege actions
│     └─ plin-testkit/       # fixture and fake-process utilities
├─ web/                      # Svelte/TS setup and control UI, lockfile, typecheck/component tests
├─ feed/
│  ├─ schema/                # JSON Schema for signed Open Tables manifest
│  ├─ keys/                  # committed production public keys only (public key ring)
│  ├─ curation/              # policy, checklist, evidence records, reviewer sign-off templates
│  └─ fixtures/              # committed non-production test keys and valid/tampered/denied feed fixtures
├─ frontend/
│  ├─ vpinfe/                # upstream pin manifest, patch series, build recipe
│  ├─ plin-bridge/           # VPinFE extension (launch/window/write-pause bridge)
│  └─ theme-plin/            # original default and low-end theme assets + licenses
├─ runtime/
│  ├─ Containerfile          # pinned Ubuntu 22.04/glibc 2.35 build baseline
│  ├─ versions.lock          # VPX commit, deps, patch hashes, toolchain versions
│  ├─ patches/               # minimal patch series with upstream issue links
│  └─ scripts/               # build, ELF/GLIBC audit, SBOM, runtime packaging
├─ packaging/
│  ├─ flatpak/               # manifest, modules, permission rationale, OSTree config
│  ├─ appimage/
│  ├─ native/                # deb/rpm/Arch, systemd user units, udev templates, X11 session
│  └─ steamos/               # non-Steam shortcut helper and SteamOS instructions
├─ scripts/
│  └─ ci/                    # local source-of-truth build/test/lint/package/release scripts
├─ tests/
│  ├─ fixtures/              # synthetic libraries, golden configs/INI, fake VPinballX
│  ├─ open-tables/           # feed fixture HTTP server and AC-12 harness
│  ├─ virtual-cab/           # Xorg dummy 3-screen container, null sinks, virtual gamepad
│  ├─ e2e/                   # AC-1..AC-12 script harness and evidence capture
│  └─ perf/                  # launch/memory/fps/startup measurement scripts
├─ tools/                    # release, signing helpers, SBOM, license scan, reproducibility checks
├─ legal/                    # NOTICE templates, content policy, provenance records, audit evidence
└─ .github/workflows/        # ci.yml and release.yml invoking scripts/ci/
```

Rules: no binary artifacts, production private keys, or third-party community content committed; test private keys are clearly marked non-production fixtures; all downloads pinned by URL + SHA-256 in lock files; `runtime/patches` and `frontend/vpinfe/patches` reviewed like code; generated SBOM/notices published per release and archived.

## 10. CI and test strategy

| Layer | Trigger | What runs | Gate |
|---|---|---|---|
| Static/unit | Every change | Rust fmt/clippy/tests; TS typecheck/component tests/production build; config schema/migrations/atomic write/precedence; EDID set matching; golden vpxtool/INI adapter tests; path sanitization; redaction fixtures; API auth/CSRF tests; shell/script tests | Required PR check |
| Feed security | Every change | Open Tables fixture feed against a local loopback server with committed test keys and no live network: valid signed ROM-free install, tampered/missing signature, missing/unsupported license evidence, denied host, non-HTTPS, private-IP/redirect bypass, path traversal, symlink, executable/script, nested archive, bad checksum, oversize payload, duplicate ID, version rollback, no partial install, no `.info` writes | Required PR check (AC-12) |
| Contract/integration | Every change | Fake `VPinballX_BGFX` stub verifies argv/env/generated INI; supervisor signal, timeout, crash, hang, stray-window cleanup; `plind` API/SSE with token; `.info` concurrency test; diagnostics archive redaction; CLI smoke tests | Required PR check |
| Runtime build | Runtime changes, nightly | Build pinned VPX from lock; ELF check `GLIBC<=2.35`, no host `GLIBCXX`; plugin load smoke; reproducible hash compare; SBOM diff; license file presence; headless `vpxtool` inspection and licensed demo table launch | Required for runtime-affecting PRs and releases |
| Virtual-cab | Every change, nightly | X11 dummy rig: single X screen 5760x1080 split into 3 monitors with `xrandr --setmonitor`, openbox, PipeWire null sinks for playfield/backglass, uinput gamepad, stub and real VPX smoke under software Vulkan; assert role window placement, focus return, cleanup, test-card close, hotplug missing-display handling | Required PR check (logic); nightly smoke on real runtime |
| Wayland rules | Every change | Golden tests for KWin/Hyprland/Sway rule output and env; schema checks; no real compositor positioning asserted in CI | Required PR check; real compositor on hardware runner |
| Packaging | Every change, nightly | Build portable tarball, `.deb`, Flatpak/AppImage/native packages in containers; package-loop smoke (extract/install into temp prefix, smoke-check binaries/web/units/notices/SBOM, reject forbidden files); `flatpak-builder-lint`; install/uninstall; launch stub; clean-host network-disabled install from offline OSTree/native artifacts; wrong-signature and tamper rejection; rollback drill; no forbidden Flatpak permissions | Required PR check for scripts/manifest changes; nightly full build |
| CI parity and docs | Every change | Local scripts under `scripts/ci/` invoked by workflow jobs; `check-test-inventory.sh` parity check; `actionlint`; docs relative link check; pinned toolchains; lockfile enforcement (`cargo ... --locked`, `pnpm install --frozen-lockfile`) and committed lockfiles | Required PR check (FR-8.4) |
| Hardware/perf lab | Nightly/weekly and release | Self-hosted Deck LCD/OLED, AMD/Intel/NVIDIA desktops, X11 cabinet, KWin Wayland runner; AC-1 to AC-12 scripted; NFR budgets (fps, RAM, startup, launch overhead, frame delta); suspend/resume; hotplug; audio/pinscape/DOF safety; backup/migration across layouts | Release gate; nightly trend report |
| Release | Tag `v*`, `workflow_dispatch` | Reuse CI checks; branch/tag guard; build binaries and web bundle; package portable tarball and `.deb`; generate checksums, offline notices/SBOM; dry_run default true for manual dispatch; prerelease for alpha tags; publish release only when not dry-run using `GITHUB_TOKEN` (`contents: write`, optional `packages: write` only for a verified container image); no PATs or private keys | RG-3 required |
| Feed release audit | Release | Verify public key ring, test-key separation, production key absent from repo/CI/artifacts, curation evidence records, signature and rollback tests | Release gate |

**Local scripts and test inventory.** `scripts/ci/` contains the source-of-truth commands for format, lint, Rust tests, web checks/build, shell tests, feed security fixtures, daemon API/supervisor tests, package loop, actionlint, docs link check, inventory parity, and release assembly. `.github/workflows/ci.yml` and `.github/workflows/release.yml` invoke those scripts rather than duplicating flags. Every local test target is listed in the test inventory table in [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md); `scripts/ci/check-test-inventory.sh` fails when a target is missing from CI or when a workflow job invokes an unregistered script. Rust, Node, and pnpm versions are pinned in repository files and lockfiles are committed. Lockfile parity is enforced in local scripts and CI: dependency-resolving Rust commands use `cargo build --locked`, `cargo clippy --locked`, and `cargo test --locked`; `cargo fmt --all -- --check` (which does not accept `--locked`) is followed by a `rust/Cargo.lock` unchanged check; and every web install uses `pnpm install --frozen-lockfile` in `web/`. Lockfile drift fails CI. Feed tests use committed test keys and no live external network.

**Binding walking-skeleton test contract.** For the current execution slice, the TI-01 to TI-15 test inventory in [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md) §2 is the binding test contract. The broader full-product layers listed in this section that are not in TI-01 to TI-15 (runtime build, virtual-cab, Wayland rules, full Flatpak/AppImage/native packaging, hardware/perf lab, release publishing, and feed release audit) remain deferred Phase 0/1 work until implemented, registered in the test inventory, and wired into CI. They are not claimed as passing for the walking skeleton.

**Virtual-cab test rig.** Container image containing Xorg dummy driver with one virtual screen split into three logical monitors (`xrandr --setmonitor`), openbox, PipeWire null/combine sinks, virtual gamepad via uinput, and the pinned runtime plus `plin-display`. Fake VPX stub opens windows titled `Visual Pinball Player`, `Visual Pinball Backglass`, `Visual Pinball Score View` at requested geometry and exits/throws on command; real VPX smoke mode runs a Plin-licensed ROM-free table with software Vulkan for load/plugin verification. Tests assert generated INI flags, window geometry via X11 introspection, focus return, cleanup of stray windows/processes, log/diagnostic output, no writes to table folder outside allowed engine files. The pattern follows the documented PinReady virtual-cab fixture [research 02 §4.4; research 04 §4.1], implemented in-repo under Plin's license. Wayland multi-display separation and real GPU/audio/input behavior are validated on hardware runners, not simulated in CI.

**Test fixtures and data policy:** public repo contains only original/synthetic fixtures, fake tables, and Plin-licensed ROM-free demo table(s); a separate private validation library of 100+ community tables with user-supplied ROMs and media is maintained by QA for release testing and never redistributed. Tests never fetch tables, ROMs, media, or metadata from VPUniverse/VPForums/VPS/VPinMediaDB without explicit test doubles or written test permission. Open Tables tests use synthetic signed fixtures and a local fixture HTTP server; production public keys live in `feed/keys/`, test keypairs are committed only under `feed/fixtures/`, and no production private key is ever committed or supplied to CI.

## 11. Release gates

| Gate | Required evidence |
|---|---|
| **RG-0 Phase 0** | VG-1 to VG-7 reports with raw artifacts; architecture/requirements amendments approved if any fallback used; version lock files committed; hardware owners assigned; legal memo recorded |
| **RG-1 Alpha** | AC-1 dry run on Deck and desktop; AC-12 feed fixture and guard tests pass; runtime ELF/SBOM check in CI; test inventory parity, actionlint, docs link check, and package-loop smoke pass; release dry-run produces expected artifacts; no forbidden Flatpak permissions; flathub-style linter passes; crash cleanup and config recovery tests pass; install docs draft |
| **RG-2 Beta** | All M requirements traced and demonstrated; AC-1 to AC-12 dry runs; performance budgets measured; security checks (API auth, sanitization, redaction, path guards, Open Tables feed guards and provenance); clean-host network-disabled offline install/play; update and rollback; native package clean uninstall; legal/content/feed checklist complete except final signature |
| **RG-3 1.0 public** | AC-1 to AC-12 signed passes on reference hardware; AC-10 content-free, feed license/evidence, license/SBOM/counsel audit; reproducible artifacts and signatures verified from published channels; rollback and clean-host offline reinstall from published artifacts; zero P0/P1 defects; support matrix, known issues, docs published; naming/trademark sign-off; no Valve/VPX endorsement claims |
| **RG-4 Maintenance release** | Runtime ELF/GLIBC gate; signed runtime manifest; regression subset of AC-1, AC-3, AC-5, AC-6, AC-8, AC-9, AC-11, AC-12 on reference hardware; SteamOS/Flatpak runtime version check; release notes; SBOM diff |

The walking-skeleton tag `v0.1.0-alpha.1` is a publishing drill for the scoped slice above and does not satisfy RG-0 or RG-1; see the current execution slice and [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md).

## 12. Reference test matrix

| Role | Configuration | Tier | Required validation |
|---|---|---|---|
| Deck LCD | Steam Deck LCD, current SteamOS 3.9.x, Gaming Mode handheld/docked single display, Desktop Mode Plasma X11 and KDE Wayland | Tier 1 | AC-1, AC-2 (Desktop Mode multi-role; Plasma X11 Tier 1, KWin Wayland dual conditional on VG-2), suspend/resume, Steam Input, Flatpak, non-Steam shortcut |
| Deck OLED | Steam Deck OLED, same OS matrix | Tier 1 | Same as LCD plus display/refresh and idle checks |
| Desktop AMD | AMD GPU (Mesa RADV), Ubuntu 24.04 LTS, KDE X11 and KDE Wayland, dual 1920x1080 | Tier 1 (KWin dual conditional on VG-2) | AC-3 (X11; KWin Wayland if VG-2 passes), AC-5, AC-6, audio split, launch/rollback |
| Desktop Intel | Intel iGPU, Debian 13 or Arch; three sub-configurations: KDE Plasma X11 dual, KWin Wayland single/dual (VG-2), GNOME Wayland single; GNOME Wayland multi-display detected only | Tier 1: KDE X11 and KWin single; KWin dual conditional on VG-2. Tier 2: GNOME single. Tier 3: GNOME multi (detected, unsupported) | X11 dual AC-3, Mesa driver sanity, KWin validation where in scope, GNOME single-display play and limitation messaging |
| Desktop NVIDIA | NVIDIA proprietary, X11 dual and Wayland best effort | Tier 1 X11 / Tier 2 Wayland | AC-3 X11, driver/EGL/Vulkan launch, documented Wayland caveats |
| Cabinet | AMD mini-PC, Debian/Ubuntu LTS, X11 single X screen, 3 displays: playfield 1080x1920 portrait 120Hz, backglass 1920x1080, DMD 1024x768; 7.1 USB audio/SSF, arcade encoder/buttons | Tier 1 | AC-4, AC-11, kiosk boot/autologin, shutdown/recovery, display persist, audio routing, power-loss restart |
| Cabinet I/O lab | Pinscape Pico, KL25Z, PinOne/LED-Wiz/PacLED64, ZeDMD/Pixelcade, 4th topper display, DOF shaker/contactors | Tier 2 | Detected/tested where hardware available; DOF all-off on kill; no release block unless claiming Tier 1 |
| Wayland communities | Hyprland/Sway reference runner | Tier 2 | Generated rules, frame pacing, focus return documented |
| Software matrix | Current SteamOS stable, Ubuntu 24.04 LTS, Debian 13, Arch current; Flatpak runtime pinned branch | Tier 1 | Re-run on major OS/SteamOS updates; compatibility reported in known issues |

Hardware ownership: QA lead maintains lab inventory; reference Deck pair, AMD desktop, NVIDIA desktop, Intel system, and 3-screen cabinet are required for RG-0 evidence in Phase 0 (borrow/loan acceptable). If a matrix cell is unavailable, release scope narrows explicitly in support matrix and requirements edits.

## 13. Risk register

| ID | Risk | Impact | Likelihood | Trigger / detection | Mitigation | Phase |
|---|---|---|---|---|---|---|
| R-01 | VPX 10.9 build cannot hit glibc 2.35 baseline or upstream beta breaks | High | Medium | VG-1 failure; CI ELF/SBOM or smoke failure | Pinned commit/container; static/bundled C++ runtime; fallback baseline 2.31 decision at VG-1; keep patches minimal; runtime rollback | 0–3 |
| R-02 | KWin Wayland multi-display or focus fails | High | Medium | VG-2 failure; focus return >5 s; wrong monitor; half-refresh | X11 Tier 1 cabinet/Deck fallback; generated rules + env; amend AC-3 before build; 100% scale enforcement | 0–2 |
| R-03 | VPinFE 3.0.0 churn, Chromium footprint, or patch burden | High | Medium | VG-3 memory/fps failure; API/patch conflicts on upstream sync | Pin tag; small patch/hook series; avoid unstable API; bridge extension; timeboxed ES-DE fallback decision | 0–2 |
| R-04 | Plugin gaps (B2S/PUP/DOF) and table script compatibility cause support load | Medium | High | Test library failures; plugin issue tracker | Tier labels; vpxtool preflight; manual patch import; diagnostics; known-good runtime; no PUP/DOF promises in Tier 1 | 1–4 |
| R-05 | Metadata/content license or site terms block automation | High | High | VG-6 outcome; provider request denial; legal audit finding | No bundled dumps; provider disabled by default; runtime fetch only with written terms; manual import; no VPU/VPS/VPinMediaDB redistribution | 0–3 |
| R-06 | Mixed old-MAME licensing blocks commercial or Steam path | High | High | Counsel memo; SBOM audit residual files | Free/non-commercial release; Plin GPL-3.0-or-later; source/notices/SBOM; no Steam listing in R1; audit before any paid activity | 0–3, 4 |
| R-07 | Flatpak sandbox blocks required GPU/input/USB/display paths | Medium | Medium | VG-4 failure; permission linter warning; user reports | Minimal permissions; USB portal/native package for cabinet; no `flatpak-spawn --host`; linter in CI | 0–2 |
| R-08 | Host helper/udev/DOF causes system breakage or stuck outputs | High | Low–Medium | Helper install failure; DOF all-off test fail; user report | Allowlisted idempotent actions with manifest; narrow udev rules; DOF opt-in + watchdog all-off; clean uninstall tests | 1–2 |
| R-09 | Reference hardware unavailable late | High | Medium | Lab inventory shortfall at RG-0 | Acquire/borrow in Phase 0; remote self-hosted runners; narrow support matrix explicitly | 0–3 |
| R-10 | SteamOS/Steam Input/suspend changes break Deck path | Medium | High | OS update regression; AC-1/AC-2 fail | Test current SteamOS each release; pin known-good matrix; suspend-safe config writes; fallback instructions; RG-4 checks | 0–3 |
| R-11 | Naming/brand conflict with existing marks | Medium | Low–Medium | Trademark search; store/domain conflict | Working codename; clearance in Phase 0/1; no Valve/VPX marks in name or branding; fallback name ready | 0–1 |
| R-12 | Schedule slip from parallel legal/hardware dependencies | Medium | Medium | Gate delays; blocked provider/component | Run legal/hardware in Phase 0; scope fallbacks tied to written decisions; re-estimate after RG-0; no silent feature drop | 0–3 |
| R-13 | Open Tables feed admits an entry with insufficient license evidence or a guard bypass | High | Medium | Curation review gap; feed security test failure; legal audit finding | Human curation checklist and evidence records; signed canonical manifest; FR-4.11 URL/host/IP/type/size guards; staged hash-verified atomic install; offline production key; committed test keys only; CI security fixtures | 0–3 |

## 14. Effort shape

Planning shape assumes a small core team: 4 full-time engineers (2 Rust/backend/supervisor, 1 web/UI, 1 runtime/display/packaging), 1 QA/hardware engineer shared with CI, 0.5 designer/theme, 0.25–0.5 legal counsel, 0.25 product/docs. The current scoped walking-skeleton execution slice above is tracked separately and does not replace these estimates.

| Phase | Effort range (person-weeks) | Calendar shape | Main uncertainty |
|---|---|---|---|
| 0 Validation | 6–8 | 4 weeks (parallel spikes, hardware-dependent) | Build baseline, KWin behavior, hardware access, counsel turnaround |
| 1 Walking skeleton | 14–20 | 5–7 weeks | Runtime pipeline debugging, Flatpak permission iteration |
| 2 MLR beta | 28–40 | 10–14 weeks | Display/focus edge cases, cabinet session/udev, VPinFE integration, legal iterations |
| 3 Hardening/1.0 | 10–14 | 4–5 weeks | Defect discovery on hardware matrix, legal audit, packaging sign-off |
| **MLR total** | **58–82** | **~6–9 months** | Re-estimate after RG-0; ranges widen if hardware or counsel is external |

Follow-up Phase 4 effort is planned per release after 1.0. Do not convert these ranges into feature-level commitments before Phase 0 evidence exists.

## 15. First actions after plan approval

The scoped walking-skeleton execution slice above runs first; these full Phase 0 actions start or resume once that slice is complete and are not replaced by it.

1. Assign owners for Phase 0 gates VG-1 to VG-7 and lock the 4-week timebox.
2. Provision reference hardware or confirm borrowed access; stand up self-hosted Deck/desktop/cabinet runners as available.
3. Create `runtime/Containerfile`, `runtime/versions.lock`, and `docs` evidence templates; begin VG-1 and VG-2 in parallel.
4. Verify the 00/01 alignment edits recorded in architecture §14 and open a follow-up PR for any amendments required by Phase 0 gate outcomes (owner: product + architecture).
5. Start counsel intake and provider permission emails (VG-6); start trademark search.
6. Prototype VPinFE bridge and Flatpak manifest against a fake VPX stub so VG-3/VG-4 can run in week 1.
7. Record RG-0 go/no-go decisions in an ADR addendum; update this plan's estimates and scope before Phase 1 begins.
