# Linux Virtual Pinball Bundle: Problem Statement

- **Status:** Draft for review
- **Date:** 2026-12-18
- **Working name:** Plin
- **Scope:** Product problem definition. The technical design and decisions are in [03-architecture-decision.md](03-architecture-decision.md).

## 1. Summary

Virtual pinball on Linux already runs. What it lacks is a single, dependable way for a normal person to install it, add tables, lay out screens, and press play.

Today a player has to assemble several independent pieces: a Visual Pinball X runtime, PinMAME and ROMs, backglass and DMD helpers, table files and media, a frontend, launch scripts, a display layout, and input mappings. Each piece has its own configuration format, assumptions about the display server, and failure modes. The result works well for people who enjoy tinkering with the stack and poorly for everyone else.

This project delivers a Linux virtual pinball bundle for Steam Deck, desktop Linux, and home virtual pinball cabinets. It combines a native pinball engine, an attractive kiosk-style frontend, a table library manager, and a display and controller setup wizard behind one installation path. Users bring their own tables and ROMs where the law requires it; the bundle supplies the software, glue, and guardrails. The first release is built around the Visual Pinball X 10.9-line runtime and ships no Wine/Proton compatibility runtime or legacy-engine bundle.

## 2. Who has the problem

| Persona | Environment | What they want | What blocks them today |
|---|---|---|---|
| **Deck player** | Steam Deck in Gaming Mode or Desktop Mode, handheld or docked | Install once, browse tables with a controller, play on the Deck screen or a TV | Terminal-heavy setup, SteamOS read-only root, Wine prefix tuning, gamepad mappings, launcher shortcuts |
| **Desktop player** | Linux PC with one or two monitors, NVIDIA, AMD, or Intel GPU | A polished library, reliable launches, optional second screen for backglass or DMD | Fragmented packages, per-table configuration files, display focus and fullscreen bugs |
| **Cabinet builder** | Dedicated multi-display cabinet with arcade buttons, plunger, and audio | Appliance-like boot into a frontend, stable display layout, cabinet I/O, per-table overrides | No integrated Linux cabinet stack, weak multi-display tooling, sparse DOF and hardware support |
| **Maintainer** | Contributor or package maintainer | Reproducible builds, clear support matrix, automated tests, low support burden | Dozens of undocumented manual steps and machine-specific workarounds |

Two secondary audiences matter. **Table authors and community archivists** need a predictable folder and metadata convention so their tables and media packs work without bespoke installers. **Operators of shared cabinets** (bars, museums, clubs) need kiosk mode, safe defaults, and an audit trail of what is installed.

## 3. The problem

The difficulty is the integration gap between components that were designed separately, mostly on Windows, and then adapted to Linux.

1. **Installation is not a product.** Getting a working stack means choosing an engine build, installing runtime libraries, obtaining PinMAME, placing ROMs correctly, and wiring a launcher. On Steam Deck the root filesystem is immutable, so advice written for Arch or Ubuntu often does not apply.
2. **Table management is file management.** A table is rarely one file. It can depend on a ROM, a backglass, a DMD configuration, a PUP pack, media, and table-specific settings. Moving a library between machines or restoring a broken table is manual work.
3. **Displays are configured outside the app.** A cabinet may have a playfield, a backglass, a DMD, and a topper. A desktop may add a second monitor for the backglass. Making the engine render the right content on the right screen at the right resolution differs across X11, Wayland, gamescope, and SteamOS, and the correct layout is often lost after an update or hotplug.
4. **Input and audio assume a desk.** Arcade encoders, plungers, accelerometers, cabinet buttons, and multiple audio devices need permissions and mappings that general-purpose launchers do not handle.
5. **Frontends know nothing about pinball.** General emulator frontends can launch an executable, but they do not understand table packages, backglass windows, ROM dependencies, cabinet layouts, or pinball-specific metadata.
6. **The legal boundary is easy to cross by accident.** Engine code, tables, ROMs, artwork, music, and game rules carry different licenses. A bundle that ships or downloads content carelessly is not distributable. A bundle that ignores content management is not usable.

The current workaround is a wiki page, a shell script, or a community disk image. Those help experienced users, but they age quickly as packages move and do not provide a supported path for a Steam Deck owner or a cabinet builder who wants to play rather than maintain a Linux system.

## 4. Opportunity

Several developments make a better answer feasible now:

- Native Linux Visual Pinball X 10.9-line builds now bundle PinMAME, backglass, DMD, feedback, audio, and colorization support as plugins, making them a credible primary runtime. Wine and Proton are no longer needed for the default path and are not shipped in the first release (see [02-options-research.md](02-options-research.md) and [research/01-engines.md](research/01-engines.md)).
- Mature open-source frontends, scrapers, and launcher tools exist and cover most of the presentation and metadata work.
- SteamOS and desktop distributions now provide sandbox and packaging mechanisms that can carry runtime dependencies without modifying an immutable system.
- Cheap x86 mini PCs, portable handhelds, and high-refresh displays have lowered the cost of a home cabinet while widening the range of hardware a bundle must tolerate.

The gap is a coherent, opinionated integration layer: a supported default stack, a guided setup path, and a management application that owns tables, displays, controllers, and launch configuration.

## 5. Product vision

> A person installs one package, follows a short setup wizard, adds a folder of tables, sees them in a good-looking frontend, and plays with whatever controller and screens they have. Cabinet owners get the same flow with more screens and hardware.

The frontend is the face of the product: full-screen, controller-first, video and backglass previews, smooth navigation, favorites, play history, and attract mode. The management application is the control room: library, table dependencies, display map, audio and controller profiles, diagnostics, and backups. The runtime is deliberately mostly invisible.

The bundle stays content-free. An opt-in curated Open Tables feed lets users discover, validate, install, and update original or explicitly licensed ROM-free tables at runtime; feed entries are installed by the user and are not shipped in the bundle.

## 6. Goals

| ID | Goal | Why it matters |
|---|---|---|
| G1 | One supported installation path per target (Steam Deck, desktop Linux, cabinet) with no manual package or Wine-prefix setup | Directly determines whether non-experts can start |
| G2 | A first-time user with local table files can launch a playable table in minutes, using a guided setup | Defines the minimum viable experience |
| G3 | Every table is a managed item with dependencies, media, and configuration that survive moves, backups, and updates | Removes the fragile folder-and-ini workflow |
| G4 | Display roles (playfield, backglass, DMD, topper) are configured visually and persist across reboots, hotplugs, and sessions | Required for desktops with a second screen and for cabinets |
| G5 | Controller, keyboard, and cabinet inputs work without per-game wiring; Steam Deck controls work out of the box | Playability depends on low-friction input |
| G6 | Users can run the bundle in Gaming Mode, Desktop Mode, a desktop session, or a dedicated cabinet kiosk | Meets users where they already are |
| G7 | The distribution respects content licenses and does not ship or fetch copyrighted ROMs or tables | Non-negotiable for a public bundle |
| G8 | Failures are diagnosable from the app and reproducible by maintainers | Keeps support load and contributor friction low |
| G9 | An opt-in curated Open Tables feed lets users install and update original or explicitly licensed ROM-free tables without weakening the content-free distribution | Provides lawful, guarded content discovery alongside manual local imports |

## 7. Non-goals

- Supplying ROMs, copyrighted tables, artwork, music, or rule sets. Users supply or legally obtain their own content.
- Supporting Windows or macOS as host platforms in the first release.
- Real-machine pinball control (solenoids, switches, Mission Pinball Framework cabinets) as a primary use case.
- A commercial storefront, streaming service, or multiplayer platform.
- Reproducing every Windows-only frontend or every Pinball FX/Zen title. The bundle targets the Visual Pinball X ecosystem first.
- Wine/Proton compatibility, VPX 10.8.0 support, and per-table runtime switching in the first release. These are follow-up work.
- A Steam store listing or any commercial distribution in the first release. The initial release is free and non-commercial pending a file-level license audit and counsel review.
- Replacing Steam Input, PipeWire, or the desktop compositor. The bundle integrates with them.

## 8. What "easy" means

Ease is measurable. These are product targets, not guarantees; the architecture and delivery plan turn them into acceptance criteria.

| Moment | Target experience | Target budget |
|---|---|---|
| Install on a supported system | One command or one store/package action, no root hacks on SteamOS, resumable downloads | Under 5 minutes on broadband, excluding table content |
| First run | Wizard detects screens, GPU, audio, and controllers; proposes a layout; user confirms | Under 2 minutes |
| Add tables | Point at a folder or drop files into the library; dependencies are matched and missing items listed clearly | Under 1 minute for 10 tables |
| Start playing | Pick table in frontend, launch without a desktop or terminal appearing | Under 10 seconds from selection to table |
| Recover from a problem | "Export diagnostics" produces a bundle with logs, versions, and redacted configuration; "Repair" fixes common dependency issues | Under 2 minutes |
| Move machines | Export library manifest and settings; import on another supported machine | No manual file copying beyond content paths |

## 9. Constraints and assumptions

**Platform constraints**

- SteamOS has a read-only root filesystem and resets system-level changes on updates. The installation path must survive OS updates without unlocking the root filesystem.
- SteamOS Gaming Mode is single-display. Multi-display setups on Deck require Desktop Mode, and compositor behavior differs across X11, KDE Plasma Wayland, gamescope, and other Wayland compositors. No single display strategy works everywhere.
- GPU vendors (AMD, Intel, NVIDIA) and drivers differ in OpenGL/Vulkan behavior, especially inside sandboxes.
- A cabinet session may have no keyboard or mouse after boot and may be offline for long periods.
- Docker and similar containers are strong for reproducible builds, CI, and test fixtures but are not suited to GPU, multi-display, audio, raw USB, and focus ownership on a desktop or cabinet. Container use in the user-facing runtime is rejected; SteamOS uses Flatpak instead.

**Content and legal constraints**

- Visual Pinball X tables, ROMs, backglasses, DMD assets, music, and PUP packs have mixed ownership. The bundle can ship open-source engines, scripts, themes, and tools; it must not ship or silently download third-party copyrighted content. The opt-in Open Tables feed is the only automated content path and may serve only original or explicitly licensed ROM-free tables whose signed entries declare and evidence permissions; feed entries are installed at runtime and never included in the bundle. Community sites remain manual browser links and manual imports.
- Visual Pinball X, PinMAME, and B2S carry mixed licenses, including residual old MAME-style non-commercial terms. The first release is therefore free and non-commercial, with source, notices, and an SBOM, until a file-level audit clears any broader distribution.
- Metadata sources need explicit terms. Some community databases declare no license, and some sites prohibit automated downloads. The bundle must not ship metadata dumps or automate downloads from those sites.
- Every third-party component must have a compatible license and attribution. This document is not legal advice; license and counsel review are release prerequisites.

**Assumptions**

- Users can obtain table files and required ROMs lawfully, or already own a library.
- x86_64 is the first-class architecture. ARM and other architectures are out of scope for the initial release.
- An internet connection exists for installation and metadata lookup; offline play must still work after setup.
- Hardware support is tiered. A tested reference configuration is defined for each release, with other configurations marked best-effort.

## 10. Success metrics

| Metric | Initial target | How it is measured |
|---|---|---|
| Setup completion rate | 80% of users who start the wizard reach a launched table | Opt-in telemetry or user test sessions |
| Time to first launch | Median under 10 minutes from install start on a clean Steam Deck, including table copy | Timed usability tests |
| Manual configuration | Zero hand-edited config files required for supported paths | Usability tests and issue audit |
| Multi-display setups | Playfield, backglass, and DMD roles persist across reboot on the reference X11 setup and, if validation gate VG-2 passes, the KDE Plasma Wayland reference setup | Automated and manual test matrix |
| Table launch reliability | 95% of tables in the reference library launch without manual intervention | Reference library test suite |
| Support burden | Common failures have a diagnostic check and one-step repair | Issue tracker triage and runbook coverage |
| Legal cleanliness | 100% of distributed artifacts pass a license and content audit | Release checklist |

## 11. Related documents

- [01-requirements.md](01-requirements.md): functional, non-functional, and platform requirements derived from this problem statement.
- [02-options-research.md](02-options-research.md): landscape study and shortlist handed to the architect.
- [research/](research/): five evidence reports covering engines, frontends and management, packaging and Steam Deck, displays and cabinet I/O, and prior art and licensing.
- [03-architecture-decision.md](03-architecture-decision.md): the architect's selected stack, rationale, and tradeoffs.
- [04-delivery-plan.md](04-delivery-plan.md): phased execution plan, testing strategy, and release gates.
- [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md): GitHub Actions CI/CD, test inventory, iteration loops, and Open Tables feed signing and curation operations.
