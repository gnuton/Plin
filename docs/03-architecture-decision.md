# Architecture Decision Document

- **Status:** Decided, binding for Phase 0 and Phase 1 subject to the validation gates in §12
- **Date:** 2026-12-18
- **Product:** Plin (working name), Linux virtual pinball bundle
- **Depends on:** [00-problem-statement.md](00-problem-statement.md), [01-requirements.md](01-requirements.md), [research notes](research/)
- **Companion:** [04-delivery-plan.md](04-delivery-plan.md)
- **CI/CD and verification:** [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md)

Facts below cite `[research NN §...]`; decisions are labeled **Decision** and are not research findings.

## 1. Decision summary

| # | Area | Decision |
|---|---|---|
| 1 | Runtime core | Native Visual Pinball X 10.9-line BGFX with bundled plugins, built by Plin from a pinned upstream commit in a pinned glibc 2.35 build container, with bundled/static C++ runtime. One pinned runtime per release. No VPX 10.8.0 and no Wine/Proton runtime in the first release. |
| 2 | Frontend and library | Adopt VPinFE 3.0.0 (MIT), full build with pinned Chromium, as the frontend and table-library manager. Keep a small Plin patch series, one Plin theme, and a Plin bridge extension. VPinFE owns the library and writes `.info` `Info`/`User` fields plus the manifest; VPX writes only its own `VPX` section during play. Plin owns launch, machine config, and VPX settings generation. |
| 3 | Backend and control UI | Rust workspace (`plin` CLI, `plind` daemon/supervisor, display helper, host helper) exposing a loopback HTTP/JSON + SSE API on `127.0.0.1` and a Unix socket. Setup/control UI is a TypeScript/Svelte web app served locally and rendered in the same pinned Chromium. Tauri is rejected. |
| 4 | Displays and hardware | Plin TOML config is the single machine-config source of truth. Profiles match EDID fingerprint sets. X11 single-X-screen is Tier 1 for up to three validated roles (playfield, backglass, DMD) plus a schema-supported fourth topper role with Tier 2 hardware validation, including cabinets and the SteamOS Desktop Mode Plasma X11 session. KDE KWin Wayland single display is Tier 1; KWin multi-display is Tier 1 only after validation gate VG-2. gamescope/Gaming Mode is Tier 1 for a single display only. |
| 5 | Packaging | Flatpak (signed self-hosted OSTree repo plus self-contained offline OSTree USB or native bundles) is primary for Steam Deck/SteamOS and desktop. Native package (`deb`/`rpm`/Arch) plus optional host helper is primary for X11 cabinets. AppImage is offline/portable fallback. Docker is for build, CI, and test fixtures only. |
| 6 | Security and legal | User-scope execution, narrow optional host helper, no default LAN exposure, no telemetry, signed verifiable updates, content-free distribution. An opt-in, off-by-default curated Open Tables feed may install only original or explicitly licensed ROM-free tables with declared/evidenced permissions and a trusted Ed25519 signature. Plin code is GPL-3.0-or-later. Free/non-commercial distribution until a file-level old-MAME license audit clears anything else. No Steam store listing in the first release. |
| 7 | Delivery | Phase 0 hands-on validation gates, then walking skeleton (Phase 1), MLR beta (Phase 2), hardened 1.0 (Phase 3), and follow-ups (Phase 4). The current execution cycle is a scoped walking skeleton with fresh review loops that does not close Phase 0; see [04-delivery-plan.md](04-delivery-plan.md). |
| 8 | Open Tables feed | Opt-in, off-by-default curated signed feed owned by `plin-open-tables` for original or explicitly licensed ROM-free tables. Entries declare and evidence license, automation, redistribution, ROM-free status, and cleared third-party assets; Ed25519 signature and FR-4.11 guards gate staged atomic install with provenance and attribution. Community sites remain manual links and imports. Never writes `.info`. |
| 9 | CI/CD and iteration loops | Public GitHub repository `https://github.com/gnuton/Plin.git`; GitHub Actions CI on push/PR and release on tags `v*` plus `workflow_dispatch` with `dry_run` defaulting to `true`. Local scripts are the test source of truth and the test inventory ensures every local test target runs in Actions. Committed production public keys and clearly labeled non-production test keys only; production private keys stay offline outside the repo. |

## 2. Decision drivers

| Driver | Evidence |
|---|---|
| Native VPX 10.9 is the only core that plays VPX tables with the unified Linux plugin stack | 10.9.0 Beta 2 (2026-12-12) ships Linux x64 with 17 plugins (PinMAME, B2S, PUP, DOF, FlexDMD, DMDUtil, Serum, VNI, AltSound, etc.) [research 01 §1, §3.1.1, §3.1.3] (https://github.com/vpinball/vpinball/releases/tag/v10.9.0-7328-01908a0fb). 10.8.0 (2025-01-29) is the latest final, with older GL standalone Linux assets without the unified plugin architecture; 10.8.1 tags have no durable assets [research 01 §3.1.1]. |
| Official 10.9 Linux binary is not portable to target distros | Official `linux-x64` requires `GLIBC_2.43` and `GLIBCXX_3.4.32`; builds use `ubuntu-26.04`. Targets include SteamOS, Ubuntu 24.04 (glibc 2.39), Debian 13 (glibc 2.41) [research 01 §3.1.3]. Third-party fork `superhac/vpinball` requires `GLIBC_2.38` but is a 0-star rolling fork with frequent releases [research 01 §3.1.3]. |
| 10.9 is beta, so runtime version control is a product feature | Plugin API is a preview; B2S is far from feature complete; PUP is partial; DOF is an AI-assisted preliminary port; 10.9 changes settings paths, INI keys, and input/display migration [research 01 §1, §3.1.5, §4.1; research 04 §2, §5]. |
| VPinFE is the broadest open-source pinball frontend/manager, with known youth risk | VPinFE 3.0.0 (2026-12-14, MIT) has multi-window HTML/CSS/JS themes, Manager, VPS/VPinMediaDB enrichment, backups, extensions, HTTP API (marked unstable), `--headless`, VPX 10.8/10.9 support, Chromium dependency [research 02 §1, §2.1, §3.1] (https://github.com/vpinfe/vpinfe). |
| Packaging must respect SteamOS immutability and Flatpak limits | SteamOS root is read-only, pacman installs can be wiped, Valve recommends Flatpak; Flatpak cannot install host udev rules or systemd units and cannot position Wayland windows [research 03 §1.2, §3.1.1, §3.5]. |
| Multi-display reliability differs by display server | VPX opens separate windows per role; pure Wayland clients cannot position themselves; KWin needs rules (Force Screen rule broken on Wayland), GNOME/Mutter lacks placement rules; gamescope is single-output; X11 single X screen with RandR is deterministic [research 03 §3.2.1; research 04 §3.1–§3.3] (https://bugs.kde.org/show_bug.cgi?id=483503). |
| Licensing and content boundaries are hard constraints | VPX and PinMAME mix GPLv3+/BSD-3 with old MAME-like non-commercial terms; the upstream B2S Server is old MAME-like and the native plugin licence needs audit; VPS DB and VPinMediaDB declare no license; VPUniverse forbids bots/download automation; ROMs are user-supplied [research 01 §3.8; research 05 §4.1–§4.2] (https://vpuniverse.com/terms). |
| Product budgets demand low overhead and recoverability | Launch overhead <3 s, idle memory <=500 MB, in-game frame delta <=3%, crash return <=5 s, offline play, atomic config, rollback [00 §8; 01 §4]. |

## 3. Options considered and rejected

### 3.1 Runtime

| Option | Verdict | Reason |
|---|---|---|
| VPX 10.9 pinned source build in old-glibc container | **Chosen** | Only path that satisfies portability, plugin stack, provenance, and reproducible SBOM. |
| Official 10.9 Beta 2 Linux tarball | Rejected as shipped binary | Requires GLIBC 2.43, fails Ubuntu 24.04/Debian 13/SteamOS-class glibc [research 01 §3.1.3]. |
| `superhac` fork tarball | Rejected as shipping artifact | Lower glibc (2.38) is insufficient provenance: personal fork, 0 stars, several releases per day [research 01 §3.1.3]. Usable only as a Phase 0 diagnostic comparison. |
| VPX 10.8.0 as first release | Rejected | Latest final, but Linux assets are old GL standalone without unified plugins, so multi-display/backglass/DMD integration differs and doubles adapters [research 01 §3.1.1, §3.1.3]. Compatibility disabled in R1; revisit in Phase 4. |
| Wine/Proton VPX fallback in first release | Rejected | Community-only, COM/.NET/VBScript prefix engineering, unverified multi-display, conflicts with FR-5.5 follow-up scope and support budget [research 01 §3.2; research 03 §3.4]. |
| VPE, Future Pinball/BAM, Pinball FX, Zaccaria | Rejected as core | VPE player not generally usable and Windows input path; Future Pinball BAM fails under Wine; commercial engines cannot be bundled [research 01 §2, §3.3–§3.6]. |

### 3.2 Frontend, manager, and UI stack

| Option | Verdict | Reason |
|---|---|---|
| VPinFE 3.0.0 + Plin theme/patch/extension | **Chosen** | Covers eye-candy multi-window themes, library manager, media/dependencies, backups, controller nav, remote Manager, `.info` schema 3; MIT allows pinning and patching [research 02 §2.1, §3.4]. |
| Custom frontend/manager | Rejected | Duplicates theme engine, media pipeline, library manager, and focus handling; high effort against a moving VPX ecosystem [research 02 §4.5, §5.1]. |
| ES-DE 3.5 + VPX Manager for ES-DE | Rejected as primary; Phase 0 fallback | Mature ES-DE, but two-process focus choreography, Linux manager beta/macOS-first, no unified API [research 02 §2.1]. Timeboxed fallback only if VG-3 fails. |
| VPX 10.9 built-in frontend | Rejected as primary | Beta, VPX-only, data-only YAML themes, no manager backend, no cross-app entries [research 02 §2.2]. |
| PinReady, PinballUX, OpenBox, vPinOps, LaunchBox Linux, PinUp/PinballX | Rejected as base | PinReady is GPL configurator with no manager/API and auto-install from a personal fork; PinballUX scope small; OpenBox AGPL and not pinball-aware; vPinOps closed; LaunchBox not available until 2027; PinUp/PinballX Windows-first [research 02 §2.1–§2.3, §5.1]. |
| Tauri (WebKitGTK) | Rejected for Plin UI and frontend | WebKitGTK video codec, GPU/DMABUF, and multi-window/focus weaknesses on Linux; VPinFE already uses Chromium [research 02 §4.5]. |
| Python/PyQt or Electron for Plin control UI | Rejected | PyQt adds heavy native deps and weaker web theming; Electron duplicates the Chromium already shipped for VPinFE; Rust daemon + web UI keeps one core binary and one Chromium runtime. |

### 3.3 Packaging and display

| Option | Verdict | Reason |
|---|---|---|
| Flatpak + native host helper | **Chosen** for Deck/desktop | Valve-recommended, survives SteamOS updates, signed delta updates, sandbox; host helper covers udev/systemd/display files outside sandbox [research 03 §1.2, §3.1.1, §3.5]. |
| Docker/Podman runtime | Rejected as production runtime | Root daemon/security surface, host device/socket plumbing, SteamOS lacks Docker; useful for CI and virtual-cab tests [research 03 §4; research 05 §1]. |
| Distrobox | Optional only | Preinstalled on SteamOS 3.5+, shares host devices, not a sandbox, breakage risk across OS updates [research 03 §2.1, §3.5]. Documented power-user recipe, not a default channel. |
| Steam store release | Deferred | Steamworks SDK/copyleft and old-MAME compatibility risk; non-Steam shortcut covers Deck [research 05 §4.3] (https://partner.steamgames.com/doc/sdk/uploading/distributing_opensource). |
| Wayland-only multi-display cabinet | Rejected | Pure Wayland placement depends on compositor rules; GNOME has none; mixed DPI breaks; X11 is deterministic [research 04 §3.1–§3.2]. |

## 4. Chosen architecture

### 4.1 Component diagram

```mermaid
flowchart LR
  subgraph Session["User session"]
    FE["VPinFE 3.0.0 pinned (full Chromium)<br/>frontend windows + Manager UI"]
    BR["vpinfe-plin-bridge extension"]
    UI["Plin Setup/Control UI<br/>Svelte in pinned Chromium"]
  end
  subgraph Plin["Plin user-scope components"]
    CLI["plin CLI"]
    API["plind daemon<br/>HTTP/JSON + SSE on loopback + Unix socket"]
    CFG[("config.toml<br/>+ atomic snapshots")]
    STATE[("SQLite state, run history, logs")]
    LAUNCH["Launch coordinator + supervisor"]
    DISP["plin-display helper"]
    RUNTIME[("Runtime store<br/>pinned VPX 10.9 builds + manifests")]
    VPXTOOL["vpxtool CLI (pinned)"]
    FEED["plin-open-tables<br/>signed feed verify, guards, staged install, provenance"]
  end
  subgraph Host["Native/host integration (optional)"]
    HH["plin-host-helper<br/>udev, systemd user units, X11 session"]
  end
  subgraph Exec["Runtime and OS"]
    VPX["VPinballX_BGFX + bundled plugins<br/>PinMAME/B2S/FlexDMD/PUP/DOF/DMD/..."]
    COMP["X11 / KWin / Hyprland / Sway / gamescope"]
    AUD["PipeWire/PulseAudio + SDL3 input"]
  end
  FE -->|external launcher command| CLI
  BR <-->|Unix socket events| API
  UI --> API
  CLI --> API
  CLI -->|headless direct| LAUNCH
  CLI -->|headless direct| FEED
  API --> CFG
  API --> STATE
  API --> FEED
  API --> LAUNCH
  FEED -->|provenance and attribution records| STATE
  FEED -->|verified staged intake, no .info writes| FE
  LAUNCH --> DISP
  LAUNCH --> RUNTIME
  LAUNCH --> VPXTOOL
  LAUNCH -->|generated INI, env, spawn| VPX
  DISP --> COMP
  VPX --> COMP
  VPX --> AUD
  HH -.->|one-shot privileged setup| CFG
  HH -.->|install generated session/udev files| COMP
```

### 4.2 Components and responsibilities

| Component | Technology | Owns | Does not own |
|---|---|---|---|
| `plin` CLI | Rust, same core crates as daemon | `detect`, `validate-config`, `launch`, `diagnostics export`, `profile apply`, `backup/restore`, `repair`, `update/rollback`, `runtime verify`, `host-plan`, `steam-shortcut`, `feed list/validate/install/update`; works with daemon or directly headless | Library scan/metadata, VPX physics |
| `plind` daemon | Rust, user process; single instance lock; systemd user unit on native, on-demand in Flatpak | Config store, profile resolution, runtime registry/health, launch state machine, watchdog, logging, local API/SSE, job runner, update/rollback, diagnostics redaction, Open Tables feed API endpoints, job runner, and provenance records | Frontend rendering, feed manifest/signature/guard logic (delegated to `plin-open-tables`), table metadata editing, engine rendering |
| `plin-open-tables` | Rust crate used by CLI, daemon, UI API, and tests | Open Tables manifest schema and parsing, Ed25519 signature verification against committed public keys, curation-policy validation, host/URL/IP/redirect and payload guards, guarded HTTPS download to staging, SHA-256/size verification, atomic activation and rollback, provenance and attribution records | `.info` writes (VPinFE library manager writes it when importing a staged table), engine execution, metadata/media scraping, production signing key custody |
| `plin-display` helper | Rust binary invoked by `plind` | Session/compositor detection, EDID fingerprints, display inventory, test patterns, generated window/display artifacts, pre-launch placement, focus lease and restore, cleanup of stray windows | Persistent host system files (delegated to host helper) |
| `plin-host-helper` | Small Rust binary + packaged units/templates; optional, native installs only, invoked with explicit privilege | One-shot idempotent install/remove of udev rules, systemd user/system units, X11 kiosk session/autostart, compose include snippets, desktop entry; prints exact changes; never runs as a daemon | Runtime privilege, network, arbitrary shell |
| Plin control UI | TypeScript/Svelte SPA served by `plind`, rendered in pinned Chromium | Setup wizard, display role/test-pattern UI, controller/audio test, per-table overrides, Open Tables feed opt-in browser/validate/install/update with provenance display, diagnostics, update/rollback, host-helper instructions; gamepad navigation via Gamepad API | Table metadata/media management, `.info` writes |
| `vpinfe-plin-bridge` | VPinFE Python extension + small patch series in `plin-vpinfe` | Registers `plin launch <table-id>` as external launcher, hides/restores frontend windows on plind events, exposes active table ID, blocks VPinFE VPX/compositor and admin writes during launch | Launch logic, machine config |
| `vpxtool` (pinned) | Apache-2.0 CLI | `.vpx`/`.vpz` inspection, ROM name extraction, script extraction/audit, pack conversion | Runtime config writes, ROM-file presence checks |
| Pinned runtime `VPinballX_BGFX` 10.9.x | Built from pinned upstream source + plugins | Table simulation, B2S/DMD/PinMAME/PUP/DOF rendering through its plugins; writes engine files (NVRAM/cfg), per-run logs, and its own `VPX` section of `.info` during play | Global/machine configuration authority, `Info`/`User` fields |

### 4.3 Configuration authority matrix

| Artifact / data | Sole writer | Readers | Rule |
|---|---|---|---|
| `.info` in table folder: `Info`/`User` fields and manifest | VPinFE Manager | VPX, Plin read-only | Multi-writer hazard is documented [research 02 §3.1]. Plin never writes `.info`; bridge asks VPinFE to assign stable IDs; section-preserving concurrent writes with VPX are verified in VG-5. |
| `.info` in table folder: `VPX` section | VPX runtime | VPinFE, Plin read-only | VPX updates only its own section and never creates the file [research 02 §3.1]; VG-5 runs a 20-cycle concurrency test. |
| Table files, media, ROMs, library backups | VPinFE Manager | Plin read-only; VPX reads table assets and writes engine NVRAM/cfg | Library path is user-owned; Plin stores machine deltas keyed by stable table ID. |
| Plin `config.toml`, table override deltas, profile snapshots | `plind` | CLI, UI, display helper, host helper | Atomic write, schema validation, previous snapshot kept; no other tool writes it. |
| `VPinballX.ini` and table launch INI | `plind` generated tree (adapter) | VPX via `-Ini`/`-TableIni` | Generated per launch under `$XDG_DATA_HOME/plin/generated/`; engine-side edits are captured and discarded on next launch. VPinFE VPX writer disabled. |
| Compositor rules and X11 layout script | `plin-display` generated file; `plin-host-helper` installs include | KWin/Hyprland/Sway/X11 | VPinFE rule writer disabled; one include file contains frontend + VPX window rules. |
| Runtime binaries | `plind` runtime installer | Launch coordinator, health checks | Installed into `$XDG_DATA_HOME/plin/runtimes/<runtime-id>/`; manifest + signature + SHA-256 verified. |
| Engine NVRAM, PinMAME cfg, high scores | VPX | VPinFE/Plin read | Stay in table folders per VPX FileLayout; Plin never edits them. |

### 4.4 Process model and launch lifecycle

- One `plind` per user; Unix socket `$XDG_RUNTIME_DIR/plin/plind.sock` (mode 0600) plus loopback HTTP with random per-session bearer token. CLI uses the socket; web UI is same-origin. No LAN listener unless user explicitly enables a pairing-protected remote mode.
- VPX runs in a dedicated process group/cgroup scope per launch, child of launch supervisor. Supervisor tracks PID, window titles, log file, exit code, timeout.
- State machine: `IDLE -> PREFLIGHT -> PREPARE -> LAUNCH -> RUNNING -> CLEANUP -> RETURN`, with `ABORT` from any state. Single active launch lock; concurrent requests queue or reject with typed error.

Launch sequence:

1. VPinFE invokes `plin launch --table-id <id>` (or UI/CLI calls API). Bridge pauses Manager writes and records selected table ID.
2. Preflight: resolve table path from VPinFE `.info`/manifest read-only, run `vpxtool` checks (file readable, script presence, extract ROM name), compare the ROM name with configured ROM folders, verify runtime manifest/hash, match display profile by connected EDID fingerprint set.
3. Snapshot active config; resolve precedence defaults -> machine profile -> user preferences -> table override -> launch arguments. Invalid or missing machine/table overrides fail with an actionable health error (FR-5.3, NFR-5.3); missing ROMs surface as a dependency health error (AC-5).
4. Generate artifacts: per-runtime `VPinballX.ini`, per-table delta INI, env (`KWIN_DRM_NO_DIRECT_SCANOUT=1`, `KWIN_WAYLAND_SUPPORT_COMMIT_TIMING_V1=0` for KWin when required; Hyprland equivalents), compositor rule include, validation report.
5. Prepare session: request bridge to hide/minimize frontend windows, inhibit screen lock/idle/suspend (portal or desktop API), apply audio routing, arm DOF all-off watchdog if DOF enabled.
6. Launch via display helper: set working dir, env, DISPLAY/WAYLAND_DISPLAY, run `VPinballX_BGFX -Play <table> -Ini <generated> -TableIni <generated>` (exact flag semantics verified in VG-5). Watch for process exit, first window, focus timeout.
7. Running: refocus playfield if auxiliary window steals focus; keep frontend suppressed; capture logs and exit status; power/suspend events logged.
8. Cleanup: terminate process group (`SIGTERM`, grace 5 s, then `SIGKILL`), close stray VPX windows, DOF all-off, clear transient files, restore audio state, restore frontend windows and selection via bridge.
9. Return result to VPinFE. On crash/hang, return to frontend within 5 s with concise error summary and actions (retry, diagnose, switch profile) (AC-6). After repeated failures (threshold 2, configurable), restore last known-good config snapshot and notify (NFR-2.5).

## 5. Data and configuration model

**Directories (XDG, re-mapped in Flatpak):** `$XDG_CONFIG_HOME/plin/config.toml`; `$XDG_DATA_HOME/plin/{runtimes,generated,backups,exports,logs,feed}`; `$XDG_STATE_HOME/plin/state.db`; `$XDG_RUNTIME_DIR/plin/` sockets and locks. Tables and ROMs remain in user-owned folders (internal/removable) selected through portal or explicit paths. Feed staging, activated entries, and provenance live under `$XDG_DATA_HOME/plin/feed/`.

**Rules:** source of truth is versioned TOML with JSON Schema generated from Rust types; every write is temp file + fsync + rename, retaining last valid snapshot; corruption falls back to snapshot and tells user (AC-7). SQLite holds operational history/index cache only and can be rebuilt. Portable media/ROMs stay in table folders per VPX FileLayout [research 02 §3.1; research 04 §4.2].

```toml
schema = 1
[runtime]
id = "vpx-10.9.0-7328-plin.1"   # exact pinned build from runtime manifest
adapter = "vpx109"
[preferences]
default_profile = "cabinet"
require_scale_1 = true
telemetry = false

[profiles.deck_handheld]
match_displays = ["edid:sha256:d1c0..."]  # sorted set match, order-independent
[[profiles.deck_handheld.displays]]
id = "edid:sha256:d1c0..."
connector_hint = "eDP-1"
role = "playfield"                       # playfield|backglass|dmd|topper|unused
mode = { width = 1280, height = 800, refresh = 60, depth = 32 }
fullscreen = "borderless"
scale = 1.0
os_rotation = "normal"
render_rotation = 0

[profiles.cabinet]
match_displays = ["edid:sha256:p1...", "edid:sha256:bg...", "edid:sha256:dmd..."]
[[profiles.cabinet.displays]]
id = "edid:sha256:p1..."
connector_hint = "DP-1"
role = "playfield"
mode = { width = 1080, height = 1920, refresh = 120, depth = 32 }
os_rotation = "normal"
render_rotation = 90
fullscreen = "borderless"
scale = 1.0
[[profiles.cabinet.displays]]
id = "edid:sha256:bg..."
connector_hint = "HDMI-A-1"
role = "backglass"
mode = { width = 1920, height = 1080, refresh = 60, depth = 32 }
fullscreen = "borderless"
output_mode = "floating"                  # disabled|floating|embedded
[[profiles.cabinet.displays]]
id = "edid:sha256:dmd..."
role = "dmd"
mode = { width = 1024, height = 768, refresh = 60, depth = 32 }
fullscreen = "windowed"
output_mode = "floating"
rect = { x = 148, y = 64, width = 728, height = 640 }  # output-local physical px
scale = 1.0
[profiles.cabinet.audio]
playfield_sink = "alsa_output.usb-xxx.analog-surround-71"
backglass_sink = "alsa_output.usb-xxx.analog-surround-71"
playfield_mode = "ssf"                   # stereo|rear|surround|6ch|ssf|front_right
haptic_sink = ""
volume = { playfield = 100, backglass = 100, haptic = 100 }
[profiles.cabinet.input]
controller_profile = "standard-gamepad"  # Tier 1: standard-gamepad|deck-steam-input|keyboard-encoder
use_steam_input = false
# Tier 2 opt-in: controller_profile = "pinscape-pico-opd"; nudge = { sensor = "opd", cabinet_weight_kg = 90 }
[profiles.cabinet.dof]
enabled = false                          # opt-in beta only
config_dir = "$XDG_DATA_HOME/VPinballX/10.9/directoutputconfig"
safety_all_off_on_exit = true

# Sparse per-table machine deltas, keyed by VPinFE stable table ID
[profiles.cabinet.tables."vps:1234"]
dmd = { rect = { x = 200, y = 100, width = 624, height = 480 }, rotation = 0 }
audio = { backglass_volume = 85 }
pup = { option_dir = "PuP-Pack_Options/Option 2 - FullDMD on Backglass" }
```

**Display identity and overrides:** identity is SHA-256 of EDID base block (fallback EDID blob hash) stored alongside connector hint; connector names can drift across boots [research 04 §3.5]. Profile matching uses the sorted set of connected fingerprints with fallback flow that opens an identify/test-card wizard and never depends on enumeration order. Geometry is stored output-local; global coordinates and 10.9 INI keys are computed by the adapter. OS rotation and VPX render rotation are stored separately to prevent double rotation [research 04 §3.4]. Per-table overrides contain only deltas; missing display roles fall back per profile policy (playfield to primary, auxiliary disabled with warning) [01 FR-6.4].

**Generated artifacts:** complete per-runtime INI (`-Ini`), per-table delta INI (`-TableIni`), KWin/Hyprland/Sway rule include, optional X11 xrandr layout script (cabinet `manage_outputs = true`), env file, and validation report. Mapping between semantic fields and raw INI keys lives only in the adapter (10.9 keys `[Player] PlayfieldDisplay`, `[Backglass] ...`, `[ScoreView] ...`, audio device keys, plugin enables) [research 04 §4.2; research 01 §3.1.4]. For frontend windows, the bridge reads the active Plin profile and passes the selected frontend display or generated VPinFE screen config to VPinFE before launch; VPinFE's own VPX and compositor-rule writers stay disabled so Plin remains the only writer of placement artifacts.

## 6. Runtime build and version strategy

- **Pinned source:** upstream `vpinball/vpinball` tag `v10.9.0-7328-01908a0fb` (Beta 2) as baseline, or a later upstream commit only by recorded decision after VG-1. Pin commit SHA, submodule/dependency lock, and any patch files in `runtime/`. No third-party fork binary ships.
- **Build baseline: glibc 2.35**, built in a digest-pinned Ubuntu 22.04 container with pinned compiler/toolchain (and pinned CMake/Ninja and bundled dependency sources). C++ runtime (`libstdc++`, `libgcc_s`) is statically linked where possible or bundled inside the runtime directory with RPATH; no dependency on host `GLIBCXX_3.4.32`. CI fails any ELF whose required `GLIBC_*` exceeds 2.35. If Phase 0 measures SteamOS glibc below 2.35 or toolchain incompatibility appears, VG-1 decides whether a glibc 2.31 baseline is feasible; the exact Steam Linux Runtime generation and glibc floor must be verified on the reference SteamOS image at VG-1, not assumed.
- **Build output:** one canonical tarball `VpinballX_BGFX` + plugins + scripts + licenses + health manifest, SBOM (SPDX/CycloneDX), source archive/patches, signature manifest. All channels consume this exact artifact; per-distro recompiles are disallowed.
- **Version adapter:** `vpx109` only in R1. Adapter declares capabilities (b2s, pup, dof, dmdutil, altsound, scoreview, topper), settings paths, and key mappings; resolver feeds semantic config. Unknown version fails health check with actionable message. Runtime IDs are immutable; upgrade creates new runtime directory; rollback selects prior runtime ID plus config snapshot.
- **Runtime distribution:** packaged inside app release as verified archive, extracted on first run/update into `$XDG_DATA_HOME/plin/runtimes/<id>/`; `plind` retains prior runtime for rollback (FR-9.4, AC-9). Native/offline bundles include archive. Flatpak `/app` carries archive payload; user data retains old runtimes across Flatpak updates.
- **Scope exclusions for R1:** no VPX 10.8.0 adapter, no Wine/Proton runner, no per-table runtime pinning UI (FR-5.7 follow-up). Compatibility flags and runtime-selection schema fields exist from day one.

## 7. Frontend and library integration

- **Pinned upstream:** VPinFE `v3.0.0` source/tag via downstream repo `plin-vpinfe` with minimal patch series and release tag `3.0.0-plin.1`. Use "full" build with bundled Chromium so no external Chrome dependency; pin Chromium version and patch only launch/settings-write hooks. Track upstream weekly; cherry-pick security fixes with full regression.
- **Adopt as-is:** VPinFE theme engine and multi-window frontend themes, controller/keyboard mapping, table scanning, dependency health, imports (VPS/VPinMediaDB only when permitted), media handling, backups, collections/play stats, Manager UI, and extension surface. VPinFE writes `.info` `Info`/`User` fields and library backups; VPX writes only its own `VPX` section during play.
- **Plin changes:** one default theme (Plin brand, 1080p/4K-friendly and low-end variant), preconfigured settings/profile, bridge extension (`plin-bridge`) for external launch + window hide/restore + Manager write pause, and a patch series only where hooks are missing (disable VPinFE VPX INI writes/screen writer, disable VPinFE compositor-rule writes, disable automatic update downloader, force localhost/token Manager default). Theme assets are originally licensed; no copied community art.
- **What Plin writes new:** Rust CLI/daemon/core crates, display helper, host helper, web control UI, VPinFE bridge/theme/patch glue, runtime build scripts, packaging, test rigs, docs. No new VPX parser: `vpxtool` is invoked for `.vpx`/`.vpz` inspection [research 02 §4.1].
- **Fallback if VG-3 fails:** timeboxed (2 weeks) evaluation of ES-DE 3.5 + VPX Manager as alternate frontend, or VPinFE `--headless` manager with a Plin Chromium shell for frontend only; the base decision is recorded before Phase 1 build work. Library authority remains VPinFE `.info` in any VPinFE path.

## 8. Packaging and channel architecture

| Target | Primary channel | Secondary / offline | Contents and host integration |
|---|---|---|---|
| Steam Deck / SteamOS | Flatpak from Plin-signed OSTree repo (Flathub listing later per FR-1.8) | Self-contained offline OSTree USB repository (`flatpak create-usb` with collection ID and GPG) or AppImage/portable tarball for Desktop Mode testing | Single-display Gaming Mode and Desktop Mode. Install in Desktop Mode via Discover/CLI. `plin steamos add-to-steam` creates non-Steam shortcut when Steam is stopped (backup + verify), else documented manual add flow; `.desktop` export included. No host helper required for handheld/docked single screen. Multi-display requires Desktop Mode; no root changes. |
| Desktop Linux | Flatpak | AppImage; native `deb`/`rpm`/Arch/AUR; offline native tarball | Flatpak portal folder access for tables; native packages integrate `.desktop`, MIME, optional host helper. X11 and Wayland supported per display tiers. |
| Cabinet | Native package on mutable distro with X11 session + `plin-host-helper` | AppImage plus manual host setup; offline native bundle | Package/helper installs udev rules for enabled hardware, user systemd units (`plind`, frontend kiosk, display apply), X11 session/autostart, and installs generated compositor include. Kiosk autologin and input lockout configured by explicit profile; no root daemon at runtime. |

**Offline delivery:** a single `.flatpak` file is not treated as self-contained because it omits dependencies and AppStream metadata [research 03 §3.5]. Offline Deck/desktop installs use either an OSTree USB repository prepared with `flatpak create-usb` (matching collection ID, GPG key, and pinned runtime already mirrored) or the offline native tarball/AppImage. CI and release gates include a clean-host, network-disabled install test from published offline artifacts.

**Flatpak sandbox (default manifest):** `--share=ipc`, `--socket=wayland`, `--socket=x11` (XWayland/SDL compatibility, documented), `--socket=pulseaudio`, `--device=dri`, `--device=input`, portal file chooser for table folders, and XDG persistence under `~/.local/share/plin` and `~/.local/share/VPinballX`. Network is omitted from the default R1 manifest: core play, the local setup UI and Chromium window, offline setup, manual metadata import, and updates via Flatpak all work without it. Local Manager access inside the sandbox works through its loopback server; host or LAN access to VPinFE Manager, remote pairing, and any future provider fetch require an explicit, documented `flatpak override --share=network` opt-in (or a reviewed manifest change once a provider has written permission). Excluded: `--filesystem=host`, `--filesystem=home`, `--device=all`, `--device=usb` default (raw USB cabinet devices use native package or USB portal opt-in), `--socket=session-bus`, `--socket=system-bus`, `--talk-name=org.freedesktop.Flatpak`. Flatpak cannot install udev/systemd/compositor files [research 03 §3.5]; UI explains host helper steps and prints generated commands/files. No Flatpak `flatpak-spawn --host` hole.

**Host helper:** separate native binary/package; executes only enumerated actions (`install-udev <device-profile>`, `install-kiosk-session`, `install-compositor-include`, `uninstall`), validates paths and permissions, records manifest of installed files in `$XDG_STATE_HOME/plin/host-install.json`, refuses unknown profiles, idempotent, removal restores previous state. Udev rules use specific VID/PID plus `TAG+="uaccess"` where supported and `ACTION!="remove"` for systemd 258; no blanket `MODE="0666"` [research 03 §3.3; research 04 §4.1]. On SteamOS, cabinet udev persistence requires documented `/etc/atomic-update.conf.d` keep-list step, manual and explicit [research 03 §3.1.1].

**Kiosk and Gaming Mode:** Deck Gaming Mode launches frontend through Steam non-Steam shortcut with recommended Steam Input template; first-run wizard is launched as own shortcut or in Desktop Mode. Cabinet uses dedicated X11 user session autologin with `plind` systemd user unit, minimal WM, no screen lock/blanking, autostart frontend after display apply succeeds, clean shutdown hook; recovery after power loss verified (FR-7.5). Display server failure shows recovery screen/CLI hint, never bare desktop (NFR-2.2).

**Updates and rollback:** app packages update via Flatpak OSTree/package manager with signed metadata and release notes shown before apply; runtime updates use signed runtime manifest (Ed25519 over SHA-256 + version) staged to temp, verified, activated atomically; previous runtime and config snapshot retained. Offline update/install uses the prepared OSTree USB repository or native bundle described above; `plin rollback` restores previous runtime + config within one action. Flatpak runtime branch (Freedesktop 25.08 or current pinned) audited annually for EOL [research 03 §3.6]. Codec policy: rely on Flatpak runtime `codecs-extra`/host FFmpeg; do not bundle H.264/H.265 codecs without legal review; document VPX H.264 capture patent caveat [research 03 §3.7].

**Docker verdict (exact):** Docker/Podman is supported for (a) pinned runtime build container, (b) CI integration tests and headless tools, (c) optional virtual-cab test fixture (Xorg dummy + multi-monitor + fake/real VPX), and (d) developer experiments. It is unsupported as production runtime for Deck, desktop, or cabinet because host GPU, multi-display, audio, input, focus, and Steam integration remain host-owned and Docker adds daemon/security/device plumbing [research 03 §4; research 05 §1]. Distrobox recipe documented as optional SteamOS Desktop Mode power-user path, not tested as release gate.

### 8.1 Open Tables feed contract and security

**Boundary.** The Open Tables feed is an opt-in, off-by-default curated channel for original or explicitly licensed ROM-free tables. The bundle remains content-free; feed entries are installed at runtime into the user's library, not shipped in any artifact. Community sites such as VPUniverse and VPForums remain manual browser links and manual imports only; the feed never scrapes, proxies, or re-hosts their files or unlicensed metadata/media. `plin-open-tables` owns feed parsing, signature verification, curation-policy validation, guarded download, staged atomic install, and provenance; CLI, API, and UI expose these operations. It never writes `.info`; after staging, the VPinFE library manager imports the table and writes `.info` and the manifest.

**Manifest contract.** Feed manifests are JSON documents signed with Ed25519 over canonical JSON (RFC 8785 JCS with the `signatures` field removed before canonicalization). The top-level object and entry fields are:

```json
{
  "schema": 1,
  "feed_id": "plin-open-tables",
  "feed_version": 7,
  "generated_at": "2026-12-18T12:00:00Z",
  "entries": [
    {
      "id": "org.plin.demo-table",
      "title": "Plin Demo Table",
      "authors": ["Plin contributors"],
      "license": "CC-BY-4.0",
      "license_url": "https://example.org/plin-demo/license",
      "evidence_url": "https://example.org/plin-demo/redistribution-evidence",
      "source_url": "https://example.org/plin-demo/source",
      "download_url": "https://example.org/plin-demo/demo-table-1.2.0.vpx",
      "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "size_bytes": 1843200,
      "version": "1.2.0",
      "rom_free": true,
      "automation_allowed": true,
      "redistribution_allowed": true,
      "third_party_assets_cleared": true,
      "attribution": "Plin Demo Table by Plin contributors, CC-BY-4.0",
      "compatibility": {
        "runtime": "vpx109",
        "min_runtime_version": "10.9.0",
        "required_plugins": []
      }
    }
  ],
  "signatures": [
    {
      "key_id": "plin-feed-2026-01",
      "algorithm": "ed25519",
      "signature": "base64-encoded-ed25519-signature"
    }
  ]
}
```

**Signing and keys.** Production public keys are committed under `feed/keys/` and indexed by `key_id`; the production Ed25519 private key is kept offline outside the repository and is never present in CI, environment variables, or release artifacts. CI and local tests use only committed test keys under `feed/fixtures/keys/` and local fixture servers, with no live network access. Key rotation adds a new public key with a new `key_id` and overlapping validity before the feed is signed with it; old public keys stay trusted until the rotation window closes. Clients reject unknown or retired `key_id` values and reject a `feed_version` lower than or equal to the last accepted version for that `feed_id`. Entry updates reject a version older than or equal to the installed version; downgrade requires explicit uninstall and reinstall.

**Opt-in and automation.** The feed is disabled by default. Enabling it is an explicit user action that displays the curation and automation policy. No table is downloaded or installed on application start. Automatic installation or update is allowed only when the user has explicitly enabled feed automation for that feed or entry and the signed entry declares and evidences all of: an allowed license, automation permission, redistribution permission, ROM-free status, no uncleared third-party assets, and a trusted signature.

**Curation gate.** Curation is a documented human review, recorded in `feed/curation/` with the evidence URLs and reviewer decision. A curator verifies license text and SPDX identifier, explicit redistribution and automation permission, ROM-free attestation, absence of uncleared third-party assets, source and evidence URLs, attribution, version, compatibility metadata, and the payload hash. This is a policy and evidence gate, not a mechanical proof of non-infringement; final legal review remains part of VG-6.

**Download and install guards (FR-4.11).** Public endpoints must be HTTPS; every hostname resolution and redirect target is checked to be a public IP and revalidated before use, blocking private, loopback, link-local, reserved, and metadata ranges. The host denylist includes VPUniverse, VPForums, and unlicensed metadata/media sources. Allowed payload files are `.vpx` plus text/metadata sidecars only; entries with path traversal, absolute paths, symlinks, hard links, executables, scripts, nested archives, duplicate IDs, bad SHA-256, or mismatched size are rejected. Limits: manifest at most 2 MiB and 1,000 entries; single table payload at most 512 MiB; sidecars at most 256 KiB each and 1 MiB total. Downloads write to a private staging directory under `$XDG_DATA_HOME/plin/feed/staging/`, verify type, size, and SHA-256 before activation, then activate atomically with rollback on failure; provenance and attribution records are stored under `$XDG_DATA_HOME/plin/feed/provenance/`. Plin never writes `.info`; VPinFE imports the activated table and writes `.info`.

**Tests.** Feed security tests cover valid install plus tampered signature, invalid or missing evidence, denied host, non-HTTPS, private-IP and redirect bypass, path traversal, symlink, executable or script, nested archive, checksum mismatch, oversize payload, duplicate ID, and version rollback rejection with no partial install. Tests run against a local fixture HTTP server with committed test keys and no live network.

### 8.2 CI/CD and iteration loops

The public repository is `https://github.com/gnuton/Plin.git`. GitHub Actions is the required CI and release runner, and local scripts are the source of truth:

- `.github/workflows/ci.yml` runs on push and pull request with `contents: read`, pinned toolchains, locked dependencies, and calls the same scripts in `scripts/ci/` used locally.
- `.github/workflows/release.yml` runs on tags `v*` and `workflow_dispatch` with `dry_run` defaulting to `true`. It reuses the CI checks, builds binaries and the web bundle, packages the portable tarball and `.deb`, generates SHA-256 checksums, release provenance metadata, and offline notices/SBOM, and publishes a GitHub Release only when not in dry-run. Alpha tags are prereleases. Permissions are scoped to `GITHUB_TOKEN` (`contents: write`, and `packages: write` only if an optional container image is built and verified); no PATs or private signing keys are stored in CI.
- Rust, Node, and pnpm versions are pinned in repository files; `Cargo.lock` and `web/pnpm-lock.yaml` are committed. CI and local scripts enforce lockfile state: dependency-resolving Rust commands use `--locked` (`cargo build --locked`, `cargo clippy --locked`, `cargo test --locked`); `cargo fmt --all -- --check` (which does not accept `--locked`) is followed by a `rust/Cargo.lock` unchanged check; and every web install runs `pnpm install --frozen-lockfile` in `web/`. Lockfile drift fails CI. Production Ed25519 feed private keys stay offline and out of the repository; CI verifies with committed public keys and committed test keys only.
- The test inventory contract (FR-8.4) maps every local test target to a workflow job and a parity check fails on drift.
- Iteration loops are explicit: inner implementation loop (format, lint, tests, fix), fresh-reviewer loop (fix and re-review until PASS, max 3 cycles before escalation), packaging loop (build artifacts, extract/install into a temp prefix, smoke-check binaries/web/units/notices, reject forbidden files), and CI parity loop (local script and Actions job must match).

See [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md) for workflow jobs, test inventory, evidence recording, feed key custody, and the walking skeleton versus deferred split.

## 9. Display and hardware strategy

**Resolution of X11 vs Wayland conflict:** use explicit tiers and validation gates; no universal claim of Wayland multi-display support. Facts: Wayland compositors position windows; KWin requires rules (Force Screen rule broken), GNOME has no placement rules; gamescope is single-output; X11 single X screen with RandR is deterministic [research 03 §3.2.1; research 04 §3.1–§3.2]. Research disagreement is resolved by making KWin Wayland a gated Tier 1 target (SteamOS Desktop Mode default) and X11 the default cabinet target.

| Tier | Session / compositor | Supported display scope | Policy |
|---|---|---|---|
| Tier 1 | X11 single X screen (RandR) | Up to 3 validated roles (playfield, backglass, DMD/ScoreView); fourth topper role modeled and passed through, with hardware validation Tier 2; windowed overlays, rotation, mixed resolutions/refresh | Default cabinet recommendation, SteamOS Desktop Mode Plasma X11 multi-display path, and arbitrary placement via EWMH + generated geometry; optional host xrandr layout script. |
| Tier 1 | KDE Plasma Wayland (KWin), desktop and SteamOS Desktop Mode | Single display Tier 1; 2–3 displays Tier 1 conditional on VG-2, borderless fullscreen per role; floating DMD/backglass only with generated KWin rules; 100% compositor scaling required; frame-pacing env applied | Conditional on VG-2 passing on reference hardware; Deck Desktop Mode multi-display target on the default SteamOS 3.8+ session. |
| Tier 1 | SteamOS Gaming Mode / gamescope | 1 display only (handheld or single external; internal disabled when external connected) [research 03 §3.1.3] | No backglass/DMD on other outputs; UI detects and states limitation. |
| Tier 2 (best effort) | Hyprland/Sway Wayland | 1–3 displays via generated rules; frame-pacing settings | Rules generated; validated on community/reference runner; errors actionable. |
| Tier 2 | GNOME Wayland, single display | Single playfield window fullscreen; frontend and game share output | Multi-display GNOME Wayland unsupported; X11 session recommended. |
| Tier 3 (unsupported, detected and explained) | GNOME Wayland multi-display, gamescope multi-output, Gaming Mode multi-display, mixed-DPI/fractional scaling cabinets, HDR, ancillary windows on second GPU, Wine/Proton | Detected and refused/explained before launch | No silent failure; diagnostics report reason and recommended X11/Tier 1 path. |

**Focus and return:** launch helper owns focus lease. On X11, record frontend window, map playfield, refocus playfield if auxiliaries appear, restore frontend on exit via EWMH. On KWin, generate title-based rules for `Visual Pinball Player`, `Visual Pinball Backglass`, `Visual Pinball Score View`, `Visual Pinball Topper` and focus policy (focus-under-pointer guidance where needed), hide frontend with bridge, restore via compositor rule/activation. On Hyprland/Sway, generated window rules by title/output. VPX pauses when playfield lacks focus [research 04 §3.4], so watchdog refocuses playfield and never lets DMD/backglass steal focus. Test patterns open/close cleanly and confirm rotation before saving (FR-6.2). Hotplug handling closes/reopens auxiliary windows, warns on missing mapped display, falls back playfield to primary; never rewrites canonical profile.

**Hardware/audio tiers (R1):**

Tier 2 items listed for R1 are opt-in beta paths with detection, safety hooks, and diagnostics where named; full raw cabinet I/O mapping, plunger/nudge tuning, and tier promotion are follow-up work (FR-7.3).

| Tier | Devices and features |
|---|---|
| Tier 1 | Deck controls via Steam Input and raw SDL3; standard Xbox/PlayStation/USB gamepads; keyboard HID encoders; single stereo output and split playfield/backglass routing via PipeWire/Pulse sink names; single 7.1 SSF device; NVIDIA proprietary driver on X11 (reference desktop); cabinet kiosk, screen blanking inhibited, clean shutdown. |
| Tier 2 (opt-in, documented, tested where named) | Pinscape Pico (recent build after 2026-11-09) and KL25Z basic input/plunger; PinOne/LED-Wiz/PacLED64 DOF via `libdof` (beta, all-off safety, import Config Tool exports); real DMDs via DMDUtil/libdmdutil; PUP partial packs with manual option-directory copy (`.bat` never executed); Serum `.cROMc`/VNI colorization; topper 4th display; NVIDIA proprietary Wayland. |
| Tier 3 (not supported) | DOF SSF controllers and Philips Hue; Windows `dmdext`/PinUp Player `.exe`/`.bat`; KL25Z accelerometer on newer USB-C boards; mixed-DPI cabinet scaling; multi-GPU ancillary rendering [research 01 §4.1; research 04 §4.1]. |

A 1,000-table library is Tier 1 for scanning and navigation (NFR-1.5); startup, memory, and frontend frame-rate budgets at that scale are measured in VG-3 and Phase 3 (NFR-1.3, NFR-1.6).

## 10. Security, privacy, licensing, and naming

**Security and privacy (NFR-3.*):** run as desktop user; no root daemon; helper is explicit, narrow, idempotent, uninstallable. API loopback/Unix socket, per-session token, Origin/Host checks, CSRF protection, no unauthenticated LAN exposure, no default passwords; remote mode requires pairing code and explicit enable. Validate/sanitize theme HTML and metadata (treat as untrusted), constrain archive extraction paths, never execute table/manager content, never execute PUP `.bat` files. Verify runtime/update/package signatures and checksums; flatpak-builder-lint in CI. The Open Tables feed is off by default and enforces the signed-manifest, HTTPS/public-IP, denylist, allowlisted-type, staging, hash, and atomic-activation guards in §8.1. Diagnostics export creates local archive with paths, tokens, serials, usernames redacted; telemetry off with no network calls from core play. Threat model documents Flatpak permissions, X11 relaxed isolation, host helper privilege, USB/udev scope, DOF safety. Device permissions installed only when user enables hardware [01 NFR-3.1–NFR-3.6; research 03 §3.5, §3.6].

**Licensing and content (NFR-6.3, FR-1.4, G7):**

| Component / content | Status and action |
|---|---|
| VPX 10.9 (built from source) | GPLv3+ majority plus residual old MAME-like non-commercial files and third-party libs; distribute with full source/patches, notices, SBOM; no claim of pure GPLv3 [research 01 §3.8; research 05 §4.1]. |
| PinMAME (inside runtime) | BSD-3-Clause plus old MAME-like non-commercial; no ROMs; user supplies ROMs; distribute source/notices [research 01 §3.8]. |
| B2S plugin | The upstream B2S Server repository is old MAME-like non-commercial [research 05 §4.1]; the license of the new native 10.9 B2S plugin must be confirmed in the file-level audit and included in the same remediation scope if old terms apply. |
| libdof, libdmdutil | GPLv3+; Plin GPL-3.0-or-later, source/notice compliance. |
| libaltsound, Pinscape-Cross | BSD-3-Clause; preserve notices. |
| libwinevbs, FFmpeg, SDL3, FreeImage, OpenXR, Chromium | Own licenses; include notices/source obligations per SBOM; component audit of libwinevbs (Wine LGPL-2.1 + ReactOS GPL-2.0) before release [research 05 §4.1]. |
| VPinFE | MIT; preserve notice in downstream fork; audit bundled Chromium/Python deps. |
| vpxtool | Apache-2.0; preserve license/NOTICE and patent terms. |
| Plin code | **Decision:** GPL-3.0-or-later for Plin Rust/UI/scripts; compatible with GPL components; fork patches tracked separately. |
| Third-party ROMs, backglasses, PUP, altcolor/altsound, media, and community tables | Bundle and build artifacts never ship them; community-site files are manual imports or browser links only and are never fetched automatically. The bundle publishes no ROM download links. Only original or explicitly licensed ROM-free tables may be downloaded at runtime through the opt-in Open Tables feed under §8.1, FR-4.10, and FR-4.11. |
| VPS DB, VPinMediaDB masks | No license declared; do not ship dumps. Runtime fetch only through provider module, off by default until written permission/terms exist; attribution and reproducible cache; manual import fallback [research 02 §3.1; research 05 §4.2]. |
| VPUniverse and VPForums automation | No scraping, bots, login automation, or automated downloads from VPUniverse (terms verified) [research 05 §4.2] (https://vpuniverse.com/terms). VPForums terms were not retrievable during research, so it receives the same human-click-only treatment until reviewed. |
| Demo content and themes | Only Plin-commissioned or original ROM-free tables and themes with written CC-BY/CC0-style or explicit redistribution permission; independent font/asset licenses. |
| Curated Open Tables feed | Opt-in and off by default. Every entry requires a human curation record with license and evidence URLs, SPDX license, automation and redistribution permission, ROM-free and no-uncleared-assets attestations, source and download URLs, hash, size, attribution, and compatibility/runtime fields, plus a trusted Ed25519 signature. Production signing private keys stay offline outside the repository; only public and test keys are committed. Community sites remain manual links and manual imports. |
| Commercial use and Steam | First release is free/non-commercial pending counsel audit of old-MAME residues and GPL/Steamworks compatibility. Steam store listing deferred; no Valve logos/badges or implied endorsement [research 05 §4.3]. |

**Naming guardrails:** "Plin" is a working codename. Quick namespace check found no Linux pinball frontend/installer named Plin, but adjacent `PlinBall` and unrelated packages exist; this is not trademark clearance [research 05 §1]. Before public release: run trademark/domain/package-namespace clearance (US/EU/UK software classes 9/42), choose final name and app ID, avoid "Visual Pinball"/"VPX"/"Steam Deck" in product name, use factual compatibility statements only, and avoid copying code/assets from unlicensed projects (VPinOS, vPinOps, VPinPlay, sample tables).

## 11. Resolved open questions from 01 §8

| Open question (01 §8) | Resolution |
|---|---|
| 1. Frontend strategy | Adopt VPinFE 3.0.0 pinned with Plin theme/bridge/thin patch; custom frontend rejected; ES-DE+VPX Manager only as timeboxed VG-3 fallback. |
| 2. Wayland multi-display | KWin single display Tier 1; KWin multi-display Tier 1 gated by VG-2; X11 single screen Tier 1 for cabinets and Deck Desktop Mode (Plasma X11 session); gamescope/Gaming Mode single display only; GNOME Wayland multi-display unsupported. |
| 3. Cabinet outputs | Playfield/backglass/DMD native and Tier 1 via 10.9 plugins; B2S best effort; fourth topper display modeled and Tier 2 hardware validation; PUP partial Tier 2; DOF opt-in beta Tier 2; real DMD Tier 2; no Windows COM stack. |
| 4. Packaging unit | Flatpak primary Deck/desktop, native package + host helper cabinet, AppImage fallback, self-contained offline OSTree USB/native bundle, Docker build/CI/test only. |
| 5. ROM validation | Use `vpxtool` to extract ROM names and script data; Plin compares ROM names with configured ROM folders. No ROM shipping or parsing of copyrighted data; full validation and mismatch explanations are follow-up FR-4.7. |
| 6. Reference hardware | Defined in [04-delivery-plan.md](04-delivery-plan.md) §12; AMD mini-PC X11 3-screen cabinet, Deck LCD/OLED, AMD/Intel/NVIDIA desktops. Ownership: QA lead with hardware budget in Phase 0. |

## 12. Validation gates before committing to build

All gates are hands-on spikes in Phase 0 with recorded evidence; failure triggers the stated decision, not a silent scope change.

| Gate | Scope | Pass criteria | On failure |
|---|---|---|---|
| **VG-1 Runtime build/portability** | Build 10.9 tag in pinned glibc 2.35 container; run on Steam Deck SteamOS, Ubuntu 24.04, Debian 13; inspect ELFs. | Build succeeds with all required plugins; max required `GLIBC` <=2.35 and no unresolved `GLIBCXX`; `-v` and licensed test table launch on all three; headless/CI reproducibility hash stable; SBOM/notices generated; `-Ini`/`-TableIni` semantics documented. | Verify the Steam Linux Runtime generation and glibc floor on the reference SteamOS image, then evaluate a glibc 2.31 baseline if compatible; if still failing, hold release until upstream fix. Do not ship fork binary. |
| **VG-2 Display/focus** | X11 3-screen and Deck Desktop Mode Plasma X11; KWin Wayland 2- and 3-screen; Deck Gaming Mode and Desktop Mode; focus/return, hotplug, test card, frame pacing. | Role assignment/test card clean; windows on assigned displays; focus returns to frontend <=5 s; no half-refresh pacing with pinned env; profiles persist reboot/hotplug; 100% scale enforced. | If KWin multi-display fails, drop KWin Wayland multi-display to Tier 2 and amend 00/01 and this architecture to X11-only Tier 1 multi-display before Phase 1; do not claim KWin Wayland tier 1. |
| **VG-3 Frontend integration** | VPinFE 3.0.0 full build on Deck/Desktop; external `plin launch`; patch disabling VPinFE VPX/compositor/admin writes; 1000-table synthetic library; controller nav; memory/startup. | Launch/return works via bridge; VPinFE performs no VPX INI, compositor-rule, or automatic-download writes after patch; 60 fps nav and startup <=5 s on reference; idle RSS with daemon+frontend <=500 MB; theme/video playback works. | Trigger timeboxed ES-DE+VPX Manager or VPinFE headless fallback decision; freeze base choice before Phase 1 build. |
| **VG-4 Packaging/sandbox** | Flatpak prototype on Deck/desktop; native package + helper on Debian/Arch cabinet X11; network-disabled launch and offline install flow. | Table launch with GPU/audio/input in Flatpak; portal table folder works; network-disabled launch works under the default permission set; Gaming Mode non-Steam shortcut launches; performance delta <=3%; permission set passes linter; native kiosk install/uninstall clean and idempotent. | Fix manifest/package before build; no `flatpak-spawn --host`; cabinet I/O can stay native-only. |
| **VG-5 Config/launch contract** | Golden INI tests; `.info` concurrency with VPX 10.9; atomic config corruption/restore; crash/hang watchdog. | Invalid/truncated config recovers last snapshot with message; VPX/VPinFE simultaneous `.info` writes preserve sections in 20-cycle test; crash returns to frontend <=5 s; no stray windows. | Adjust ownership/patch series and retest before Phase 2. |
| **VG-6 Legal/name/content** | Counsel scoping call and written checklist; provider terms requests; Open Tables curation policy, evidence checklist, and signing-key custody procedure; theme/demo license; preliminary trademark search. | Written position on free non-commercial distribution, GPL source/notice plan, SBOM, libwinevbs/B2S inclusion; feed policy requires evidence-backed entries and keeps the production private key out of the repo and CI; providers either permitted or disabled; theme/demo content licensed; no blocking trademark found (or codename chosen). | Disable blocked provider/component; block public beta; resolve naming before public release; block feed publication until curation evidence and counsel clearance exist. |
| **VG-7 Input/audio/Deck** | Deck controls in Game/Desktop Mode, suspend/resume; standard gamepads; audio split; Pinscape Pico/KL25Z spot check; DOF safety test. | Deck controls work without config; suspend/resume does not corrupt config; two PipeWire sinks route correctly; Pinscape basic input verified (else Tier 2); DOF all-off works on kill. | Keep failing hardware in Tier 2/3 with explicit detection; tier 1 scope narrows to validated devices. |

## 13. Key risks and mitigations

| Risk | Impact | Mitigation |
|---|---|---|
| 10.9 beta churn breaks configs/plugins | Broken tables, support load | Pin exact runtime; adapter + golden INI tests; runtime rollback + config snapshots; no automatic beta upgrades; one schema migration path per release. |
| KWin Wayland multi-display gate fails | AC-3/Deck Desktop multi-display blocked | X11 fallback for Deck desktop and cabinet; timeboxed upstream/compositor rule work; explicit requirement amendment before build if gate fails. |
| VPinFE API/architecture churn or Chromium footprint | Frontend breakage, memory budget | Pin tag, small patch series, avoid unstable API in critical path, local `.info` contract, fallback frontend decision gate, memory test VG-3. |
| Plugin gaps (B2S/PUP/DOF) and table script compatibility | Table failures | Per-table health/preflight via vpxtool; Tier 2 labels for PUP/DOF; script patch import manual (no unlicensed redistribution); diagnostics; keep known-good runtime. |
| Metadata/content terms block automation | Feature loss/legal exposure | Provider abstraction, runtime fetch off by default until written permission, manual import/local metadata, no bundled dumps, no VPU automation. |
| Mixed old-MAME license blocks commercial/Steam | Revenue/store path blocked | Free/non-commercial first release; SBOM + counsel audit; isolate Plin code GPLv3+; Steam deferred. |
| Flatpak sandbox blocks raw USB/hidraw or requires broad permissions | Cabinet I/O unavailable in Flatpak | Default permissions minimal; USB portal or native package for cabinet; no device=all; host helper optional. |
| Host helper/udev/DOF causes system damage or stuck outputs | Trust/safety incident | Explicit allowlisted actions, idempotent record, no root daemon, narrow VID/PID uaccess rules, DOF opt-in + all-off, uninstall tested. |
| Hardware lab unavailable | Release gates slip | Acquire/borrow Deck LCD/OLED, AMD/Intel/NVIDIA desktops, 3-screen cabinet early in Phase 0; remote hardware runner access; document exact buy/borrow list. |
| Naming/trademark conflict | Rebrand before launch | Codename now, clearance in Phase 0/1, no Valve/VPX marks in product name. |
| Curated Open Tables feed admits an entry with insufficient rights or a guard bypass | Legal exposure or unsafe install | Human curation checklist and evidence record; signed canonical manifest; FR-4.11 URL/host/IP/type/size guards; staged hash-verified atomic install; offline production key; committed test keys only; CI security fixtures. |

## 14. Alignment record for 00 and 01

The following alignment changes were applied to [00-problem-statement.md](00-problem-statement.md) and [01-requirements.md](01-requirements.md) after this decision:

1. **00 §4 and §11:** added the research notes and options synthesis to the evidence links; qualified Wine/Proton as follow-up work, not part of the first release.
2. **00 §7/§9 and 01 §5:** added free/non-commercial distribution, mixed-license constraints, content-free rules, and the single pinned runtime scope for the first release.
3. **01 AC-2 and §5 Deck row:** Steam Deck Gaming Mode supports one output; docked multi-display role assignment requires Desktop Mode.
4. **01 AC-3, FR-6.6, NFR-4.1/NFR-4.2:** X11 single screen is Tier 1 for cabinets and the Deck Desktop Mode Plasma X11 session; KDE Plasma Wayland (KWin) single display is Tier 1, and KWin 2–3 displays are Tier 1 with 100% scaling and generated rules conditional on VG-2; gamescope/Gaming Mode is single-display only; GNOME Wayland multi-display is detected as unsupported.
5. **01 FR-5.1, §5 Runtime row, §8 assumptions:** the first release ships the pinned native 10.9-line runtime only; VPX 10.8.0 compatibility, Wine/Proton, and runtime switching are follow-up work.
6. **01 FR-4.2, FR-4.5, FR-6.5, FR-8.1–FR-8.3:** VPinFE owns and writes `.info` `Info`/`User` fields, the manifest, and library metadata; VPX writes only its own `VPX` section; Plin owns machine config and generates VPX INI/compositor artifacts; per-table deltas are keyed by the library's stable table ID. Metadata providers require written permission or compliant terms; no provider dumps; no automation against VPUniverse (verified) or VPForums until its terms are reviewed; manual import fallback.
7. **01 NFR-6.1, NFR-6.3, FR-1.8, §6:** added GPL source/notice/SBOM obligations, file-level old-MAME audit, counsel clearance before commercial activity or a Steam listing, H.264/H.265 codec review, self-hosted signed Flatpak repo as the first-release channel with Flathub as follow-up, and confirmation that no M requirement is deferred.
8. **Review corrections applied after alignment:** promoted FR-5.6 (Steam Deck Gaming Mode launch and suspend/resume) and FR-4.8 (backup and migration) to **M**; added AC-11 for backup and machine migration; clarified VPinFE versus VPX `.info` ownership; capped Tier 1 X11 display validation at three roles with topper as Tier 2 hardware validation; made NVIDIA proprietary X11 Tier 1 and Wayland Tier 2; removed HDR from first-release scope consistently; omitted network access from the default Flatpak manifest with an explicit opt-in; specified self-contained offline OSTree/native delivery; clarified Pinscape/plunger/nudge and DOF as opt-in Tier 2.
9. **Open Tables feed, CI/CD, and walking skeleton addendum (2026-12-18):** added FR-4.10, FR-4.11, FR-8.4, and AC-12; updated 00 vision/goals and added 02 §7.5 feed model; added `plin-open-tables` and §8.1 feed contract/security; clarified the legal table so opt-in signed ROM-free feed entries with declared/evidenced permissions are the only automated content path while the bundle stays content-free and community sites remain manual links; added §8.2 CI/CD and iteration loops plus [05-ci-cd-and-verification.md](05-ci-cd-and-verification.md); and recorded the scoped walking-skeleton execution slice in [04-delivery-plan.md](04-delivery-plan.md) that does not close Phase 0.
