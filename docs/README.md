# Plin: Linux Virtual Pinball Bundle Documentation

- **Working name:** Plin (pending trademark and namespace clearance)
- **Date:** 2026-12-18
- **Status:** Scoped walking-skeleton steps 1–9 are complete; `v0.1.0-alpha.1` is the walking-skeleton prerelease being published from the verified `main` commit. This is a slice of Phase 0/1 work with fixtures and fake stubs: Phase 0 validation gates VG-1–VG-7, real VPX/VPinFE/Flatpak/hardware/legal validation, and RG-0/RG-1 closure remain deferred.
- **Next step:** Publish and verify the `v0.1.0-alpha.1` walking-skeleton prerelease from the green GitHub Actions `main` commit, then proceed to real Phase 0 validation gates (VG-1–VG-7). The walking skeleton does not close Phase 0 or RG-0.

## The short version

Plin is a bundle for Steam Deck, desktop Linux, and home virtual pinball cabinets. It gives users one install path, a themed controller-first frontend, managed tables, and visual configuration for one or more displays.

The architect chose:

| Layer | Decision |
|---|---|
| Runtime core | Native Visual Pinball X 10.9-line BGFX with bundled plugins, built by Plin from pinned upstream source in a glibc 2.35 container. No VPX 10.8.0 or Wine/Proton in the first release. |
| Frontend and library | VPinFE 3.0.0 (MIT) full build with pinned Chromium, a Plin theme, bridge extension, and small patch series. VPinFE owns `.info` and the table library. |
| Backend and control UI | Rust workspace (`plin` CLI, `plind` daemon/supervisor, display and optional host helpers) with a loopback HTTP/JSON + SSE API and a local Svelte setup/control UI rendered in the pinned Chromium. |
| Displays | Plin TOML machine profiles keyed by EDID fingerprints and sparse per-table deltas. X11 single screen is Tier 1 for up to three validated roles (playfield, backglass, DMD), plus a schema-supported fourth topper role with Tier 2 hardware validation, including SteamOS Desktop Mode Plasma X11. KDE Plasma Wayland (KWin) single display is Tier 1; KWin multi-display is Tier 1 only if validation gate VG-2 passes. Gaming Mode and gamescope are single-display only. |
| Packaging | Signed self-hosted Flatpak repository for Steam Deck and desktop; native package plus an optional narrow host helper for X11 cabinets; AppImage as offline fallback. Docker is limited to builds, CI, and test fixtures. |
| Open Tables feed | Opt-in, off-by-default curated signed feed (`plin-open-tables`) for original or explicitly licensed ROM-free tables. Entries require declared and evidenced license, automation, redistribution, ROM-free status, cleared third-party assets, and a trusted Ed25519 signature; guarded staged atomic install with provenance; Plin never writes `.info`. Community sites remain manual links and imports. |
| Delivery and CI/CD | Public GitHub repository `https://github.com/gnuton/Plin.git`; GitHub Actions workflows invoke local scripts that are the test source of truth. Release runs on tags `v*` and `workflow_dispatch` with `dry_run` default true, using `GITHUB_TOKEN` with job-scoped permissions, checksums, notices/SBOM, and no PATs. Production feed private key stays offline outside the repo; CI uses committed test keys only. |
| Legal and security | Content-free distribution, user-scope runtime, no telemetry by default, no LAN exposure without explicit pairing. Plin code is GPL-3.0-or-later. First release is free and non-commercial pending a file-level audit of old-MAME residuals and counsel review. No Steam store listing in 1.0. |

## Documents

| Document | What it answers |
|---|---|
| [00-problem-statement.md](00-problem-statement.md) | Who has the problem, why current Linux virtual pinball setup fails them, goals, non-goals, "what easy means", constraints, and success metrics |
| [01-requirements.md](01-requirements.md) | User journeys, prioritized functional and non-functional requirements, platform-specific requirements, release scope, acceptance scenarios, and validation gates |
| [02-options-research.md](02-options-research.md) | Landscape synthesis and comparison matrices for engines, frontends and management, packaging, displays and cabinet I/O, prior art, and licensing, plus the shortlist handed to the architect |
| [03-architecture-decision.md](03-architecture-decision.md) | Binding architecture decision: components, data flow, config schema, runtime build strategy, frontend integration, packaging, display tiers, security, legal, risks, and validation gates VG-1 to VG-7 |
| [04-delivery-plan.md](04-delivery-plan.md) | Scoped walking-skeleton execution slice, phased delivery plan, workstreams, repository layout, CI and virtual-cabinet test rig, reference hardware matrix, release gates, risk register, and effort shape |
| [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md) | GitHub Actions CI/release workflows, test inventory, iteration loops, Open Tables curation and signing key custody, walking-skeleton versus deferred scope, and push/release checklist |
| [06-development.md](06-development.md) | Developer setup, repository layout, local CI scripts, GitHub Actions workflows, and packaging/release artifacts for the walking skeleton |

## Research reports

Each report was produced by a separate specialist research pass using live web research of primary sources on 2026-12-18. No physical hardware was tested; all hardware claims are validation-gated in Phase 0.

| Report | Scope |
|---|---|
| [research/01-engines.md](research/01-engines.md) | VPX native/beta/stable, ELF/glibc inspection, Wine/Proton, VPE, Future Pinball, commercial engines, companion components, licenses |
| [research/02-frontends-management.md](research/02-frontends-management.md) | Pinball-aware and general frontends, managers, metadata providers, `.info` format, UI/backend options, reuse candidates (100 sources) |
| [research/03-packaging-platform.md](research/03-packaging-platform.md) | Flatpak, AppImage, native packages, Docker/Distrobox, SteamOS/Steam Deck, X11/Wayland, CI, legal, Docker flags and mounts (111 sources) |
| [research/04-displays-cabinet-io.md](research/04-displays-cabinet-io.md) | X11/Wayland/gamescope topologies, backglass/DMD/PUP/DOF, Pinscape and controllers, audio, EDID, TOML config example (39 sources) |
| [research/05-prior-art-ecosystem.md](research/05-prior-art-ecosystem.md) | Existing Linux/Windows projects and installers, user pain points, component and content licensing, Steam policy, naming check (91 sources) |

## Critical facts behind the plan

- **Native VPX 10.9 is the only serious core.** It bundles PinMAME, B2S, FlexDMD, PUP, DOF, DMDUtil, Serum, VNI, and AltSound as plugins. It is still beta, and its official Linux x64 binary requires glibc 2.43, so Plin rebuilds it from pinned source for a glibc 2.35 baseline.
- **VPinFE is the closest existing frontend + manager, and it is young.** VPinFE 3.0.0 was released on 2026-12-14. The architecture pins it and keeps a timeboxed fallback gate in case it fails hands-on validation.
- **Displays are the hard Linux-specific problem.** Multi-window placement is deterministic on X11 and compositor-dependent on Wayland. The plan gates KWin Wayland multi-display behind real hardware testing and treats Gaming Mode and gamescope as single-display.
- **Content and licensing are hard constraints.** ROMs, community tables, backglasses, PUP packs, and most metadata/media cannot be shipped or auto-downloaded. The bundle remains content-free; the only automated content path is the opt-in signed Open Tables feed for original or explicitly licensed ROM-free tables with declared and evidenced permissions. Community sites remain manual links and manual imports. The first release is free, non-commercial, and content-free until a file-level license and counsel audit clears anything broader.
- **Docker is limited to builds, CI, and virtual-cabinet test fixtures.** Steam Deck and desktop use Flatpak; cabinets use native X11 packaging plus a narrow host helper.
- **The walking skeleton is a scoped slice, not Phase 0 closure.** It exercises config, adapter, feed, daemon, UI, packaging, and CI contracts with fixtures and fake stubs. Real VPX 10.9 build/glibc validation (VG-1), real VPinFE 3.0.0/Chromium validation (VG-3), real Flatpak/OSTree/AppImage builds (VG-4), kiosk/hardware/DoD gates, and VG-6 final legal audit remain deferred.

## Open decisions and gates

The architecture is binding for planning subject to seven Phase 0 validation gates. Execution is currently on the scoped walking skeleton in [04-delivery-plan.md](04-delivery-plan.md), with CI/CD, loops, and feed key custody in [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md); it does not close Phase 0:

| Gate | Question | If it fails |
|---|---|---|
| VG-1 | Does VPX 10.9 build at glibc 2.35 and run on SteamOS, Ubuntu 24.04, and Debian 13? | Try glibc 2.31 baseline; hold release until buildable; no third-party fork binary |
| VG-2 | Do X11 and KWin Wayland multi-display, focus return, hotplug, and frame pacing pass? | Drop KWin multi-display to Tier 2 and amend acceptance criteria before Phase 1 |
| VG-3 | Does pinned VPinFE 3.0.0 meet launch, memory, startup, and navigation budgets? | Timeboxed evaluation of ES-DE + VPX Manager or VPinFE headless fallback |
| VG-4 | Does Flatpak packaging give GPU, audio, input, table-folder, and Gaming Mode access within minimal permissions? | Fix manifest; keep raw cabinet I/O native-only |
| VG-5 | Do INI semantics, `.info` concurrency, config recovery, and crash cleanup hold? | Adjust ownership/patch series before Phase 2 |
| VG-6 | Do counsel, metadata providers, demo/theme licenses, Open Tables curation policy and signing-key custody, and naming clear? | Disable blocked providers/components; block public beta and feed publication; choose fallback name |
| VG-7 | Do Deck controls, suspend/resume, audio routing, Pinscape input, and DOF safety hold? | Narrow Tier 1 support and move failing hardware to Tier 2/3 |

See [03-architecture-decision.md](03-architecture-decision.md) §12, [04-delivery-plan.md](04-delivery-plan.md) §3, and [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md) for pass criteria, evidence requirements, feed key custody, and the walking-skeleton release checklist.
