# Requirements

- **Status:** Draft for review, aligned with [03-architecture-decision.md](03-architecture-decision.md)
- **Date:** 2026-12-18
- **Working name:** Plin
- **Depends on:** [00-problem-statement.md](00-problem-statement.md), [02-options-research.md](02-options-research.md)
- **Technical design:** [03-architecture-decision.md](03-architecture-decision.md), [04-delivery-plan.md](04-delivery-plan.md)

## 1. How to read this document

Requirements use the MoSCoW priorities: **M** (must have for the first public release), **S** (should have, expected soon after), **C** (could have, only if it fits). IDs are stable references for tests and design decisions.

The first release targets the **Visual Pinball X ecosystem** on x86_64 Linux with one pinned native VPX 10.9-line runtime. Each requirement applies to all three product profiles unless a profile override is stated:

| Profile | Reference environment |
|---|---|
| **Deck** | Steam Deck LCD or OLED running current SteamOS, handheld and docked. Gaming Mode is single-display; Desktop Mode (KDE Plasma, Wayland default, X11 selectable) is required for multi-display roles |
| **Desktop** | Linux PC, AMD/Intel/NVIDIA GPU, 1–2 displays, KDE Plasma or GNOME, X11 or Wayland session. X11 single screen is the Tier 1 multi-display reference; KDE Plasma Wayland is Tier 1 only after validation gate VG-2 |
| **Cabinet** | Dedicated x86_64 PC, 1–4 displays (playfield, backglass, DMD, topper), native X11 session as the reference, arcade controls and optional cabinet I/O, kiosk boot |

## 2. User journeys

### J1. First run on Steam Deck

1. The user installs the bundle in Desktop Mode from a supported channel (the Plin-signed Flatpak repository via Discover or CLI, or a documented one-line installer), then adds it as a non-Steam Steam shortcut for Gaming Mode.
2. The bundle launches without requiring root changes to SteamOS and verifies its runtime.
3. The setup wizard detects the display, audio output, GPU, and controllers. It proposes a handheld layout.
4. The user points the wizard at a folder containing table files (for example on a microSD card). The library scan lists playable tables and any unmet dependencies.
5. The user opens the frontend from Gaming Mode, browses with the Steam Deck controls, selects a table, and plays.
6. On a later docked session, the user can keep the single-screen handheld layout in Gaming Mode or switch to Desktop Mode to assign the external screen and internal panel as playfield/backglass roles. The assigned layout persists across undocking and redocking.

### J2. First run on a desktop with a second monitor

1. The user installs the bundle with one command and opens the management app from the application menu.
2. The wizard shows a visual map of both monitors. The user assigns the primary monitor as playfield and the second as backglass, with a live preview.
3. The user sets a controller profile and a library folder. Metadata and missing dependencies are shown per table.
4. The user launches a table from the frontend. The playfield opens fullscreen on the primary display, the backglass renders on the second display, and keyboard focus returns to the frontend on exit.

### J3. Building a cabinet

1. The maintainer installs the cabinet profile, which enables a kiosk session that starts at boot and can be managed locally or from a browser on a paired device after setup.
2. The display wizard maps playfield, backglass, DMD, and topper with rotation, resolution, and per-table overrides.
3. The input wizard detects the arcade keyboard encoder or gamepad and verifies the primary controls (flippers, start, navigation) before saving. Optional cabinet hardware such as a Pinscape plunger/nudge board or DOF outputs is enabled separately as opt-in Tier 2 with its own test and diagnostics.
4. The user imports a table pack. Each table is validated, matched to ROM, backglass, and media, and listed with its health state.
5. After a reboot, the cabinet returns to the frontend, displays keep their roles, and the last selected table can be launched from the controller.

### J4. Managing tables over time

1. The user imports new tables, updates an existing table, or removes one. The library records what belongs to each table and what was user-supplied.
2. When a ROM or backglass is missing, the table remains visible with a plain-language explanation and a link or instructions to fix it.
3. The user exports a backup. On a new machine, restoring the backup plus content paths reproduces the library, layouts, and profiles.

### J5. Recovering from a failure

1. A table fails to start or exits unexpectedly. The frontend returns cleanly and offers a concise error summary and a "diagnose" action.
2. The diagnostics report includes versions, GPU/display topology, audio devices, input devices, recent logs, and redacted settings. A repair action can re-check runtime and dependencies.

### J6. Updating the bundle

1. The bundle checks for updates on a schedule or on demand and shows release notes before installing.
2. Updates apply atomically. If an update breaks the launch path, the previous known-good runtime and frontend remain selectable.

## 3. Functional requirements

### 3.1 Installation and bootstrap

| ID | Priority | Requirement |
|---|---|---|
| FR-1.1 | M | Each supported target has one documented installation path with no manual editing of system files, Wine prefixes, or engine configuration. |
| FR-1.2 | M | Installation on SteamOS works without disabling the read-only root filesystem and survives SteamOS updates. |
| FR-1.3 | M | The installer verifies downloads with checksums or signatures and can resume or retry failed downloads. |
| FR-1.4 | M | The bundle ships no third-party ROMs, copyrighted tables, artwork, music, or other unlicensed content, and the installer does not fetch them silently. Only original or commissioned, explicitly licensed, ROM-free demo tables and themes may ship. |
| FR-1.5 | M | The installation exposes one application entry point and can be removed without leaving background services or system changes behind. |
| FR-1.6 | S | The installer detects unsupported OS versions, architectures, or missing prerequisites and explains the fix before changing the system. |
| FR-1.7 | S | Installation works offline from a pre-downloaded bundle archive, including on a cabinet with no network access. |
| FR-1.8 | C | A Flathub (or comparable app-store) listing provides automatic updates for the bundle on desktop distributions. The first release uses a Plin-signed self-hosted OSTree repository as its primary Flatpak channel (covered by FR-1.1); store listing is follow-up work. |

### 3.2 First-run setup and hardware detection

| ID | Priority | Requirement |
|---|---|---|
| FR-2.1 | M | A first-run wizard runs automatically and can be reopened from settings. It can be completed with a controller and without a terminal. |
| FR-2.2 | M | Detection reports GPU and driver, display server (X11, Wayland, gamescope), connected displays with resolution and refresh, audio outputs, and input devices. |
| FR-2.3 | M | Detection results are shown in plain language with a suggested configuration per profile; the user can override every automatic choice. |
| FR-2.4 | M | Runtime health checks verify the engine binary, graphics/audio libraries, and required data directories before first launch. |
| FR-2.5 | S | The wizard can import an existing Visual Pinball installation, table folder, or bundle backup to prefill settings. |

### 3.3 Eye-candy kiosk frontend

| ID | Priority | Requirement |
|---|---|---|
| FR-3.1 | M | The frontend is full-screen, controller-first, and usable from couch distance with readable type and clear focus states. |
| FR-3.2 | M | The library view presents table box art or wheel art, title, manufacturer/year when known, favorites, and a hero area with video or backglass preview. |
| FR-3.3 | M | Navigation supports gamepad, keyboard, and cabinet buttons with consistent confirm/back/details actions; the active mapping is visible in settings. |
| FR-3.4 | M | Launching a table shows immediate feedback, handles the transition without exposing the desktop, and returns to the same frontend selection on exit. |
| FR-3.5 | M | Tables can be filtered and sorted by title, manufacturer, year, favorites, recently played, play count, and health state. |
| FR-3.6 | M | Attract mode plays previews or cycles tables when idle on a cabinet and exits on any mapped input. |
| FR-3.7 | S | Themes are data-driven and support at least one polished default theme and a low-end/cabinet-friendly variant; users can add themes without rebuilding the app. |
| FR-3.8 | S | The frontend can run windowed or fullscreen for desktop use and on a chosen display in multi-display setups. |
| FR-3.9 | C | A screensaver/power policy avoids burn-in on OLED and plasma-style displays while idle in the frontend and cabinet. |

### 3.4 Table library and content management

| ID | Priority | Requirement |
|---|---|---|
| FR-4.1 | M | The user can add tables by selecting files or folders. Scanning is incremental and does not modify source files in place unless the user opts in. |
| FR-4.2 | M | Each library item has a manifest record with stable ID, table file path, hash, size, timestamps, detected metadata, media associations, and dependency state. VPinFE owns the library and writes the `Info`/`User` sections of `.info` plus the manifest; VPX writes only its own `VPX` section during play. Plin never writes `.info`; it reads the stable table ID and stores machine/per-table configuration deltas separately. |
| FR-4.3 | M | The manager detects and reports missing dependencies (ROM set, backglass, DMD assets, PUP/media files) per table, and can search configured content folders automatically. |
| FR-4.4 | M | The library supports removing a table from the library separately from deleting its files, and deleting always asks for confirmation with a clear list of affected files. |
| FR-4.5 | M | Metadata and media import can be automatic from providers whose terms permit it, or manual from local packs; every automatic match can be corrected. No provider databases or media dumps are bundled. Runtime provider fetch stays disabled until written permission or compliant terms exist. Community tables from sites such as VPUniverse and VPForums are manual imports or browser links only; the app never automates downloads from those sites. Original or explicitly licensed ROM-free tables may be installed automatically only through the opt-in curated Open Tables feed governed by FR-4.10 and FR-4.11. |
| FR-4.6 | M | ROMs and user-supplied assets live in user-owned content directories that can be on internal or removable storage. The library tolerates missing/offline storage and relinks when it returns. |
| FR-4.7 | S | The manager can validate a ROM set against the expectations declared by the table or PinMAME and explain mismatches. |
| FR-4.8 | M | The user can export and restore library manifests, configuration profiles, and display layouts independently of table binaries. Restoring on a machine with a different display layout relinks content paths and reports or resolves conflicts without overwriting the active configuration. |
| FR-4.9 | C | Multiple libraries or collections (for example "favorites", "kids", "tournament") can be defined without copying table files. |
| FR-4.10 | M | The app provides an opt-in Open Tables feed that lets users browse, validate, install, and update curated original or explicitly licensed ROM-free tables automatically. The feed is off by default, entries are installed at runtime and not shipped in the bundle, and the app never auto-installs on application start. Automatic installation is allowed only when the signed feed entry declares and evidences an allowed SPDX license identifier, license and evidence URLs, source and download URLs, explicit permission attestations for automation and redistribution, ROM-free status, no uncleared third-party assets, attribution, and compatibility/runtime metadata, and carries a trusted Ed25519 signature. |
| FR-4.11 | M | Feed and installer guards enforce an allowlist of `.vpx` plus text/metadata sidecars only and reject missing or unsupported SPDX license or evidence fields, failed signature verification, version rollback, duplicate IDs, prohibited or denied hosts (including VPUniverse, VPForums, and unlicensed metadata/media sources), non-HTTPS public endpoints, private-IP or redirect bypasses, path traversal, symlinks, executables or scripts, nested archives, bad checksums, and oversize payloads. Feed installs stage and activate atomically and record provenance and attribution. |

### 3.5 Runtime and table launching

| ID | Priority | Requirement |
|---|---|---|
| FR-5.1 | M | The first release ships one pinned native Visual Pinball X 10.9-line BGFX runtime, built by the project for a portable glibc baseline, with its bundled plugins. VPX 10.8.0 compatibility and Wine/Proton runtimes are follow-up work; configuration schema fields reserve space for them. |
| FR-5.2 | M | Launch configuration is generated from the effective profile and table overrides, never by asking the user to edit engine files by hand. |
| FR-5.3 | M | The launcher supervises the engine process, captures exit codes and logs, cleans up windows on crash, and returns the user to the frontend. |
| FR-5.4 | M | Per-table overrides exist for display layout, input, audio, and compatibility flags, and can be reset to inherited values. |
| FR-5.5 | S | A compatibility check can recommend a runtime or setting after a failed launch and store the change for that table. |
| FR-5.6 | M | On Steam Deck, the frontend and table launch work from Gaming Mode as a non-Steam application, and suspend/resume during play does not corrupt settings. |
| FR-5.7 | C | The runtime can be pinned per table or per collection so an engine update does not silently change behavior. |

### 3.6 Display configuration

| ID | Priority | Requirement |
|---|---|---|
| FR-6.1 | M | A visual display wizard lists every connected display with identifier, geometry, resolution, refresh rate, and rotation, and lets the user assign roles: playfield, backglass, DMD, topper, or unused. |
| FR-6.2 | M | The wizard previews which content appears on each display before saving, including a test pattern that opens and closes cleanly. |
| FR-6.3 | M | Layouts support at least playfield plus backglass and playfield plus backglass plus DMD. A fourth topper role is accepted by the configuration schema and passed to the runtime, with hardware validation tracked as Tier 2 in the first release. |
| FR-6.4 | M | Layout changes persist across reboot, display hotplug, and bundle updates, and the app warns when a previously mapped display is missing. |
| FR-6.5 | M | Sparse per-table overrides, keyed by the library's stable table ID, can change display placement, rotation, scaling, or audio; asset selection stays in the library manager. Generated VPX INI files are launch artifacts and never the source of truth. |
| FR-6.6 | M | Tier 1 display setup covers: X11 single X screen for up to three validated roles (playfield, backglass, DMD), including the SteamOS Desktop Mode Plasma X11 session, with the fourth topper role schema-supported and Tier 2 hardware validation; KDE Plasma Wayland (KWin) single display at Tier 1, with 2–3 displays conditional on validation gate VG-2 using 100% compositor scaling and generated compositor rules; and SteamOS Gaming Mode or gamescope for one display only. GNOME Wayland multi-display, gamescope multi-output, Gaming Mode multi-display, mixed-DPI cabinets, and HDR are detected and reported as unsupported in the first release with a recommended fallback. |
| FR-6.7 | S | The app can reapply a saved layout when monitors change or wake from sleep, coordinating with the desktop environment rather than fighting it. |
| FR-6.8 | C | Refresh-rate and VRR preferences can be set per display role. |

### 3.7 Input, audio, and cabinet operations

| ID | Priority | Requirement |
|---|---|---|
| FR-7.1 | M | The input mapper detects gamepads, keyboard, mice, and arcade encoders and supports mapping frontend navigation and gameplay controls with a live test screen. |
| FR-7.2 | M | Steam Deck controls work without user configuration in both handheld and docked modes, including navigating the frontend with sticks or d-pad and launching with a face button. |
| FR-7.3 | S | Raw cabinet inputs (plunger, nudge/accelerometer, illuminated buttons, and other supported USB/HID devices) can be detected, tested, and mapped; unsupported devices are listed with diagnostics. |
| FR-7.4 | M | Audio device selection supports separate outputs for game/playfield and backglass/cabinet audio where available, with a test sound and per-profile volume. |
| FR-7.5 | M | The cabinet profile supports boot-to-frontend, input lockout during setup, clean shutdown/restart, and graceful recovery after power loss. |

### 3.8 Configuration and CLI automation

| ID | Priority | Requirement |
|---|---|---|
| FR-8.1 | M | Plin's TOML configuration is the single source of truth for machine settings. It is versioned, human-readable, schema-validated, written atomically, and keeps the last valid snapshot. SQLite holds rebuildable operational state only. |
| FR-8.2 | M | The effective configuration follows a deterministic precedence: defaults, machine profile (matched by EDID fingerprint set), user preferences, table override, launch-time arguments. VPX INI files and compositor rules are generated from it at launch. |
| FR-8.3 | M | A CLI exposes the operations needed by scripts and tests: detect hardware, validate configuration, launch a table, export diagnostics, apply profile, verify runtime, backup/restore, repair, rollback, host setup plan, and Steam shortcut setup. |
| FR-8.4 | M | A test-inventory and CI contract ensures every local test target runs in GitHub Actions. Local scripts under `scripts/ci/` are the source of truth and CI invokes them, with a parity check that fails when a local test target is missing from its workflow job or the inventory. |

### 3.9 Diagnostics, repair, and updates

| ID | Priority | Requirement |
|---|---|---|
| FR-9.1 | M | The app records structured logs for installer, manager, launcher, frontend, display setup, and runtime, rotated and viewable without leaving the app. |
| FR-9.2 | M | "Export diagnostics" creates a redacted archive containing versions, hardware summary, effective configuration, and recent logs. |
| FR-9.3 | M | A repair action revalidates runtime files, dependencies, permissions, and saved layouts, and reports what it changed. |
| FR-9.4 | M | Update checks are explicit or scheduled, release notes are shown before applying, and the previous known-good version can be restored after a failed update. |
| FR-9.5 | S | In-app bug reporting can attach a diagnostics archive; telemetry is opt-in, documented, and off by default. |

## 4. Non-functional requirements

### 4.1 Performance and responsiveness

| ID | Priority | Requirement |
|---|---|---|
| NFR-1.1 | M | The frontend maintains 60 fps during navigation on the reference Steam Deck and reference cabinet PC, and remains usable at 30 fps on the minimum tier. |
| NFR-1.2 | M | Launch overhead added by the bundle is under 3 seconds on reference hardware, excluding engine and table load time. |
| NFR-1.3 | M | Bundle services and frontend together use no more than 500 MB RAM at idle on the reference cabinet configuration; the frontend suspends or exits while a table runs if memory is constrained. |
| NFR-1.4 | M | The runtime does not reduce in-game frame rate by more than 3% compared with launching the same engine and table directly on the same machine. |
| NFR-1.5 | M | Library scanning handles 1,000 tables without blocking the UI; metadata updates are incremental. |
| NFR-1.6 | S | Frontend startup completes within 5 seconds on reference hardware with a 1,000-table library. |

### 4.2 Reliability and recoverability

| ID | Priority | Requirement |
|---|---|---|
| NFR-2.1 | M | Configuration writes are atomic; a crash or power loss never leaves a partially written active config. |
| NFR-2.2 | M | Engine crashes, hangs, or display failures never leave the user on a black screen or bare desktop; a watchdog returns to the frontend or shows recovery options. |
| NFR-2.3 | M | Installation, migration, and repair operations are idempotent and safe to rerun. |
| NFR-2.4 | M | Once installed with content present, core play works offline. No runtime feature requires a network call. |
| NFR-2.5 | S | The system keeps the last known-good runtime, configuration snapshot, and display layout and can roll back automatically after repeated launch failures. |

### 4.3 Security, privacy, and least privilege

| ID | Priority | Requirement |
|---|---|---|
| NFR-3.1 | M | The bundle runs as the desktop user. Any privileged helper is narrowly scoped, optional, and documented; the default path needs no root daemon. |
| NFR-3.2 | M | Device permissions (for example udev rules for cabinet hardware) grant only the required access and are installed only when the user enables that hardware. |
| NFR-3.3 | M | No telemetry is sent without explicit opt-in. Diagnostics exports are generated locally and redact user paths, tokens, and serial numbers by default. |
| NFR-3.4 | M | Runtime and app updates are verified by signature and checksum. Imported metadata and themes are treated as untrusted data; table files and PUP `.bat` files are never executed by the manager. |
| NFR-3.5 | S | Frontend themes and scraped metadata are treated as untrusted input: HTML/script is sanitized and file paths are validated. |
| NFR-3.6 | S | Container or sandbox boundaries are used where they do not break GPU, display, audio, or input access, and are documented in the threat model. |

### 4.4 Compatibility and portability

| ID | Priority | Requirement |
|---|---|---|
| NFR-4.1 | M | Supported matrix for the first release covers SteamOS 3.9.x (Steam Deck LCD/OLED), Ubuntu 24.04 LTS, Debian 13, and Arch Linux on x86_64, with AMD, Intel, and NVIDIA GPUs. The built runtime requires no glibc newer than 2.35. |
| NFR-4.2 | M | Display tiers for the first release: Tier 1 is X11 single X screen (up to three validated roles; fourth topper role modeled, Tier 2 validation), KDE Plasma Wayland/KWin single display, KWin 2–3 displays conditional on VG-2, and SteamOS Gaming Mode/gamescope single display only. VG-2 validates the X11 and KWin multi-display paths. Hyprland/Sway and GNOME Wayland single display are best effort (Tier 2). GNOME Wayland multi-display, gamescope multi-output, Gaming Mode multi-display, mixed-DPI cabinets, and HDR are detected and reported as unsupported in the first release. |
| NFR-4.3 | M | 1–4 displays and resolutions from 1280x720 to 4K (including 16:9, 16:10, and 4:3) are accepted by the configuration model. Tier 1 testing covers a 1280x800 Steam Deck, a dual 1920x1080 desktop, and a three-display 1080p/120Hz cabinet; a fourth topper display is Tier 2 hardware validation. Cabinet displays must run at 100% compositor scaling. |
| NFR-4.4 | M | User data, library manifests, and profiles can move between machines with different display layouts and resolve conflicts explicitly. |
| NFR-4.5 | S | The bundle and its data directories tolerate case-sensitive filesystems and paths containing spaces and non-ASCII characters. |

### 4.5 Usability and accessibility

| ID | Priority | Requirement |
|---|---|---|
| NFR-5.1 | M | Every primary flow can be completed with a gamepad alone and without opening a terminal. |
| NFR-5.2 | M | Text meets WCAG 2.1 AA contrast in the default theme; focus is always visible; critical status is never conveyed by color alone. |
| NFR-5.3 | M | Error messages state what failed, the likely cause, and at least one concrete next step, in user-facing language. |
| NFR-5.4 | S | The UI is localization-ready (no concatenated translated strings, locale-aware dates/numbers) and ships English initially. |
| NFR-5.5 | S | Reduced-motion mode and adjustable animation/video autoplay are available in the frontend for accessibility and low-end hardware. |

### 4.6 Maintainability, packaging, and legal

| ID | Priority | Requirement |
|---|---|---|
| NFR-6.1 | M | The runtime is built once per release from a pinned upstream commit and locked dependencies in a pinned build environment, and one canonical signed artifact feeds all channels. Releases have checksums, signatures, and release notes. |
| NFR-6.2 | M | Automated tests run in CI for config schema/precedence/atomic recovery, golden VPX argument and INI generation, launcher supervision, Flatpak manifests, and headless hardware detection. A virtual X11 cabinet rig and a documented manual matrix cover display, GPU, audio, and input paths. |
| NFR-6.3 | M | Every distributed component has a declared license, attribution, source link, and SBOM entry. Release artifacts contain no third-party or unlicensed content and no metadata or media dumps; only original or commissioned demo assets with recorded licenses may ship. Plin code is GPL-3.0-or-later. The first release is free and non-commercial until a file-level audit clears residual old-MAME terms; no commercial activity or Steam store listing occurs before counsel clearance, and H.264/H.265 capture or distribution is gated on codec patent review. |
| NFR-6.4 | M | Documentation covers install, first-run, table import, display setup, supported hardware, backup/restore, diagnostics, and uninstall for each profile. |
| NFR-6.5 | S | Public APIs, config schemas, and theme formats are versioned with a documented deprecation policy. |

## 5. Platform-specific requirements

| Area | Deck | Desktop | Cabinet |
|---|---|---|---|
| Install | Signed Flatpak repository installed in Desktop Mode; survives SteamOS updates with no `steamos-readonly` change; non-Steam shortcut for Gaming Mode | Flatpak primary; AppImage and native packages as fallback; respects XDG directories | Native package plus optional narrow host helper on a mutable X11 distro; offline bundle supported |
| Session | Gaming Mode (single display) and Desktop Mode (KDE Plasma Wayland default, Plasma X11 selectable; suspend/resume safe) | KDE Plasma or GNOME; X11 or Wayland. X11 single screen is the Tier 1 multi-display path | Native X11 user session, auto-start kiosk, no desktop chrome |
| Displays | 1280x800 handheld or single external display in Gaming Mode; playfield/backglass role mapping in Desktop Mode (Plasma X11 Tier 1; KWin Wayland dual conditional on VG-2) | 1–2 displays, refresh/scale aware; dual-display Tier 1 on X11 and on KWin Wayland only if VG-2 passes | Up to 4 displays modeled; Tier 1 covers up to 3 (playfield, backglass, DMD), topper 4th display Tier 2 validation; X11 Tier 1; rotation, persistent roles, missing-display policy |
| Input | Steam Input and raw SDL3 gamepad; controller-first UI; suspend/resume at Tier 1 | Keyboard/mouse, standard gamepad, and HID keyboard encoders; Pinscape/plunger/nudge Tier 2 opt-in | Desktop inputs plus cabinet lockout; Pinscape/plunger/nudge and DOF Tier 2 opt-in |
| Audio | Built-in speakers, headphones, dock/TV output; suspend/resume at Tier 1 | Selectable outputs, optional split routing | Single 7.1/SSF device or split routing, low latency, per-table volume |
| Runtime | One pinned native VPX 10.9-line runtime; no Wine/Proton in R1 | One pinned native VPX 10.9-line runtime; no Wine/Proton in R1 | One pinned native VPX 10.9-line runtime; runtime rollback; per-table pinning later |
| Update | Signed OSTree/Flatpak updates; rollback; no root breakage | Signed Flatpak/native package updates; rollback | Controlled offline or signed updates; rollback; offline reinstall |

## 6. Release scope

### 6.1 Minimum lovable release (MLR)

All **M** requirements needed to deliver this end-to-end loop on the reference hardware for each profile:

1. Install the bundle and pass runtime health checks.
2. Complete first-run setup with a controller and save a display/input/audio profile.
3. Import local tables into a managed library with dependency health.
4. Browse and launch a healthy table from the frontend without seeing the desktop.
5. Run a two-display desktop setup and a three-display cabinet setup with persistent layouts.
6. Recover from a failed launch and export diagnostics.
7. Optionally enable the curated Open Tables feed to browse, validate, and install a signed ROM-free table, with tampered or denied entries rejected without partial install.

All **M** requirements are first-release scope, and none is deferred. The Open Tables feed framework and guards (FR-4.10, FR-4.11) are M scope and remain opt-in and off by default. Items marked **S** and **C** that are low risk may ship in the first release; the rest are follow-up work. Any change to scope caused by a validation gate requires a written amendment to this document and [03-architecture-decision.md](03-architecture-decision.md) before Phase 1 build work.

The first release ships one pinned native VPX 10.9-line runtime. VPX 10.8.0 compatibility, Wine/Proton fallbacks, and per-table/collection runtime pinning are follow-up work.

### 6.2 Follow-up releases

- Compatibility recommendations, a VPX 10.8.0 adapter, optional Wine/Proton fallback, and per-table/collection runtime pinning (FR-5.5, FR-5.7).
- Expanded Open Tables curation volume, contributor submission tooling, and additional signed entries beyond the first curated set; the feed mechanism, guards, and provenance ship in the first release under FR-4.10 and FR-4.11.
- Full raw cabinet I/O mapping, hardware tier promotion, and wider theme ecosystem beyond the default pair (FR-7.3 and theme expansion; baseline FR-3.7 ships with the first release).
- ROM validation explanations, collections, and per-role refresh/VRR preferences (FR-4.7, FR-4.9, FR-6.8).
- Flathub listing, Distrobox recipe, optional appliance image, and broader distro support (FR-1.8 and packaging follow-ups without a separate functional requirement).
- OLED/plasma burn-in screensaver and idle power policy (FR-3.9).
- In-app bug reporting with opt-in telemetry and diagnostics attachment (FR-9.5).
- Steam store listing and any commercial licensing path, only after counsel clearance of old-MAME residues and Steamworks/GPL questions.

## 7. Acceptance scenarios

These scenarios become end-to-end tests on the reference hardware and are the release gate for the MLR.

| ID | Scenario | Pass condition |
|---|---|---|
| AC-1 | Clean Steam Deck install and handheld launch | A user installs, completes the wizard, imports tables, launches from Gaming Mode, and exits back to the frontend without a terminal or manual config edit |
| AC-2 | Docked Steam Deck | Gaming Mode shows one display and explains the limitation. In Desktop Mode, connecting an external display lets the user use a single external display or assign playfield/backglass roles according to the display tier; the choice persists after undocking and redocking |
| AC-3 | Desktop dual-display | On X11 single screen (Tier 1) and, if validation gate VG-2 passes, on KDE Plasma Wayland (Tier 1, 100% scaling, generated compositor rules), playfield opens fullscreen on display 1 and backglass on display 2; focus returns to the frontend within 5 seconds on exit. GNOME Wayland multi-display reports the limitation instead of failing silently |
| AC-4 | Three-display cabinet | Playfield, backglass, and DMD are assigned, persisted across reboot, and per-table overrides survive a table update |
| AC-5 | Missing dependency | Importing a table with a missing ROM keeps the table visible with a clear, actionable health state; adding the ROM resolves it without re-import |
| AC-6 | Engine crash | Killing the engine process during launch returns to the frontend within 5 seconds with an error summary and a diagnostics option |
| AC-7 | Config corruption | Replacing an active config with invalid or truncated data falls back to the last valid snapshot and tells the user |
| AC-8 | Offline play | After setup, disconnecting the network does not block browsing, launching, or changing display/input profiles |
| AC-9 | Update and rollback | A failed update leaves the prior runtime selectable and restores it within one action |
| AC-10 | Legal audit | A release artifact contains no third-party or unlicensed content and no metadata/media dumps; it includes the full component license inventory, SBOM, notices, and source links, with counsel sign-off recorded |
| AC-11 | Backup and machine migration | Exporting a library backup plus Plin config/profile snapshot on machine A and restoring it on machine B with a different display layout relinks content paths, reports or resolves conflicts without overwriting machine B's active configuration, and launches a table successfully |
| AC-12 | Open Tables feed safety | A local fixture feed installs a valid signed ROM-free entry carrying an SPDX license identifier, license and evidence URLs, and permission attestations for automation, redistribution, ROM-free status, and cleared third-party assets into staging using only the `.vpx` plus text/metadata sidecar payload allowlist, then activates it atomically with provenance and attribution. Tampered manifests, missing or unsupported SPDX license or evidence fields, missing permission attestations, failed signatures, denied hosts, non-HTTPS or private-IP or redirect bypasses, path traversal, symlinks, executables or scripts, nested archives, payload types outside the `.vpx` plus text/metadata sidecar allowlist, bad checksums, oversize payloads, duplicate IDs, and version rollbacks are rejected with no partial install and no `.info` writes by Plin |

## 8. Assumptions, dependencies, and validation gates

**Assumptions**

- The first release ships one pinned native Visual Pinball X 10.9-line runtime built by the project for a glibc 2.35 baseline. VPX 10.8.0 compatibility, Wine/Proton, and runtime switching are follow-up work and are not required for the MLR path.
- Metadata providers are integrated only where written permission or compliant terms exist; otherwise metadata/media import is manual from user-supplied packs. Sites that prohibit automation are linked for human clicks only. The opt-in Open Tables feed is off by default and can install only original or explicitly licensed ROM-free tables whose signed entries declare and evidence permissions; it never scrapes community sites or unlicensed metadata/media sources.
- SteamOS does not provide a privileged package installation path we can rely on, so Deck and desktop installation works at user scope. Cabinet host integration uses a separate, explicitly invoked helper.
- The first release is free and non-commercial, distributed from Plin-signed channels. A file-level license audit and counsel review are release prerequisites for any broader distribution, paid activity, or Steam listing.

**Dependencies**

- Upstream VPX 10.9 buildability, plugin quality, and backward compatibility.
- VPinFE 3.0.0 stability, Chromium packaging, and patch maintenance.
- Frontend/theme and metadata provider terms.
- Steam Input/SteamOS behavior in Gaming Mode, which can change between SteamOS releases.
- Hardware availability for the test matrix (Steam Deck LCD/OLED, AMD/Intel/NVIDIA desktops, multi-display cabinet).

**Resolved by the architecture** ([03-architecture-decision.md](03-architecture-decision.md) §11)

1. **Frontend strategy:** VPinFE 3.0.0 pinned with a Plin theme, bridge extension, and thin patch series. ES-DE plus VPX Manager is a timeboxed fallback only if validation gate VG-3 fails.
2. **Wayland multi-display:** X11 single screen is the Tier 1 cabinet path. KDE Plasma Wayland (KWin) is a gated Tier 1 target for 1–3 displays. Gamescope and Gaming Mode are single-display only. GNOME Wayland multi-display is unsupported and detected.
3. **Cabinet outputs:** Playfield, backglass, DMD/ScoreView, and topper use native 10.9 plugins. B2S is best effort; PUP, DOF, real DMDs, and Pinscape-class hardware are opt-in Tier 2 features with explicit health states.
4. **Packaging:** Signed Flatpak repository for Deck and desktop, native package plus narrow host helper for X11 cabinets, AppImage as fallback. Docker is limited to builds, CI, and test fixtures.
5. **ROM validation:** `vpxtool` extracts the ROM name and Plin compares it with configured ROM folders; no ROMs or copyrighted data are shipped or parsed beyond table metadata. Detailed mismatch explanations are follow-up (FR-4.7).
6. **Reference hardware and ownership:** Defined in [04-delivery-plan.md](04-delivery-plan.md) §12; QA lead owns the lab inventory, starting in Phase 0.
7. **Open Tables feed:** Opt-in, off-by-default curated feed owned by `plin-open-tables` with an Ed25519-signed canonical JSON manifest, declared/evidenced license and permissions, guarded staged atomic install, and provenance. It never writes `.info`; VPinFE imports staged tables and writes `.info`. Production public keys are committed, the production private key stays offline outside the repo, and CI uses committed test keys only. See [03-architecture-decision.md](03-architecture-decision.md) §8.1 and [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md).

**Validation gates that can still change scope** ([03-architecture-decision.md](03-architecture-decision.md) §12)

- VG-1: VPX 10.9 builds at glibc 2.35 and runs on SteamOS, Ubuntu 24.04, and Debian 13.
- VG-2: X11 and KWin Wayland multi-display placement, focus return, hotplug, and frame pacing pass. If KWin fails, AC-3 and FR-6.6 are amended before Phase 1.
- VG-3: VPinFE pinning, patch boundary, controller navigation, memory, and startup budgets pass. Fallback is a timeboxed ES-DE plus VPX Manager or VPinFE headless decision, recorded before Phase 1 build work.
- VG-4: Flatpak GPU/audio/input/table-folder access, Gaming Mode shortcut, frame delta, and native cabinet helper install/uninstall pass.
- VG-5: INI flag semantics, `.info` concurrency, config corruption recovery, and crash cleanup pass.
- VG-6: Counsel position, provider permissions, Open Tables curation policy and evidence checklist, signing key custody, demo/theme licenses, and preliminary trademark clearance.
- VG-7: Deck controls, suspend/resume, audio routing, basic Pinscape input, and DOF safety pass.

## 9. Related documents

- [00-problem-statement.md](00-problem-statement.md)
- [02-options-research.md](02-options-research.md)
- [03-architecture-decision.md](03-architecture-decision.md)
- [04-delivery-plan.md](04-delivery-plan.md)
- [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md)
- [docs/research/](research/) for the full evidence reports
