# Options Research: Landscape and Tradeoffs

- **Status:** Research synthesis, completed 2026-12-18
- **Working name:** Plin
- **Inputs:** Five specialist research notes in [`docs/research/`](research/), all based on fresh web research of primary sources, release pages, issue trackers, and official documentation accessed on 2026-12-18. No physical hardware was tested.
- **Purpose:** Lay out every credible option and the evidence behind them so the architect can make an informed decision. The chosen stack is recorded in [03-architecture-decision.md](03-architecture-decision.md).

> **Outcome:** The architect selected option A from §8: a pinned, project-built native VPX 10.9-line runtime; pinned VPinFE 3.0.0 with a Plin theme, bridge extension, and thin patch series; a Rust `plin`/`plind` backend with a local Svelte control UI; X11 and gated KWin Wayland display tiers; a Flatpak-first, cabinet-native packaging strategy; and an opt-in curated signed Open Tables feed for original or explicitly licensed ROM-free tables. Docker is limited to builds, CI, and test fixtures. See [03-architecture-decision.md](03-architecture-decision.md) for the binding decisions and [04-delivery-plan.md](04-delivery-plan.md) for the phased plan.

## 1. Executive summary

The Linux virtual-pinball landscape changed substantially in late 2026. Most of the pieces now exist as active open-source or free projects, but they remain fragmented, young, and hard to combine. The bundle opportunity is an integration and onboarding layer built on existing engines and frontends.

Seven findings drive the decision:

1. **Native Visual Pinball X is the only viable core.** VPX 10.9.0 Beta 2 (2026-12-12) ships official Linux x64 builds and bundles PinMAME, B2S, FlexDMD, PUP, DOF, DMDUtil, Serum, VNI, AltSound, and other former Windows-only helpers as plugins. Wine/Proton, Visual Pinball Engine, Future Pinball/BAM, and other open engines cannot match its table ecosystem or Linux readiness.
2. **The engine is still beta and has a binary portability problem.** 10.8.0 (2025-01-29) is the latest non-prerelease and uses the older GL standalone line. The official 10.9 Beta 2 `linux-x64` binary requires glibc 2.43, so it will not start on current SteamOS or common LTS distributions without a controlled rebuild or newer runtime. A third-party rolling fork has a lower floor (glibc 2.38) but weak provenance.
3. **VPinFE 3.x is the closest existing answer to "eye-candy frontend plus table manager".** VPinFE 3.0.0 (MIT, 2026-12-14) combines a multi-window HTML/CSS/JS themed frontend, table scanning and enrichment, ROM/PUP/altcolor/altsound imports, backups, collections, DOF/real-DMD support, extensions, and an HTTP API. It is also only days old, depends on Chromium, and has unstable APIs and reported Wayland multi-display quirks.
4. **Pinball-aware frontends are a crowded field, but none covers the whole job.** PinReady is a strong setup/configurator companion; ES-DE plus VPX Manager is a mature UI with a beta Linux manager; the VPX 10.9 built-in frontend is a capable minimal option; vPinOps is polished but closed; PinballUX and ASAPCabinetFE are smaller projects. Windows leaders (PinUp Popper, PinballX stable, LaunchBox, Visual Pinball Infinite) are unavailable or unproven on Linux.
5. **Display configuration is the hardest Linux-specific problem, and it splits by display server.** X11 gives reliable multi-window geometry for cabinets. KDE KWin, Sway, and Hyprland can approximate it with compositor rules; GNOME is unsuitable. SteamOS Gaming Mode and gamescope are single-output, so multi-display on Deck requires Desktop Mode. SteamOS 3.8+ defaults Desktop Mode to Wayland, with X11 still selectable.
6. **Packaging differs by target.** Flatpak is the right primary channel for Steam Deck and desktop Linux; it survives SteamOS image updates and is Valve's recommended path for extra apps. A Flatpak cannot install host udev rules, systemd units, or compositor layout scripts, so multi-display cabinets need a native host profile or helper. Docker is useful for CI, builds, and virtual test rigs, but is a poor production runtime for a low-latency, multi-output, USB-heavy game.
7. **Content and licensing are the binding constraints.** No ROMs, community tables, backglasses, PUP packs, colorizations, or artwork may ship with or be fetched automatically by the bundle. VPX, PinMAME, and B2S carry mixed licenses that include old non-commercial MAME-style terms. VPS DB and VPinMediaDB have no declared license, and VPUniverse terms forbid automated downloading. A public bundle must be legally conservative by design; the only automated content path is an opt-in curated signed Open Tables feed for original or explicitly licensed ROM-free tables with declared and evidenced permissions (see §7.5).

## 2. Method

Each research track used live web search and primary-source reading: GitHub repositories and releases, raw documentation, official platform docs, Steam and ProtonDB data, issue trackers, and community wikis where primary sources were unavailable. The reports distinguish sourced facts from inference and list numbered sources with URLs and access dates.

| Track | Report | What it covers |
|---|---|---|
| Engines | [research/01-engines.md](research/01-engines.md) | VPX native/beta/stable, glibc inspection, Wine/Proton, VPE, Future Pinball, commercial engines, companion components, licenses |
| Frontends and management | [research/02-frontends-management.md](research/02-frontends-management.md) | Pinball-specific and generic frontends, table managers, metadata providers, `.info` format, UI/backend options |
| Packaging and platform | [research/03-packaging-platform.md](research/03-packaging-platform.md) | Flatpak, AppImage, native packages, Docker/Distrobox, SteamOS/Steam Deck, X11/Wayland, CI, legal, Docker details |
| Displays and cabinet I/O | [research/04-displays-cabinet-io.md](research/04-displays-cabinet-io.md) | X11/Wayland/gamescope topologies, backglass/DMD/PUP/DOF, Pinscape and controllers, audio, EDID, config model |
| Prior art and ecosystem | [research/05-prior-art-ecosystem.md](research/05-prior-art-ecosystem.md) | Existing installers/images, retail and community prior art, pain points, component/content licensing, Steam policy, naming |

## 3. Simulation engines

### 3.1 Options matrix

| Option | Linux status (2026-12-18) | Table ecosystem | Multi-display / cabinet | Licence and distribution | Verdict |
|---|---|---|---|---|---|
| **VPX 10.9.0 Beta 2, native BGFX** | Official Linux x64/aarch64 tarballs; beta; official x64 binary needs glibc 2.43 | Full VPX library, including newer 10.9 tables; sidecar script patches still needed for some | Playfield, backglass, DMD/ScoreView, topper windows; B2S/PUP/DOF/DMD plugins bundled; Wayland terms apply | Mixed GPLv3+ and legacy non-commercial; no ROMs/tables | **Only credible core**; must solve glibc and beta churn |
| **VPX 10.9 rolling fork (`superhac/vpinball`)** | Frequent x64/aarch64 Linux builds; measured glibc 2.38 | Same as upstream | Same as upstream | Same mixed licence; third-party personal fork, low provenance | Possible interim source; not a trustworthy default without audit |
| **VPX 10.8.0 stable** | Latest final release; older GL standalone Linux zip; no unified plugin bundle | Broad legacy VPX library | Older standalone; plugin architecture arrives in 10.8.1/10.9 line | Same mixed licence | Compatibility fallback at best |
| **Windows VPX under Wine/Proton** | Community-only; requires Wine VBScript/COM/.NET prefix engineering and Windows helper apps | Full legacy Windows stack if prefix works | Fragile on X11, unverified on Wayland/cabinets; exclusive fullscreen and helper windows cause failures | Same component licences plus Wine/Proton | Reject as core; optional legacy fallback later |
| **Visual Pinball Engine (VPE, Unity)** | Active preview; docs say not usable by general players; URP player input path currently Windows; no prebuilt players | Separate `.vpe` format; VPX import does not preserve VBScript game logic | In-scene displays; B2S/DOF/cabinet output are design proposals | GPLv3 plus Unity EULA | Reject for now |
| **Future Pinball + BAM** | No native Linux; Lutris Wine script explicitly not BAM-compatible | Separate `.fpt` ecosystem; modern tables rely on BAM | BAM features unavailable under Wine | Freeware, unclear redistribution | Reject |
| **Pinball FX / Pinball FX Classic** | Windows-only; ProtonDB Gold on small samples; heavy requirements | Commercial Zen tables | Static-PNG backglass/DMD cabinet mode only verified on Windows; unverified under Proton | Proprietary, Steam/EULA | Optional Steam integration only |
| **Zaccaria Pinball** | Native Linux, Steam Deck Verified, triple-screen cabinet mode | 175+ tables (40+ Zaccaria-licensed plus licensed crossovers), DLC | Self-contained cabinet mode, no B2S/PUP/DOF | Proprietary, Steam/DLC | Optional Steam library entry, not a core |
| **Emilia Pinball / "LibrePinball" / other engines** | Native toys or unrelated games | No VPX ecosystem | None | Various | Reject |

Sources: [research/01-engines.md](research/01-engines.md) sections 2, 3, and 5.

### 3.2 What the engine decision implies

- **VPX 10.9 is where the ecosystem is moving.** The 10.9 release bundles the plugins that previously required a Windows stack, adds per-minor-version settings folders, folder-per-table layout, SDL input, and a built-in frontend. Older guides and tools written for 10.8 often target moved keys or removed formats (for example, Serum `.cRZ` is no longer supported in 10.9; `.cROMc` is used).
- **The official binary cannot be assumed to run.** The release build was produced on Ubuntu 26.04 and requires glibc 2.43 and `GLIBCXX_3.4.32`. A bundle that supports SteamOS and Ubuntu 24.04 must either rebuild from a pinned commit in a controlled environment, rely on a newer runtime/container, or use a third-party build with reviewed provenance. Rebuilding once and producing all channels from that payload matches the packaging research recommendation.
- **Plugin maturity is uneven.** B2S is still missing features, PUP packs are partially supported and may need manual option-folder handling, DOF via `libdof` is a bug-prone port, and Serum/VNI have format gaps. The bundle must expose table-level health and failures instead of claiming uniform compatibility.
- **Wine/Proton adds no advantage for the default path.** It imports a larger, less deterministic surface (WSH/VBScript, COM, .NET, Windows helper windows) for table compatibility that native VPX now mostly covers.

## 4. Frontends, launchers, and table management

### 4.1 Frontend comparison

| Option | Native Linux | Licence | Eye candy / themes | Multi-display roles | Table management | Extensibility | Main risk |
|---|---|---|---|---|---|---|---|
| **VPinFE 3.0.0** (2026-12-14) | Yes, x64/arm64, zip/full or slim; Chromium required | MIT | HTML/CSS/JS multi-window theme engine; 11 listed themes | Playfield, backglass, score view, topper; per-screen overrides | Deep: VPS match, VPinMediaDB, media, ROM/PUP/altcolor/altsound imports, backups, collections, devices | Python extensions, HTTP API v1 (unstable), CLI `--headless` | Days-old 3.0 release, fast churn, Wayland focus reports, Chromium |
| **PinReady 0.32.2** (2026-12-15) | Yes, single Rust/egui/SDL3 binary | GPL-3.0+ | Built-in layouts, procedural backglass art; no theme SDK | 1–4 screens, roles, rotation | Medium: scan, legacy merge, metadata/art enrichment; not a full manager | No documented API | Early-adopter tool; auto-install uses a personal VPX fork; not a rich frontend |
| **VPX 10.9 built-in frontend** | Inside VPX | GPLv3+/legacy | YAML themes, wheel, media, jukebox/attract, media capture | Broadcasts media to configured cabinet outputs | Editing `.info`, capture media; no online enrichment or backups | YAML themes only | Beta engine; VPX-only; limited visual ceiling |
| **ES-DE 3.5 + VPX Manager for ES-DE** | Yes; manager Linux beta since Jun 2026 | MIT + GPL-3.0 | Mature themes, controller UX, scrapers | Backglass via separate SDL2 companion | Very deep VPX asset handling | No documented API | Two-process choreography; manager macOS-first, Linux beta |
| **OpenBox 3.1** | Yes, Steam Deck Game Mode focus | AGPL-3.0 | Big Box style, themes | None pinball-aware | Generic library, FTS5, plugin API | Strong REST/plugin API | Not VPX/backglass/DMD-aware; AGPL |
| **Pegasus / Attract-Mode Plus / RetroFE** | Yes | GPL-3.0 | QML/Squirrel themes | No pinball role automation | None | Scripting | We would rebuild pinball integration |
| **vPinOps 1.0.x** | Yes, KDE/Hyprland tested | Proprietary freeware | Fixed media-first wheel | Playfield/backglass/DMD | Medium | No | Closed source, narrow desktop support |
| **PinballUX 0.7.1** | Yes, .deb/AppImage | MIT | Fixed wheel, themes planned | Roles supported | Basic SQLite manager | None | Small project, limited management |
| **ASAPCabinetFE 1.2.15** | Yes | GPL-3.0 | ImGui layouts | Roles supported | Medium | None | Early, 10.8.x focus |
| **PinUp Popper / PinballX / LaunchBox / HyperSpin** | Windows; PinballX CP beta; LaunchBox Linux beta announced for 2027; HyperSpin Linux alpha paid | Mixed/proprietary | Mature Windows ecosystem | Windows stack | Mature Windows tools | Varies | Unavailable, beta, or closed; not viable as Linux base |

Sources: [research/02-frontends-management.md](research/02-frontends-management.md) section 2 and [research/05-prior-art-ecosystem.md](research/05-prior-art-ecosystem.md) section 2.

### 4.2 Table management state

The portable substrate is Visual Pinball's folder-per-table layout plus `.info` JSON with `Info`, `User`, and `VPX` sections. VPX 10.9 and several frontends read and write it, which creates an interoperability opportunity and a multi-writer hazard: schema drift, unknown-field loss, and concurrent edits are unresolved.

- **Metadata and media:** VPS DB and VPinMediaDB are the de facto sources used by nearly every current manager, but neither declares a license. ScreenScraper and LaunchBox DB have account/terms constraints. VPDB was unreachable during research. Any provider integration needs explicit terms review, runtime fetching or user-supplied credentials, caching rules, and a user-controlled manual path.
- **Updates and backups:** tools can detect VPS updates and keep hashes/backups, but no Linux project offers a complete one-click cabinet snapshot covering engine settings, manifests, media, NVRAM, collections, and profiles. This is a clear area for Plin to add value.
- **Management gaps:** dependency health for ROMs, backglass, PUP, colorization, and script patches is fragmented. VPinFE and VPX Manager each cover different slices.

### 4.3 Build-versus-adopt conclusion

Building a new themed frontend and manager from scratch would duplicate tens of thousands of lines of pinball-specific work and still inherit Wayland, Chromium, and metadata problems. The strongest reuse candidates are VPinFE (MIT, full frontend + manager), vpxtool/vpin (Apache-2.0/MIT, `.vpx` inspection), and PinReady's documented setup flows (GPL-3.0). Choosing between adopting VPinFE, pairing ES-DE with VPX Manager, or building a thin custom layer around VPinFE is an architectural decision recorded in [03-architecture-decision.md](03-architecture-decision.md).

## 5. Packaging, runtime, and platform

### 5.1 Delivery options

| Channel | Steam Deck / SteamOS | Desktop Linux | Multi-display cabinet | Effort | Docker relationship |
|---|---|---|---|---|---|
| **Flatpak (Flathub or self-hosted)** | Best fit: Discover/Flathub, survives image updates, non-Steam shortcut for Gaming Mode | Distro-agnostic, sandboxed, delta updates | Engine runs, but sandbox cannot install udev rules, systemd units, or configure host display layout; Wayland limits remain | Medium | Independent; host integration partly outside sandbox |
| **Native package / install script** | Root installs get wiped by SteamOS updates; user-scope `~/.local` install works | Good for distro users; needs multiple formats/builds | Best fit for an X11 kiosk profile with udev rules, session script, autostart | High | Can use same payload |
| **AppImage** | Runs from home/external disk; FUSE or extract-and-run; manual Steam shortcut | One-file offline install; unsandboxed; no desktop integration by default | Works but host setup still manual | Medium | Useful as fallback/offline artifact |
| **Distrobox + Podman** | Preinstalled on SteamOS 3.5+; home persistent; GUI/audio/USB integration; not a sandbox | Good on immutable distros | Still shares kernel/drivers/display; host X11 and udev needed | Medium | Container-based but no root daemon needed |
| **Docker / Compose runtime** | Not shipped with SteamOS; root daemon; poor fit | Many host mounts needed; broad privilege | Works for fixed kiosk only with heavy plumbing; not low-friction | High | This is Docker |
| **Steam store app** | Native install/update/Steam Input; requires Steamworks | Broad reach | Cabinet host setup still needed | High | n/a |
| **Wine/Proton bundle** | Proton works, native is simpler | Lutris/UMU workable | Fragile multi-window/COM stack | High | n/a |

Sources: [research/03-packaging-platform.md](research/03-packaging-platform.md) sections 2–4.

### 5.2 Platform findings that shape delivery

- **SteamOS updates replace root.** `/home` persists; Flatpak apps and data live on the writable portion. Valve recommends Flatpak for extra apps. udev rules under `/etc` are not kept by default and require specific keep-list entries, which a Flatpak cannot install.
- **Gaming Mode is single-display.** Connecting an external display blanks the Deck panel in Gaming Mode; Valve directs multi-display use to Desktop Mode. gamescope is single-output, including in nested setups. Desktop Mode moved to KDE Plasma Wayland by default in SteamOS 3.8 (2026-06-18), with X11 selectable.
- **Multi-window placement is the Wayland fault line.** Packaging research calls X11 the reliable multi-window stack for cabinets and notes KDE's Force Screen rule is broken on Wayland. Cabinet research shows KWin, Sway, and Hyprland rules can make it work, while GNOME is not suitable. Both agree that a cabinet needs deterministic placement, focus ownership, 100% scaling, and explicit test validation. The architecture must tier this rather than promise uniform Wayland support.
- **Docker's host-integration cost is the product.** GPU (`/dev/dri`, NVIDIA toolkit), X11/Wayland sockets, PipeWire/Pulse, `/dev/input`, hidraw/USB, udev, cgroup hotplug rules, and host display configuration all have to be passed through. A container is not a security boundary once those are exposed, and SteamOS does not ship Docker. Docker is valuable for reproducible builds, headless tests, and virtual multi-display test rigs.
- **HDR is outside the first release; VRR is tuning.** The packaging research found no documented Linux HDR path for VPX, while the display research notes a 10.9 changelog claim for Vulkan/Wayland. The architecture takes the conservative position: HDR is detected and reported as unsupported in the first release, and VRR/refresh tuning is a follow-up.

## 6. Multi-display, cabinet hardware, and I/O

### 6.1 Native Linux cabinet capability

| Capability | Native VPX 10.9 line | Notes |
|---|---|---|
| Playfield rendering | BGFX with Vulkan by default, OpenGL alternative | SSE4.2 required on x86/x64; legacy GL flavor deprecated |
| Backglass `.directb2s` | Native B2S plugin | Renders into VPX Backglass/ScoreView windows; B2S Server `ScreenRes.txt` is not the config path; plugin still feature-incomplete |
| DMD / ScoreView | FlexDMD/UltraDMD, PinMAME, AlphaDMD, Nixie, Serum, VNI, UpscaleDMD | Per-table DMD placement may be needed; Serum 10.9 uses `.cROMc`, VNI `.pac` unsupported natively |
| Topper / FullDMD | 10.9 Topper and ScoreView outputs; PUP partial | 4th display possible; PUP z-order/alpha/font gaps |
| PUP packs | Preliminary native plugin | Some packs playable; `.bat` option scripts are not executed and must be handled manually |
| Real DMD | DMDUtil/libdmdutil: ZeDMD, Pixelcade, PIN2DMD, PinDMD3, DMD servers | GPLv3+ plugin; validate per device |
| DOF feedback | libdof plugin: Pinscape, Pinscape Pico, PinOne, LED-Wiz, PacLED64, strips, FTDI tested; others ready-to-test | Opt-in beta; stuck-output risk; udev rules; SSF controllers and Hue not implemented |
| Input | SDL3 gamepad/joystick, Pinscape KL25Z, Pinscape Pico OPD (use build after 2026-11-09), HID keyboard encoders | Steam Input can add an indirection layer; raw cabinet devices should bind directly |
| Audio | VPX 10.9 supports separate playfield/backglass/haptic SDL devices and SSF modes | One 7.1 USB device with SSF is the simplest cabinet baseline; store routes by stable node name |

Sources: [research/04-displays-cabinet-io.md](research/04-displays-cabinet-io.md) sections 2 and 4.

### 6.2 Display topology guidance

- **X11:** one logical X screen over RandR, one window per role, borderless fullscreen on the assigned output. Avoid Xinerama and separate X screens. Fix layout and rotation at session start; store OS rotation and render rotation separately.
- **KDE KWin / Sway / Hyprland (Wayland):** borderless fullscreen per role handles three-screen cabinets; windowed DMD overlays need compositor rules and focus policy. Keep cabinet displays at 100% compositor scaling. Frame-pacing environment variables and KWin behavior change quickly and need reference testing.
- **GNOME:** no window-placement rules; unsuitable for a multi-window cabinet without XWayland workarounds.
- **Steam Deck:** Gaming Mode handles handheld and single external display. Multi-display means Desktop Mode. An X11 Desktop Mode session is the safer path for playfield/backglass layouts; X11 remains selectable on SteamOS.
- **Gamescope:** single output; do not use as a multi-display cabinet compositor.
- **Hardware identity:** key profiles by EDID fingerprint set, not connector number. Store output-local geometry. Require confirmation via an identify-screens/test-card flow.

### 6.3 Configuration model candidate

The display research proposes a TOML source of truth owned by the bundle, with machine profiles keyed by EDID fingerprints, explicit role mapping, output-local geometry, audio routes by stable node name, controller profiles, and sparse per-table deltas emitted as generated VPX INI files and compositor rules. This is a candidate for the architecture decision, not yet a mandate.

## 7. Prior art, community expectations, and legal reality

### 7.1 Existing projects and what they leave open

| Project | What it proves | Gap for our bundle |
|---|---|---|
| **VPinOS** (beta Debian 13 + Hyprland appliance) | End-to-end boot-to-frontend appliance is possible; packaged VPX/VPinFE updates | OS image only, no repo license, default credentials/SSH, beta, table import manual, not Deck/desktop |
| **PinReady** | Single-binary setup wizard for screens, controllers, audio, tilt, DOF, ZeDMD | Early-adopter positioning, personal VPX fork installer, limited library/frontend |
| **VPinFE** | Open frontend + manager with themes, media, remote, API | Does not install VPX; young 3.0 rewrite; packaging and Deck support not turnkey |
| **PinballUX / ASAPCabinetFE / vPinOps** | Demand for native Linux frontends and simpler UX | Smaller scope, closed source, or early-stage |
| **Batocera / Recalbox** | Appliance images with VPX and multi-screen code generation | Not VPX-first; component lag; Wayland per-table window placement issues; not general desktop |
| **EmuDeck** | Mainstream Deck emulation onboarding | No VPX support; open feature request has no response |
| **Baller Installer (Windows)** | Users want one installer; VPX 10.9 changes the setup model | Windows-only, non-commercial PinUP terms, no Linux equivalent |
| **Arcade Punks / Pinball Emporium "loaded" builds** | Strong demand for ready-to-play bundles | Redistribute community tables and commercial content without clear rights; high legal risk |

Sources: [research/05-prior-art-ecosystem.md](research/05-prior-art-ecosystem.md) section 2.

### 7.2 User pain points

Community sources consistently surface: setup described as assembly and persistence, Wayland multi-window and focus failures, DOF/PUP inconsistency, table-version and script-patch mismatches, manual Steam Deck installs and Steam Input conflicts, missing keyboard-free and phone-based management, and unclear update/rollback paths. Users also gravitate to preloaded images because lawful table assembly is tedious. A compliant bundle cannot compete on preloaded content; it can win on setup, import guidance, validation, presentation, and reliability.

### 7.3 Legal and licensing constraints

| Item | Shipping position |
|---|---|
| VPX engine | GPLv3+ majority plus residual old MAME-style non-commercial files; third-party libraries have separate terms. Free/non-commercial distribution with notices and source compliance is the only safe initial scope; paid/commercial distribution needs a file-level audit or permission. |
| PinMAME / B2S / plugins | Mixed BSD-3, GPLv3+, GPLv2+, and old MAME-like terms. Include notices and source offers; do not claim the whole is GPLv3. |
| Frontends/tools | VPinFE MIT, ES-DE MIT, vpxtool Apache-2.0, PinReady GPLv3+, vPinOps proprietary, VPinOS repo unlicensed. Reuse only compatible code and assets. |
| ROMs | Never bundle or auto-download. User-supplied; validate ROM names, do not host files. |
| Tables, backglasses, PUP packs, colorizations, media | User-supplied unless individually licensed in writing. VPUniverse permits manual downloads and linking to file pages; forbids repackaging, bots, installers/managers downloading files, and bulk scraping. |
| VPS DB and VPinMediaDB | No licence file found. Do not ship dumps; seek written permission or fetch at runtime only if terms allow; keep provider abstraction and manual import. |
| Demo content | Ship only original or commissioned ROM-free tables with explicit redistribution terms, if any. No copied sample tables of unclear license. |
| Steam / Valve marks | No blanket emulator ban, but Steamworks SDK and GPL can conflict; Valve has blocked rights-sensitive listings. Treat Steam store as later and legal-gated. Avoid implying endorsement. |

**Not legal advice.** A license audit and counsel review are release prerequisites.

### 7.4 Docker verdict from the research

All tracks agree: Docker is suitable for reproducible builds, headless CI, and virtual multi-display test rigs (for example PinReady's virtual-cab and headless VPX/2D tools). It plays no role in the production runtime for Deck, desktop, or real cabinets. On immutable systems that need extra userland packages, Distrobox with rootless Podman is the better container wrapper, and even that stays an optional power-user path.

### 7.5 Open Tables feed model

- **"Free" is not a license.** A table, backglass, or media pack that is downloadable at no cost does not grant redistribution, automated retrieval, or permission to list it in a manager's catalog. Each feed entry needs an explicit license identifier, an SPDX license where possible, a license URL, and evidence that the author or rights holder permits redistribution and automation.
- **A curated signed feed is not scraping.** Plin's Open Tables feed is a human-curated manifest of original or explicitly licensed ROM-free tables, signed with Ed25519 and verified by the client. It never crawls community sites, bypasses login or download controls, or re-hosts files from VPUniverse, VPForums, or unlicensed metadata/media sources. Those sites remain manual browser links and manual imports.
- **Curation is a documented gate.** A curator reviews the license text, evidence URL, source URL, hash, ROM-free attestation, automation and redistribution permission, and third-party asset clearance before signing an entry. Human review reduces risk but cannot mechanically prove non-infringement; legal review remains part of VG-6.
- **Manual fallback stays the boundary.** When evidence is missing or a site forbids automation, the product falls back to manual download links and local import instead of weakening feed policy. Feed support is opt-in and off by default.

## 8. Shortlist handed to the architect

The research rules out building an engine, rebuilding a manager from scratch prematurely, Wine/Proton as the default, Windows-only frontends, Docker as production runtime, and shipping or scraping content. The credible candidate stacks are:

- **A. Native VPX 10.9 rebuilt for a portable glibc baseline + VPinFE 3.x as frontend/manager + a thin Plin onboarding, display, launch, and packaging layer.** Uses the strongest open-source components and puts Plin's effort where the gaps are. **Selected by the architect**, with the runtime built in a glibc 2.35 container, VPinFE 3.0.0 pinned with a Plin theme/bridge/patch series, and a Rust backend plus Svelte control UI.
- **B. Native VPX 10.9 + ES-DE 3.5 + VPX Manager for ES-DE.** More mature frontend, but two-process launch/focus choreography and a beta Linux manager. **Kept only as a timeboxed fallback if validation gate VG-3 fails.**
- **C. Native VPX 10.9 + Plin custom frontend/manager on top of vpxtool/vpin and VPinFE's headless API or `.info`.** Maximum control of the eye-candy and Deck UX, highest cost and schedule risk. **Rejected as the starting point; VPinFE's headless mode remains a fallback.**
- **D. VPX 10.9 built-in frontend + Plin setup/packaging companion.** Lowest frontend effort, weakest eye candy and management, beta-only. **Rejected as primary.**

Packaging shortlist: Flatpak primary for Deck/desktop, native cabinet profile or host helper, AppImage as optional offline fallback, Docker only for CI/test harnesses. The architect selected signed self-hosted Flatpak plus native cabinet packages and helper, with Docker confined to builds, CI, and virtual test fixtures. See [03-architecture-decision.md](03-architecture-decision.md) and [04-delivery-plan.md](04-delivery-plan.md).
