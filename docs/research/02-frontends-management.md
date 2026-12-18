# Frontends, Launchers, and Table Management (Linux Virtual Pinball)

**Research date:** 2026-12-18  
**Scope:** frontends/launchers, table/media management, multi-display and kiosk requirements, reusable prior art, build-vs-use options.  
**Method:** web research only (GitHub repos/releases, official docs/changelogs, vendor pages/forums, dated third-party reporting). No hands-on installation or runtime testing was performed. Statements are facts only when sourced; comparative ratings, effort estimates and recommendations are marked as **inference**. All URLs were accessed on 2026-12-18 unless noted.

---

## 1. Executive summary / bottom line

1. **The Linux pinball-frontend field changed substantially in 2025–2026 and is now crowded.** At least five native Linux, pinball-aware frontends/launchers exist or have active 2026 releases: **VPinFE 3.0.0** (MIT; 2026-12-14), **PinReady 0.32.2** (GPL-3.0; 2026-12-15), **ASAPCabinetFE 1.2.15** (GPL-3.0; 2026-12-06), **PinballUX 0.7.1** (MIT; 2026-11-07), and **vPinOps 1.0.10** (closed-source freeware; 2026-11-03). They differ sharply in maturity, scope and openness [1][2][13][14][17][19][21][29].

2. **VPinFE is the broadest open-source, pinball-aware Linux option and the closest existing thing to the requested bundle's "eye-candy frontend + table manager".** It combines multi-screen frontend windows (HTML/CSS/JS themes; official registry lists 11 themes), a browser-based Manager (scanning, VPS matching, VPinMediaDB art, ROM/PUP/altcolor/altsound imports, backups, collections, players/high scores), DOF/real-DMD support, imports from PinballX/PinballY/PinUp Popper, an extension system and an HTTP API [1][2][4][5][7][8]. However it is young (repo created 2025-02-20), v3.0.0 was released only four days before this research, the HTTP API docs label the API unstable, and the frontend depends on Chrome/Chromium (or a bundled Chromium "full" build) for its windows [1][3][6]. **Inference:** highest leverage, but a fast-moving dependency rather than a stable platform.

3. **PinReady is the strongest complementary setup/configurator and a credible simpler launcher.** It is a single self-contained Rust/egui/SDL3 binary targeting VPX 10.8.1 and 10.9, with screens, inputs, tilt/nudge, audio/SSF, DOF, ZeDMD, legacy-folder merge, VPS/VpinMediaDB enrichment and a polished multi-screen launcher/grid, but it is not a full library/media manager and has no documented plugin/API surface [13][14][15][16]. **ASAPCabinetFE** and **PinballUX** are narrower, smaller-community projects; ASAP explicitly targets 10.8.0/10.8.1 (10.9 not listed), and PinballUX has themes/customization still planned [17][19].

4. **Generic Linux frontends are mature but not pinball-native out of the box.** **ES-DE 3.5.0** (MIT on desktop; 2026-09-30) has the strongest generic controller/Steam Deck/theming/scraping story, but no native backglass/VPX table management; **VPX Manager for ES-DE** (GPL-3.0; Linux support first completed in v76 on 2026-06-14, v84 on 2026-12-18) bolts those on via a web manager, launch scripts and a separate SDL2 backglass companion [30][31][32][54][55][56]. **OpenBox 3.1.0** (AGPL-3.0; 2026-12-01) has a strong local-first library, Big Box controller mode, plugin API v2 and 417-route REST API, but is not VPX/backglass/DMD-aware [71][72][73]. Pegasus, Attract-Mode Plus and RetroFE remain viable but less pinball-specific; Pegasus has no versioned/weekly release since its 2024 weekly build; its latest is a rolling continuous build dated 2026-11-11 [64].

5. **The classic Windows cabinet frontends are still Windows-first or only entering Linux beta/commercial alpha.** PinUp Popper 2.0/PinUP Player 2.0 (Baller Installer July 2026) is Windows 10/11 only [78][80]. PinballX's stable line is Windows 7.41 (2026-11-19); its **Cross Platform beta** (7.38+, 2026-11-08) added multi-display support and asked for Linux/macOS testers, but is not yet proven parity [74][75][76]. HyperSpin 2 is now "out of beta" with a paid Platinum tier ($50 one-time) and a Linux x64 **alpha**, but remains closed/commercial and its Linux testing is in progress [81][82][84]. LaunchBox for Linux is a **native app announced for a January 2027 closed beta and Q2 2027 1.0**, not downloadable today [86][87]. **Visual Pinball Infinite 0.3.5** (GPL-3.0, 2026-12-14) is a notable new all-in-one Tauri/Svelte manager/launcher with achievements and 1–4 screens, but currently ships **Windows 10/11 only** [50][51][52].

6. **VPX 10.9 changes the build-vs-buy calculus.** Visual Pinball X 10.9.0 Beta 2 (2026-12-12, pre-release; 10.8.0 from 2025-01-29 is still the latest stable) now includes its own built-in mini frontend: table wheel/list, YAML themes, jukebox/attract mode, media capture, filters/sorts, `.info`/media management and cabinet multi-display media broadcast [38][40][41][42]. Theme sharing has already started (VPUniverse 10.9 theme category) [49]. A thin launcher is being commoditized; durable differentiation is in rich theming/eye candy, deep collection/table/asset management, cross-engine and Steam-game entries, kiosk/Steam Deck integration, metadata/backups/sync, and stable extension APIs.

7. **Table management is fragmented but converging on a shared substrate.** The emerging portable standard is the VPX folder-per-table layout plus per-game `.info` JSON (Info/User/VPX sections); VPX 10.9 maintains the `VPX` part and frontends maintain Info/User [39]. De facto metadata and media sources are **VPS DB** (`vpsdb.json`, a large community catalog) and **VPinMediaDB** (media keyed by VPS ID with MD5s), but **neither repository declares a licence** (GitHub API reports `license: null` for VPS DB; no licence file is listed for VPinMediaDB) [44][45][46][47]. ScreenScraper (account/rate limits), LaunchBox Games Database (proprietary), IPDB, Pinball Nirvana CSVs and VPDB (open-source server, GPL-2.0, but vpdb.io returned HTTP 522 during this check) are secondary/risky sources [30][95][96]. Existing managers each cover slices; no stable, open, Linux-native manager with a complete API and cross-frontend schema governance exists yet.

8. **Recommendation (inference): do not build a new manager or frontend from scratch as the first move.**
   - **Primary path:** adopt **VPinFE 3.x** as the frontend + manager base (MIT permits reuse; theme/extension/API surfaces exist), pin a known release, add a curated theme and your branding, and contribute fixes upstream. Pair it with **PinReady** as an optional setup wizard/fallback launcher if its configurator is better for the target audience.
   - **Alternative path:** use **ES-DE 3.5 + VPX Manager for ES-DE** where ES-DE's mature theme/controller ecosystem matters more than integrated backglass and single-app simplicity (Linux manager path is new/beta).
   - **If custom UI is required:** build a thin frontend/theme layer on a portable local catalog (`.info` files as source of truth, SQLite/FTS5 as index), reuse `vpxtool`/`vpin` for `.vpx` inspection/optimization and VPinFE's Manager/API (headless) or vpin-studio/vpxtool for management; do not duplicate metadata scraping or `.vpx` parsing. Only extend the built-in VPX 10.9 frontend with YAML themes if VPX-only, beta-tolerant and minimal-effort is acceptable.
   - **Do not** base this bundle on LaunchBox for Linux (unavailable until 2027+), PinballX Cross Platform (beta), HyperSpin 2 (Linux alpha/paid/closed), PinUp Popper/PinballX stable/VPI (Windows-only), or a Docker-contained player frontend.
   - **Docker:** unsuitable for the player/frontend itself (needs display server/Wayland/X11, GPU/Vulkan, `/dev/input`, audio, focus ownership, Steam/Steam Input and VPX); useful for CI, build/reproducibility, headless manager/server components or a virtual test cabinet like PinReady's Docker fixture [14]. **Inference.**

---

## 2. Comparison matrix of frontends and launchers

**Legend / basis:** Native Linux = runs on Linux without Wine/Proton. "Controller/kiosk" and "themes" are capability summaries from docs/release notes. "Multi-display" means pinball-role displays (playfield/backglass/DMD/topper). "Integration effort" is **inference**: Low = package/configure; Medium = write themes/scripts/glue or accept rough edges; High = build/modify substantial code. Release dates are as published by the linked source.

### 2.1 Pinball-specific frontends and managers

| Project (latest) | Native Linux | Licence | Controller / kiosk / attract | Themes / eye candy | Multi-display pinball handling | VPX table management | Extensibility / API | Activity 2025–26 | Integration effort (inference) |
|---|---|---|---|---|---|---|---|---|---|
| **VPinFE 3.0.0** (2026-12-14) [1][2] | Yes: Linux x64 + ARM64, unpack-and-run zip; AUR package [1][3] | MIT [1] | Keyboard/gamepad remapping, cabinet mode, attract mode (idle/random), loading screens/launch audio, Remote web UI for phone [1][4][5] | HTML/CSS/JS multi-window themes; theme contract v1/v2; official registry lists 11 themes; theme install/update/active management [5][8] | 3 windows (playfield, backglass, scoreview) + topper; per-screen selection/overrides, rotations, DPI/playfield media rotation, cabinet/desktop layouts; multi-device [1][4][5] | Deep: folder scan, VPS match, VPinMediaDB fill, 22 media kinds, ROM/PUP/altcolor/altsound imports, `.info` schema 3 manifest, backups, imports from PinballX/PinballY/PinUp Popper, mobile `.vpxz` send, DOF/real DMD [1][2][4] | Python extensions (trusted/unofficial lists, dialogs, jobs, events, lists); versioned HTTP API `/api/v1` (docs: unstable); CLI `--headless`, `--configdir` [1][6][7] | Very high; v3.0.0 is 4 days old (preceded by betas per release index); repo created 2025-02-20 [1][2][9] | **Low–Medium:** best functional fit; budget for fast-moving upstream, Chrome/Chromium requirement, API churn |
| **PinReady 0.32.2** (2026-12-15) [15][16] | Yes: Linux x64 + ARM64; single binary, static SDL3/SQLite [13][14] | GPL-3.0-or-later [13][14] | Controller-first wizard + grid (flippers/start/magna), on-screen keyboard/search, loading progress, 20+ languages [13][14][15] | Built-in layouts incl. 3D arcade, carousel/coverflow/cards/stack/wheel; procedural art/backglass extraction from `.directb2s`; no external theme SDK documented [14][15] | 1–4 screens launcher layout (table grid, backglass preview, DMD/topper covers), screen assignment by size, rotation; cabinet DOF lights via `pinupmenu`, ZeDMD [13][14][15] | Medium: scans folder-per-table, VPS matching/updates badge, VPinMediaDB art/audio, legacy-folder merge (copy/move/symlink with dry-run), settings written format-preserving, script patches reference [13][14] | No documented plugin/API; CLI flags (`--list-tables`, `--merge`, `--print-paths`); `EGUI_INSPECTION` MCP test harness (off by default) [14] | Very high; targets VPX 10.9 (and 10.8.1), frequent releases [14][15][16] | **Low–Medium:** ideal configurator/setup companion; lacks full manager, themes and extensibility |
| **ASAPCabinetFE 1.2.15** (2026-12-06) [18] | Yes: Linux (Ubuntu/Debian and Arch builds); multi-monitor; code C++20/Dear ImGui/SDL2, VLC/FFmpeg [17][18] | GPL-3.0 [17] | Keybind + joystick; editor spreadsheet/fuzzy search/launch test; planned attract mode [17] | Customizable ImGui frontend + generated DMD/topper art; no external theme engine documented [17] | Playfield, backglass, topper, DMD; uses `VPinballX.ini` geometry; per-display configuration [17] | Medium–high: editable table metadata overrides, VPSDb matching, VPinMediaDB + LaunchBox DB art, script patching, VPin/VPXTool flags; editor lists media/assets; README states compatibility with 10.8.0/10.8.1 only [17][18] | No plugin/API documented; external `vpx-gui-tools` editor integration planned/in beta [17] | High; frequent releases, but known bugs (sound card required, early-stage media/DB behavior) [17][18] | **Medium–High:** early, narrower ecosystem and no 10.9 claim |
| **PinballUX 0.7.1** (2026-11-07) [20] | Yes: .deb (Ubuntu) + x86_64 AppImage; Python/PyQt6/GStreamer; glibc 2.35+ AppImage [19][20] | MIT [19] | Keyboard + joystick mapping; flipper wheel navigation; loading overlay; no attract/kiosk mode documented [19] | Fixed arc curved wheel with audio/video previews; themes/customization and advanced sorting listed as planned [19] | Playfield, backglass, DMD/FullDMD, topper; screen-number config, rotations, DMD mode [19] | Basic: scans tables to SQLite, media file naming convention, Table Manager with FTP download from ftp.gameex.com (credentials required), Pinball DB CSV import, HyperPin/PinballX media-pack ZIP import; no VPS/VPinMediaDB matching documented [19] | No documented API/plugins; config JSON/SQLite; Python source forkable [19] | Medium; v0.3.x–0.5.0 Oct–Nov 2025, v0.6.0 May 2026, v0.7.0/0.7.1 Nov 2026; small project (23 stars) [19][20] | **High:** easiest to fork for a simple Qt frontend, but least capable manager |
| **vPinOps 1.0.10** (2026-11-03) [29] | Yes: Linux x64 zip; tested on KDE Plasma and Hyprland (Wayland) only; X11/other desktops untested [21][23][24] | **Proprietary freeware**: source not published; no modification/derivatives; free redistribution of unmodified release only [28] | Flipper/cabinet-button actions, remappable keys/buttons, held table tray for failures, tray app, no installer; OpsLink web remote from phone/PC [21][22][24][26] | Fixed media-first wheel with playfield video/stills and backglass/DMD; theme customization not documented as an SDK [22][26] | Playfield + backglass + DMD on own screens; writes screen settings immediately before launch; desktop layout; WMS cabinet tested KDE/Hyprland; does not inhibit screensaver/idle on Linux [22][24] | Medium: folder layout import with per-file slots, VPS matching, VPinMediaDB fill, per-table `.info`/assets ledger, VPS/launch diagnostics; never downloads tables/ROMs; Steam Pinball FX/Pinball FX Midnight on Windows/macOS only, **not yet Linux** [21][22][23][24][26][27] | No public extension API; OpsLink LAN control plane; docs mention roadmap; source closed [21][22][24][28] | High; released 1.0 in Sep 2026, active fixes through Nov 2026 [29] | **Low:** for flatpack/zip UX on supported desktops, but closed source, narrow Linux testing and no extensibility |
| **VPX Manager for ES-DE** (v84, 2026-12-18) [31] | Linux Beta: PyInstaller app (glibc 2.27+), first complete Linux support v76 (2026-06-14); AppImages x86_64/ARM64 [30][32] | GPL-3.0 [30] | Inherits ES-DE controller navigation; adds backglass companion and returns focus to ES-DE after table exits [30] | **Not a frontend**; relies on ES-DE themes; adds custom backglass art screen [30] | Secondary-screen backglass companion (SDL2); handles per-table screen info/settings; ES-DE itself has no desktop backglass [30] | Very deep: VPS matching/renaming/updates, ROMs, backglass, PUPacks, AltColor/AltSound, VPMU Spike 1/2 builder, NVRAM, script patches, Serum/Pac2VNI, head tracking, VPX app/settings install/backup/restore, mobile packaging, manual reader [30][31] | No plugin/API documented; local web server on port 8746; code/backend/frontend repo; not clear an external API is supported [30] | Very high; multiple releases per day in Dec 2026; 9 stars; macOS-first with new Linux branch [30][31] | **Medium:** strong management complement to ES-DE; Linux beta and two-app/process choreography |

### 2.2 Built-in and general-purpose Linux frontends (and management tools)

| Project (latest) | Native Linux | Licence | Controller / kiosk / attract | Themes / eye candy | Multi-display pinball handling | Pinball/table management | Extensibility / API | Activity 2025–26 | Integration effort (inference) |
|---|---|---|---|---|---|---|---|---|---|
| **Visual Pinball X 10.9.0 Beta 2 built-in frontend** (2026-12-12) [41] | Yes, within VPX on Linux/macOS/Windows [38][41] | GPL-3.0-or-later (some legacy-licensed files) [43] | Flipper/arrow/touch navigation; jukebox (attract) after idle with `attract: true`; not a desktop launcher for other apps [40] | YAML layout themes (media, text/markdown, wheel, list; aspect variants); bundled `base` + `vertical-carousel`; community themes appearing [40][49] | Broadcasts selected table media to configured backglass/scoreview/topper displays; cabinet/desktop/FSS/XR presentations; capture for each display [40] | Edits `.info` title/description/manufacturer/year/authors/rating/favorite/tags; media manage/delete; capture playfield/backglass/scoreview/topper media; filter (favorites/tag/manufacturer/decade) and sort; scans `.vpx`/`.vpz`/pack folders; no online metadata/media fetch [38][40] | No general plugin API for the frontend; VPX 10.9 has engine plugins (`PinMAME`, B2S, PUP, DOF etc.), and YAML themes are data-only [40][41] | Beta 2 replaced withdrawn Beta 1; 10.8.0 remains latest stable (2025-01-29) [41][42] | **Low:** if VPX-only and beta acceptable; limited eye candy/cross-app catalog, no manager backend |
| **ES-DE 3.5.0** (2026-09-30) [56] | Yes: AppImages x64, aarch64, Steam Deck; AUR; Flatpak via RetroDECK [54][56] | MIT on Windows/macOS/Linux; Android is paid/partially closed [59] | Strong controller navigation, Steam Deck-friendly, kiosk/screensaver, play-time tracking, custom collections [55][57] | Rich curated theme downloader, variants/color schemes/aspect ratios; animation/Lottie features [55][58] | Desktop ES-DE has no backglass/DMD output; 3.5 added per-system/per-game "other screen" only for dual-screen Android [55][56] | No VPX-specific management; generic systems/gamelists and scraping (ScreenScraper/TheGamesDB) [55] | No documented plugin API; themes/gamelists XML/meta; 3.5 added .desktop Path parsing [55][56] | High; 3.4.0 Nov 2025, 3.4.1 Apr 2026, 3.5.0 Sep 2026 [55][56][57] | **Medium:** mature UI/themes; pair with VPX Manager for pinball capabilities |
| **OpenBox 3.1.0** (2026-12-01) [72] | Yes, primary target: AppImage x64/aarch64, Flatpak, SteamOS/Steam Deck Game Mode (`--game-mode`) [71][73] | AGPL-3.0 [71] | Big Box controller mode, arcade room/kiosk mode, attract/screensaver, on-screen keyboard, 5 locales, Steam Game Mode [71][73] | Six stock themes + custom themes; Big Box fullscreen Stage/Hybrid/CoverFlow layouts [71] | None native (no backglass/DMD/playfield role output; generic multi-window not documented); Game Mode/gamescope presets yes [71][73] | Generic library: LaunchBox XML import, Steam/Heroic/Lutris/Faugus/ROM/emu definitions, media providers (LaunchBox DB, ScreenScraper, SteamGridDB, EmuMovies), saves/backups; not VPX-aware [71][72] | Strong: `/api/v2` 417 routes, token auth, Plugin API v2, webhooks, deep links, portable `library.json` + SQLite FTS5 projection [71][72] | Very high; 1.19 Oct 2026 → 3.0 Nov 20 → 3.1 Dec 1 2026 [71][72] | **High** to add pinball multi-display/VPX semantics; **Low–Medium** if only generic library needed |
| **Pegasus Frontend** (rolling continuous build 2026-11-11) [64] | Yes: Linux desktop/embedded; Flatpak, AUR, deb; SDL2/X11/GStreamer [60][61] | GPL-3.0 [65] | Gamepad + configurable input, live theme reload, portable mode; no pinball-specific attract/kiosk wizard [60][65] | Very deep QML/JavaScript themes with full control, shaders, animations; theme gallery [60][61][62] | No pinball-aware backglass/DMD; theme can open multiple windows only via Qt/QML hacks (not documented pinball support) [62] | ES gamelist/Steam metadata recognition; no table/ROM/media manager; scripting hooks on events (`game-start`, `game-end`, etc.) [60][63] | QML theme API (`api.collections`, `api.allGames`, keys/memory/device); external event scripts [62][63] | Continuous build Nov 2026; last weekly release Oct 2024 [64] | **Medium:** great theme canvas, but you would build pinball management/multi-display yourself |
| **Attract-Mode Plus 3.2.3** (2026-04-03) [67] | Yes: Linux deb packages (Ubuntu 22.04 amd64; Debian bookworm/bullseye arm64/armhf; KMS/X11), macOS, Windows [67] | GPL-3.0-or-later [67] | Arcade joystick/spinner/gamepad focus; attract mode; configurable input [68] | Squirrel-scripted layouts/plugins, video, shaders; separate `config/` restructure in 3.2.0 [66][68] | Multi-display support exists in original Attract-Mode; no VPX backglass/DMD/role automation [66] | General command-line emulator frontend, filter lists; no VPX metadata/media manager [66] | Squirrel scripting + plugins/layouts [66] | Active: 3.2.0 Dec 2025, 3.2.1 Feb 2026, 3.2.2 Feb 2026, 3.2.3 Apr 2026 [67][68] | **Medium–High:** capable scripting base, no pinball semantics |
| **RetroFE / CoinOPS fork** (2504.2, 2025-05-05) [69] | Linux/macOS/Windows builds possible; CoinOPS packages mostly Windows, community Linux builds [69][70] | GPL-3.0 [70] | Arcade/kiosk focus; attract-mode launch added Mar 2025; joystick/keyboard [69] | File-based XML layouts/themes, video/image animations, per-monitor caching [69][70] | Per-monitor caching; no VPX backglass/DMD/settings awareness [69] | File/XML collections and launchers; no VPX metadata/media management [69][70] | File-based config/launchers, no pinball API [70] | Active fork (repo updated Aug 2026); latest release May 2025 [69] | **High** for pinball-specific UX |
| **vpin-studio 6.0.5** (2026-12-16) [35] | Server runs on Linux (JRE bundle) for standalone VPX; no Linux GUI client documented; server skips Windows-only features [33][34][35] | MIT [33] | Not a frontend; management/competition/players/achievements; pause menu/overlay on cabinet display; Windows-only DOF/DOFLinx/recorder/Popper/PinballX/PinballY integrations skipped on Linux [34] | N/A (management UI with themes; not eye-candy frontend) [35] | Reads/writes standalone VPX table folders, backglasses, high scores; does not use `.info`/media folders per Linux doc [34] | High: table scan/upload/move/copy/clone/rename, VPS match, backglasses, ROMs/NVRAM, media, high scores, achievements, MCP endpoint, REST-like API [33][34][35] | REST API (per release notes; no password warning), MCP endpoint, Java codebase [35] | Very high; 6.0.x Dec 2026 [35] | **Medium:** excellent management/competition service; Linux client/UX gap for a desktop bundle |
| **vpxtool 0.40.5** (2026-12-11) [37] | Yes: Linux/macOS/Windows single binary / cargo [36] | Apache-2.0 [36] | Text UI frontend (keyboard/controller-mapped keys), search, recent/most-played, play log [36] | None (terminal UI) [36] | None [36] | CLI/TUI: info, index, audit, verify MAC, optimize (webp/opus/flac/shrink), extract/assemble, packs/VPZ/VPXZ, script/VBS, NV ram/high scores, ROM name, diff [36] | CLI + Rust `vpin` library ecosystem; not a service API [36][53] | Active; 0.38 Oct 2026 → 0.40.5 Dec 2026 [37] | **Low** as embedded tooling/backend; not eye candy |

### 2.3 Windows-first, commercial and emerging options

| Project (latest) | Linux status | Licence / cost | Controller / kiosk / attract | Themes / eye candy | Multi-display pinball | Management | Notes / integration |
|---|---|---|---|---|---|---|---|
| **PinballX** stable 7.41 (2026-11-19); **Cross Platform** beta 7.38+ (2026-11-08) [74][75][76] | Stable: Windows. Cross-platform builds target Linux/macOS/Android; 7.38 "feature complete" beta added multi-display and asked for Linux/Mac testers; 7.40 Android launches VPX [75][76] | Freeware (closed source) [74] | Cabinet controls/joystick; desktop modes; PinballX has long-standing cabinet UX; not verified on Linux yet [74][75] | Mature cabinet media themes; high-res artwork/video; APNG/GIF support added [74][75] | Multi-display (backglass/DMD) in stable Windows; cross-platform 7.38 adds multi-display, test stage [74][75] | VPDB integration (vpdb.io), database/media support, table launch [74][77] | **Watch, don't depend on** cross-platform beta for 2026 bundle; Windows stable remains reference UX |
| **PinUp Popper 2.0 / PinUP Player 2.0** (Baller Installer July 2026) [78][79][80] | Windows 10/11 64-bit only [78][80] | Freeware, closed source; third-party guide notes non-commercial/cabinet-builder terms to check [80] | Cabinet-button navigation; active multi-screen video backglass (PuP packs); attract; polished cabinet UX [79][80] | Rich video/PUP-pack ecosystem and themes [79][80] | Playfield/backglass/DMD/topper via PinUP Player/Display; Windows display stack [79][80] | PuP pack/media management, multi-emulator (VPX/FP/FX) config; no Linux runtime [80] | **Reject** for native Linux; Wine/Proton not established (no verified recipe) |
| **HyperSpin 2** (released; Dec 2026 updates) [81][85] | Linux x64 **alpha** for Bazzite, SteamOS Desktop Mode, Ubuntu; testing in progress; x64 only; most store launcher plugins Windows-only [82][83] | Closed/commercial: free tier with evaluation watermark, 8 s launch delay, 10 active wheels, no attract mode; **$50 one-time Platinum** removes limits, adds attract/profiles/intro/outro [84] | Controller-first; animated wheels/3D coverflow; attract mode only Platinum [81][84] | Large theme ecosystem (site claims 3,419 themes), HyperTheme designer/PSD import, marquee/overlay apps [81][84] | HyperMarquee gives marquee artwork/video a separate display; HyperScore second-screen scores; **no VPX backglass/DMD placement documented** [81][82] | HyperHQ setup/import/media; Dec 2026 changelog mentions Visual Pinball theme selection; not a VPX asset manager [85] | **Reject as core base** today: closed, paid, Linux alpha, unclear VPX cabinet depth |
| **LaunchBox / Big Box** [86][87] | Windows product today; native **LaunchBox for Linux** announced in 2026, pre-orders Nov 2026 (closed before check), **closed beta January 2027**, **1.0 Q2 2027**; separate licence; no download yet [86][87][88] | Proprietary; Linux licence separate from Windows licence [86][87] | Linux app will have dedicated controller mode (Big Box not a separate Linux app) [87] | Mature Windows theme ecosystem; Linux themes/plugins not portable per FAQ [87] | Windows Big Box no pinball role automation; Linux details TBD [87] | Windows LaunchBox metadata/media library; Linux app plans emulator auto-setup, Proton/prefix management, storefront imports, LaunchBox XML migration [86][87] | **Not available now; monitor for 2027** |
| **Visual Pinball Infinite 0.3.5** (2026-12-14) [52] | **Windows 10/11 only** (x64, DirectX 12); requires AVX for VPX 10.9 per release notes [50][52] | GPL-3.0-or-later; source on GitHub [51][53] | Full-screen cabinet mode across screens; controller/cabinet buttons; library, pause menu, achievements [50] | Tauri + Svelte web UI; covers/media library, pause menu; not described as theme SDK [50][53] | 1–4 screens placed by drag/map, presets, per-table overrides, rotation; score display placed inside backglass window; writes VPX settings [50] | Very broad: VPS browser/missing-file matching, archive dropping, media maker, PinUP/AltSound/color DMD, ROM checks, Future Pinball/Pinball FX/SPIKE 2 entries, VPX 10.9/10.8.0 switching, settings/script editor [50][52] | No documented public API/plugin; blocks from VPX; compiled Rust/Svelte; very new (first releases Nov 2026, 4 stars) [51][52] | **Watch closely**; no Linux build now; architecture and feature scope overlap VPinFE/VPX Manager |

### 2.4 Store/compatibility launchers and OS wrappers

| Option | Linux status | What it gives | Limits for pinball |
|---|---|---|---|
| **Steam Big Picture + non-Steam shortcuts** | Native Linux/Steam Deck [89] | Full-screen controller UI, Steam Input remapping, overlay, unified library, Proton launch of Windows pinball games [89] | No VPX table metadata/manager, no per-table settings, no backglass/DMD placement; overlay/controller behavior for non-Steam shortcuts depends on the launcher/DRM (inference; not guaranteed just by adding a shortcut); custom art is cosmetic only |
| **Heroic Games Launcher** (2.21 added Console Mode Apr 2026; 2.22 added install/update there; 3.0 beta Nov 2026 adds Steam/itch.io) | Native Linux (Flatpak/AppImage/deb/rpm/pacman/arm64), Windows, macOS [92][93] | Fullscreen controller-friendly store frontend; runs Windows games through Wine/Proton; custom artwork [92][93] | Not VPX-aware; could launch Pinball FX (Epic or eventually Steam) but no table-level or cabinet features |
| **Lutris / GameHub** | Native Linux [100][94] | Lutris provides access to Steam/Epic/GOG/Humble libraries and Wine/MAME/emulator runners; GameHub (Tauri) unifies Steam/Heroic/Lutris/Bottles/manual games with a PS3-XMB-like Console Mode [100][94] | General game launchers; no backglass/DMD, VPX settings or table media management; no native pinball controller/kiosk semantics documented |
| **Steam/Proton pinball games** | Pinball FX (app 2328760): ProtonDB Gold; SteamDB Steam Deck "Playable" (tested Sep 2024; external controllers may need manual switch) [90][91] | Playable via Steam/Proton; good candidates as extra entries in a unified frontend (invoke Steam/URI) | Table-level Pinball FX entries need custom parsing; VPinOps supports them on Windows/macOS only; Linux frontend must integrate Steam launch/return itself [27] |
| **VPinOS 1.1.19** (2026-12-17) [11] | Debian 13 + Hyprland + Linux 7.1/Mesa 26.1 appliance ISO (x86-64); live or installed; bundled vpinball 10.9.0 + VPinFE 3.0.0; optional VR via WiVRn; menu, VPinOS Configuration, boot-to-frontend; default password + SSH enabled (change it) [10][11][12] | Turnkey boot-to-pinball OS with integrated updates, VPinFE settings/theme, sample tables | Beta; not a general-purpose desktop; x86-64 Vulkan PC only; not Steam Deck handheld UX; no licence file listed [10][11]; **inference:** useful packaging/appliance reference, not for Deck bundle |

---

## 3. Table-management landscape and gaps

### 3.1 Data, file layouts and metadata sources

**The shared substrate** (from VPX 10.9 `FileLayout.md`) [39]:

- One folder per table; optional table override `<table>.ini` and `<table>.<profile>.ini`; `.vbs` sidecar script override; `.nix`/`.scv` layouts; backglass `.directb2s`/`.B2SPro`; `altsound/`, `serum/` (`.cROMc`), `vni/` (`pin2dmd.pal`/`.vni`), `pupvideos/`, `pinmame/` (ROMs/nvram/cfg/alias), `music/`, `scripts/`, `user/`, and frontend `medias/` named `(Type) name.ext` (open-ended slot types, e.g. `(Playfield)`, `(Backglass)`, `(ScoreView)`, `(Topper)`, `(Wheel)`, `(GameInfo)`, `(Audio)`, `(AudioLaunch)`) [39].
- **`.info` JSON** is explicitly a frontend-shared, distributed database: `Info` static facts (`Title`, `Authors`, `Manufacturer`, `Year`, `VPSId`, `IPDBId`), `User` frontend/user fields (rating, favorite, LastRun, StartCount, RunTime, tags), `VPX` written by VPX (version/run stats). VPX only updates the `VPX` section of an existing file and never creates it [39].
- **Settings locations are versioned in 10.9**: VPX keeps settings per minor version (e.g. `~/.local/share/VPinballX/10.9`); older `10.8` directories remain separate; plugins bundled with 10.9 change what "installing components" means [38][39][41].

**Metadata/media sources used by existing tools:**

| Source | What it provides | Access / licence status (checked 2026-12-18) | Used by | Risks |
|---|---|---|---|---|
| **VPS DB** (`VirtualPinballSpreadsheet/vps-db`, `db/vpsdb.json`) [44][45] | Game identities, manufacturer/year/type/themes, release versions/authors/mod/features/links, VPS IDs, ROM hints | Public GitHub repo; **GitHub API `license: null`**, no README/declared licence found [45] | VPinFE, PinReady, VPX Manager, ASAP, vPinOps, VPI, vPin Studio; VPS Database legacy mirror [4][14][30][45][48] | Redistribution is legally unclear without permission; data accuracy/coverage community-dependent; schema/IDs can change; runtime network fetch |
| **VPinMediaDB** (`superhac/vpinmediadb`) [46][47] | Wheel/backglass/playfield/DMD/FSS/cab/flyer/real-DMD images, audio, table/backglass/DMD videos; 1k/4k variants; URLs + MD5s keyed by VPS ID | Public GitHub repo; **no licence file listed; GitHub license endpoint returns 404** [46][47] | VPinFE, VPX Manager, PinReady, ASAP, vPinOps, VPI [4][14][17][27][30] | Same licensing issue; hotlinked GitHub raw content (rate/availability); MD5s help detect changed/owned files but not legal permission |
| **LaunchBox Games Database** | Box art/metadata/media for generic and pinball titles (ASAP uses LaunchBox DB; OpenBox syncs it) | Proprietary service; scraping/API terms not open (no open licence found) | ASAPCabinetFE, OpenBox [17][71] | Terms-of-service/reuse risk; availability; pinball metadata quality unverified |
| **ScreenScraper** | Scraped metadata/media (ROM hashes), used by ES-DE and VPX Manager | Account/developer credentials, throttling/rate limits (VPX Manager README asks for ScreenScraper login; VPinFE/OpenBox mention throttling) [30][71] | ES-DE via its scraper settings; VPX Manager | Account dependency, rate limits, ToS; weak for very new VPX mods |
| **VPDB (vpdb.io)** | Community virtual-pinball database + open REST API (server GPL-2.0; PinballX integration) [77][95] | Server source GPL-2.0; **vpdb.io returned HTTP 522/timeout during checks** [95][96] | PinballX historically; VPI credits VPin Studio matching, not VPDB | Availability uncertain (522 on check); API terms/keys; not used by newest Linux managers |
| **IPDB** | Real-machine IDs/facts via `IPDBId` | IDs referenced in `.info`; scraping/API terms not investigated | VPX `.info`, VPS metadata | Not a media API; licensing/terms need checking before scraping |
| **Pinball Nirvana spreadsheet / Pinball DB CSV** | Table metadata/name/year/manufacturer/authors CSV | Community spreadsheet export; no formal licence/API | PinballUX | Manual process; stale/unstructured |
| **Pinball Primer** | Rules/guides linked from VPS | Linked externally; CC BY-NC-ND 4.0 per VPI credits [53] | VPinFE, PinReady, VPI | Non-commercial/no-derivatives; must link not copy/redistribute |

**Key standardisation observation:** VPinFE 3.0 uses `.info` schema 3 (including a `vpinfe.manifest` with per-table SHA-256 hashes, source hashes, assets, guides) and rewrites/backs up older `.info` files; VPX 10.9, VPX Manager and others also read/write `.info` [4][39]. **Inference:** multi-tool writes to the same `.info` are an interoperability hazard (schema drift, unknown-field preservation, concurrent edits during play); any bundle should pick one authority for writes and back up before modifying.

### 3.2 Existing management capability matrix

| Capability | VPinFE 3.0 | VPX Manager for ES-DE | vPin Studio 6.x | PinReady | ASAPCabinetFE | PinballUX | vpxtool | VPX 10.9 frontend |
|---|---|---|---|---|---|---|---|---|
| Scan folder-per-table / detect `.vpx` | Yes [1] | Yes [30] | Yes [33] | Yes [14] | Yes [17] | Yes [19] | Yes [36] | Yes [40] |
| Match/normalise metadata via VPS | Yes [4] | Yes [30] | Yes [33] | Yes [14] | Yes [17] | No (Pinball DB CSV) [19] | Metadata extraction only [36] | No (local edit only) [40] |
| Detect table updates | Yes (VPS discovery; skip/ignore; replace file keeping game id) [2][4] | Yes (monitors files) [30] | Yes [33] | Yes (owned-edition arrow) [15] | Yes (flags) [17][18] | No [19] | Audit/verify only [36] | No [40] |
| Download/locate missing media | VPinMediaDB, backglass extraction, recording [1][4] | VPinMediaDB + ScreenScraper + backglass/image customization [30] | Backglass manager/media; no `.info` use on Linux [34] | VPinMediaDB audio/art + `.directb2s` thumbnails [14][15] | VPinMediaDB + LaunchBox DB [17] | FTP GameEx + media-pack ZIPs [19] | No | Capture own media only [40] |
| ROM / alt assets (PUP, AltColor, AltSound, NVRAM) | Imports ROMs, PUP packs, altcolor, altsound; does not download ROMs; `.dif` patches [1][2] | Guides import, builds VPMU sets, NVRAM fixes, Pac2VNI/Serum, PUP/altsound, script patches [30] | ROMs/NVRAM/backglass/table scan; Windows tools for many extras [34] | Legacy folder merge only; script patch reference [14] | Media/assets listing, script patching; no ROM acquisition [17] | Basic media files, no ROM manager [19] | ROM name, scripts, packs, optimize; no acquisition [36] | No (except plugin runtimes) [40] |
| Per-table settings / scripts | `.ini`/settings editor, table overrides, commands, `delete_nvram_on_close`, `.dif` patch [1][2][4] | INI/VBS settings editor, script patch, NVRAM, head tracking [30] | Move/copy per-table files, `.nix`/`.scv`, aliases, 10.9 paths [35] | Format-preserving INI writes; `--merge`; reads VPX per-table settings [14] | Uses INI auto-layout; metadata overrides [17] | Writes `VPinballX.ini` joystick/screen settings [19] | Extract/assemble/optimize/audit [36] | Edits `.info` metadata only; media delete [40] |
| Backups / versioning | Backup before changes; Backups page restore; `.info` copies; MD5/SHA-256 manifests [2][4] | VPX app/settings backups, per-release install backups [30][31] | Table move/copy/backup/restore; backups include all backglasses [35] | Merge strategies (copy/move/symlink) + dry-run; no full backup system [14] | Clear cache/backups in editor; no versioned backup system [18] | Database as source of truth; no backup manager documented [19] | `--backup` before optimize; `verify` MAC [36] | Texture cache eviction only [40] |
| Play stats / favorites / collections / high scores | Play count/time, players, high scores, ratings, favorites, smart/manual collections [1][2][4] | Not described (ES-DE play time exists separately) [30][55] | High scores, achievements, competitions, players [35] | Play count/time display (from metadata) [18][14] | Play count/time metadata; no competition [18] | Play stats saved; play counts [20] | Play log, recent/most played, high scores [36] | Favorites/tags/ratings, play count/time, but no custom collections; filters by favorite/tag/manufacturer/decade [40] |
| Multi-device / remote | Manager/Remote/API over LAN; device discovery/pairing, send tables, update/restart, mobile `.vpxz` [1][2][4] | Local web UI (port 8746) potentially reachable on LAN; no device mesh [30] | Client/server multi-cabinet model; Linux server, client remote [33][34] | None | Local app/editor | Local app | Local CLI | Local only |
| API / automation / plugins | Extensions + `/api/v1` (unstable) + CLI [6][7] | Not documented [30] | REST-like API + MCP endpoint; no password warning [35] | CLI only [14] | No documented API | No documented API | CLI/library [36] | None for frontend |
| Linux maturity | Native x64/ARM, young, fast churn [1][2][3] | Linux beta since Jun 2026; macOS-first lineage [30][32] | Linux server only; Windows-only feature gaps [34] | Native x64/ARM, self-contained, VPX 10.9-focused [14][15] | Native Linux; known bugs; 10.8.x only [17][18] | Native Linux AppImage/deb; simplest scope [19][20] | Native cross-platform CLI [36] | Native VPX builds; frontend is beta [38][41] |

### 3.3 What an eye-candy pinball frontend specifically needs

| Requirement | Why it matters for pinball cabinets/Deck | Current coverage / gaps (as of 2026-12-18) |
|---|---|---|
| Wheel/logos + box/playfield art | Fast browsing, visual identity | VPinFE, PinReady, ASAP, PinballUX, vPinOps, VPX 10.9 themes; generic ES-DE/OpenBox/Steam can show covers/wheels via system art |
| Backglass/video preview and DMD/topper media | Eye candy and attract-loop appeal; video-heavy themes are the norm | VPinFE/ASAP/PinReady/PinballUX/VPX 10.9 support multi-screen media; HTML themes (VPinFE) most flexible; OpenBox/ES-DE themes lack native pinball role windows; Chromium/WebKit video codec gaps exist (VPinFE notes HEVC unsupported; slim build needs installed Chrome; WebView/WebKitGTK risks) [1][3][71] |
| Play count, favorites, collections, high scores | Personal library + replay motivation | VPinFE deepest combined; VPX 10.9 favorites/tags/play count; ES-DE/OpenBox play tracking; PinballUX/ASAP weak |
| Controller/cabinet navigation and on-screen search | No keyboard/mouse at cabinet; Steam Deck controls | PinReady/VInFE/VPX 10.9 have search or wheel input; PinReady adds on-screen keyboard (v0.32.0); VPinFE input remap includes pads/keys; VPinOps maps actions to cabinet buttons; generic frontends rely on keyboard-to-joystick mapping or Steam Input |
| Instant launch and reliable return/focus | The core cabinet loop: wheel → game → wheel, no desktop/menu flash | Hardest part on Wayland/X11; vPinOps writes screen settings immediately before launch and emphasizes focus; VPinFE has experimental GNOME focus add-on and per-launcher screen handling; PinReady hides covers while table starts; VPX 10.9 returns to frontend; Wayland focus/positioning remains desktop-dependent [4][22][24][40] |
| Kiosk / attract mode / startup | Boot straight into wheel; idle rotation; no OS chrome | VPX 10.9 jukebox + YAML attract flags; VPinFE attract + splash/loading; VPinOps tray app; OpenBox kiosk/Big Box; ES-DE screensaver; VPinOS boot-to-frontend; PinReady auto-install/menu shortcuts but attract mode not yet; ASAP attract planned [10][17][40][55][71] |
| Multi-display (1–4 screens) mapping, rotation, DPI, mixed resolutions/refresh | Cabinet playfield (often portrait/rotated), backglass, DMD, topper | VPinFE (up to 3+topper; screenshot/rotation handling), PinReady (1–4), PinballUX, ASAP, vPinOps (3), VPX 10.9 (cabinet broadcast/capture); Wayland compositor rules/window placement are the weak link; KDE/Hyprland tested in vPinOps, a VPinFE user reported all screens landing on the mouse-cursor monitor on Ubuntu 26/Wayland [23][99][3] |
| Per-table screen/settings overrides | VPX geometry differs per table; user tweaks | VPX `.ini` per-table sidecars; VPX 10.9 per-table screen/capture placement; PinReady `For:` per-table settings; VPinFE per-game launcher/settings; VPX Manager per-table screens; VPI 1–4 screens per table; Linux frontends vary |
| Fast, safe media loading | Hundreds of tables; video stutter is obvious | VPinFE preload/cache/priority; VPX 10.9 async scan + lazy decode; PinReady preloads/caches; HTML/web view runtimes add memory/CPU overhead [4][40] |
| Safe shutdown/reboot and boot handling | Cabinet power behavior | VPinFE polkit rules for shutdown/reboot; VPinOS boot menu/autologin; vPinOps no daemon account requirement but relies on desktop session; OpenBox/ES-DE need external config |
| Extensibility for future eye candy | Custom overlays, voice/LLM, tournaments, streaming | VPinFE extensions/API; OpenBox plugins/API; Pegasus QML/scripts; VPX 10.9 YAML themes data-only; others closed/static |

### 3.4 Gaps and opportunities

1. **No single stable, open Linux "manager + frontend + API" that is old enough to trust.** VPinFE and OpenBox are the closest open candidates but both changed architecture radically in Nov–Dec 2026 (VPinFE 3.0, OpenBox 3.0 moved Python→Rust), and VPinFE v3.0.0 is days old [2][72]. **Inference:** pinning versions and contributing upstream is lower risk than building yet another manager, but plan for churn.

2. **Metadata/media licensing is the biggest non-technical risk.** VPS DB and VPinMediaDB are the de facto standards but have no declared licences; ScreenScraper/LaunchBox DB/VPDB add account, ToS or availability constraints (VPDB 522 on check) [30][45][47][95][96]. **Opportunity:** a provider abstraction with runtime fetch, attribution, user-supplied creds, caching and pluggable alternatives; seek explicit permission/partnership for redistribution.

3. **Metadata ownership and `.info` concurrency are unresolved.** Multiple tools rewrite `.info` (VPinFE schema 3, VPX 10.9, VPX Manager) and maintain separate manifests/backups [4][39]. Gaps: schema version negotiation, unknown-field preservation guarantees, locking/atomic writes during play, conflict resolution when two managers update the same folder. VPinFE's move to stable game/table IDs + backups is a good model [2][4].

4. **Applying updates and missing assets is still semi-manual and risky.** Existing tools detect VPS updates and help find/download files, but no Linux tool automatically installs table updates across arbitrary sources with rollback, license checks, archive safety, dependency resolution (ROM, PUP, altcolor, altsound, NVRAM, `.ini` POV) in a fully transparent way. VPinFE/VPI show the emerging pattern (preview, source hashes, backups, `.dif` patches, multiple table versions per game) [2][4][50]; VPX Manager bundles even deeper asset special cases (VPMU, Spike, NVRAM, pac2vni) [30].

5. **Wayland/multi-display/focus is the main Linux UX gap.** Native Wayland compositors do not let clients position windows freely; Hyprland and KWin rules help (VPinOps/vPinOS rely on Hyprland/KDE), GNOME requires extra focus add-ons (VPinFE), and a VPinFE user reported all screens going to the monitor with the mouse cursor on Ubuntu 26/Wayland [23][99][3]. **Inference:** reliable multi-screen kiosk behavior needs either a controlled compositor (Hyprland/gamescope/kiosk session), explicit KWin/Hyprland rules, or a native multi-window display manager; relying on stock GNOME/Wayland is fragile.

6. **Steam Deck / Game Mode integration is under-served for pinball.** ES-DE and OpenBox have documented Steam Deck/Game Mode stories (`--game-mode`, ES-DE Steam Deck AppImage); VPinOS is a cabinet appliance, not a Deck UX; VPinFE has Linux ARM builds and user reports it working on Steam Deck after updates, but no official Game Mode controller wrapper documented [1][3][54][71][73]. **Opportunity:** a pinball launcher that runs as a Steam non-Steam shortcut/Game Mode guest with proper controller mapping, gamescope focus and external display handling on Deck.

7. **Management tools are fragmented and platform-asymmetric.** vpin-studio's Linux server is useful headless, but no Linux GUI client is documented and many features are Windows-only [34]. VPX Manager is macOS-first with Linux beta [30][32]. vpxtool is CLI-only. VPinOps is closed-source. OpenBox/ES-DE are not pinball-aware. **Opportunity:** an open, headless, API-first local pinball manager service (SQLite catalog + `.info` sync + provider plugins + launch coordinator) that any frontend (VPX built-in, VPinFE, ES-DE, OpenBox, custom theme) can call.

8. **VPX 10.9 is a moving target and splits compatibility.** 10.9 Beta 2 changed settings directory/plugin bundling and added a built-in frontend; frontends must handle 10.8.0/10.8.1/10.9 differences (ASAP currently cites only 10.8.0/10.8.1; vPinOps requires 10.8.1+; PinReady/VPinFE already target 10.9) [14][17][24][27][41]. Frontends need version detection, per-version settings paths and per-table launcher selection.

9. **Backups/rollback and observability remain uneven.** VPinFE, VPX Manager, vpxtool and vpin-studio have good pieces (hashes, backups, diagnostics/logs), but no Linux frontend yet offers complete one-click "backup/snapshot/restore whole cabinet" across VPX settings, `.info`, media/assets, NVRAM and collections with integrity verification (VPX Manager backs up VPX app/settings; vpin Studio has backups; VPinOS keeps settings across updates) [4][30][34][10].

10. **Packaging/install simplicity is still rough.** VPinFE is an unpacked zip/AUR (no Flatpak/AppImage documented; time of check), PinReady is a single binary, PinballUX ships .deb/AppImage, ASAP ships release tarballs, VPinOS is an ISO, vPinOps is a folder copy with no installer. A bundle opportunity: Flatpak/AppImage/Steam shortcut wrapper or image with pinned, tested dependencies (Chrome/Chromium, ffmpeg, Mesa/Vulkan, SDL).

---

## 4. Existing prior art and reusable components

### 4.1 File/data/backend components

- **VPX FileLayout + `.info` schema**: portable folder-per-table standard, open-ended `(Type)` media slots, `.info` Info/User/VPX, override INI/VBS/NIX/SCV and asset folders [39]. This is the interoperability contract a custom manager should adopt.
- **`vpxtool` (Apache-2.0) and Rust `vpin` library**: inspect/index/verify/audit/optimize/shrink `.vpx`, extract/assemble scripts and tables, packs (`.vpz`/`.vpxz`), ROM name, NVRAM/high scores, launch templates, TUI frontend [36]. VPI credits `vpin` (MIT) for reading table files [53]. **Inference:** best reusable non-Python core for ingestion/validation/optimization, with no GUI lock-in.
- **`pinmame-nvram` / Pinball Memory Maps / high-score readers**: vpxtool, vpin Studio and VPI all reuse NVRAM score parsing (PinMAME memory maps) [35][36][53].
- **VPinMediaDB + VPS DB**: de facto metadata/media catalogs, accessed at runtime by nearly every current manager [4][14][30][50]; licence caveats above.
- **`vpx-standalone-scripts`**: community VBScript patches/sidecars for tables that fail on VPX Standalone's Wine-derived VBScript engine; updated Dec 2026 [97]. VPinFE, VPX Manager and PinReady reference/automate it [1][14][30].
- **VPMU / SPIKE 2 VPX / libserum / libvni / altSound**: asset/engine plugins for Stern Spike 1/2, Serum/PIN2DMD colorization, altsound packs; VPX Manager and VPI already automate these [30][50][53].
- **VPX 10.9 plugin system**: PinMAME, B2S backglass, PinUP Player, DOF, DMD and third-party plugins now hook directly into the engine; external frontends can rely on bundled plugins instead of orchestrating Windows-era helper programs [38][41].

### 4.2 Frontend / UI reference implementations

- **VPinFE (MIT)** — the closest reusable complete implementation: HTML/CSS/JS theme engine with multi-window theme contract v2, extension API (Python, dialogs, jobs, lists, events), `/api/v1` HTTP API + OpenAPI docs, WebSocket bridge, headless mode, Chromium/WebKit windowing, input remapping, backups and `.info` schema [1][4][5][6][7]. **Reuse options:** use as-is; ship a custom theme/extension; fork under MIT; or run `--headless` as a manager backend behind a custom frontend.
- **VPinFE theme registry / theme-template** — 11 official themes plus template repo; HTML/CSS/JS with theme contract versioning and previews [8][5]. **Inference:** fastest route to eye-candy within VPinFE.
- **OpenBox (AGPL-3.0)** — strong generic library architecture: Rust server + WebKitGTK/WebView2/WKWebView shell, `/api/v2` REST, Plugin API v2, webhooks, Big Box/controller mode, 50k-game FTS5 SQLite read model, Steam/Proton/Lutris import, Save Vault, themes. **Caveat:** AGPL copyleft; not pinball-aware (no multiple role screens/VPX settings). [71][72][73].
- **ES-DE (MIT)** + **VPX Manager for ES-DE (GPL-3.0)** — mature controller/theme/scraper frontend plus domain manager and separate backglass companion; demonstrates launch/return focus scripting, table naming/ROM/PUP/colorization workflows, VPMU/NVRAM handling [30][54][55][58][59]. **Caveat:** separate processes, Linux manager beta, no plugin API documented.
- **PinReady (GPL-3.0)** — reference for a self-contained Rust/egui/SDL3 cabinet configurator + launcher: SDL3 display enumeration, per-controller profiles (KL25Z, Pinscape Pico, DudesCab, PinOne), tilt/audio/DOF/ZeDMD setup, format-preserving `VPinballX.ini` writes, legacy merge dry-run, controller-first 3D arcade UI [13][14][15]. **Caveat:** GPL; monolithic UI; no public API.
- **VPX 10.9 built-in mini frontend** — lightweight in-process reference for `.info`/media catalogs, YAML theme elements, attract mode (`attract` flags/idle delay), media capture and multi-display broadcast; useful as fallback/low-effort path, not an embeddable SDK [40].
- **vPinOps / Visual Pinball Infinite (references only)** — vPinOps demonstrates ops-first LAN management (OpsLink), per-launch screen-setting writes, validation/tray state, and no-installer single folder UX; it is closed source so only ideas/docs are reusable [21][22][23][24][26][28]. VPI demonstrates pause menu, achievements, archive import, 4-screen placement map and VPX settings UI in Tauri/Svelte, but is Windows-only and very new; source is GPL-3.0 [50][51][53].
- **vpin-studio (MIT)** — reusable Java client/server management domain (tables, ROMs, nvram, backglasses, high scores, achievements, competitions, MCP) and Linux headless server; source MIT, but many features are switched off on Linux because they depend on Windows tools/APIs [33][34][35].

### 4.3 Cabinet hardware/display stack (not frontends, but dependencies)

- **DOF (DirectOutput Framework)** — toys/lights/solenoids; VPX 10.9 bundles DOF plugin; VPinFE uses `libdof-python`, PinReady uses VPX's DOF and drives "PinUP Menu" lighting during browsing, vpin Studio skips DOF on Linux [14][34][41][50].
- **Real DMD / colorization**: ZeDMD, Pixelcade, PIN2DMD, PIN2DMD `.pac`/`.vni`, Serum `.cROMc`; supported by VPinFE (`libdmdutil-python`), PinReady (ZeDMD), VPX Manager (pac2vni/Serum) and VPI [1][13][30][50].
- **Input hardware**: Pinscape (KL25Z/Pico), CSD PinOne, DudesCab, generic SDL3 gamepads; PinReady auto-detects profiles, vPinOps uses SDL3, VPinFE remaps pad buttons [13][14][25].

### 4.4 OS/packaging/Docker reuse

- **VPinOS** — live-build Debian 13 appliance with Hyprland, prebuilt kernel/Mesa/NVIDIA packages, signed apt repo, console menu, boot-on-startup hook, VPinFE/VPX preconfigured settings, VPinOS Configuration web UI, capture media, VR/WiVRn add-on and update mechanism [10][11][12]. **Reuse:** packaging/boot/autologin/update patterns and a "boot straight to VPinFE" recipe; no stated licence; beta and opinionated (not for Steam Deck/general desktop).
- **Docker** — PinReady provides `tools/virtual-cab` (Ubuntu 24.04/26.04 multi-screen cabinet in Docker with Visual Pinball) for development/testing [14]. **Inference:** containerizing the *player* is a poor fit for end users (GPU Vulkan, display server, gamepad `/dev/input`, audio, window focus, Steam/Proton access); containerizing the *manager/API server* or build/test harness is reasonable. For a product bundle, native Flatpak/AppImage/ISO/Steam shortcut is simpler.

### 4.5 If building custom: frontend/API/database options (inference)

| Layer | Option | Pros | Cons / risks | Precedent |
|---|---|---|---|---|
| UI shell / theming | **Tauri + web frontend (Svelte/React)** | Small binaries, web-tech theming, Rust backend, localhost API | WebKitGTK video codecs/GPU/DMABUF issues on Linux/AMD/Deck; WebView differences across distros; multi-window/focus weaker | VPI (Windows; credits Tauri+Svelte) [50][53]; OpenBox uses WebKitGTK with DMABUF disabled by default [71] |
| UI shell | **Electron/Chromium** | Consistent Chromium video/H.264, DevTools, multi-window APIs, rich UI | Large memory/package; multi-display focus/window ownership still application work; secure IPC needed | Heroic (Electron) [92]; VPinFE uses installed/bundled Chrome instead |
| UI shell | **Python + PyQt6/QtMultimedia** | Fast development, native multi-window, Qt Quick, easy SQLite/requests | Heavier Python/Qt/GStreamer dependencies; packaging (PyInstaller/AppImage); less polished video than Chromium; theme engine work | PinballUX [19][20]; VPX Manager uses Python backend + web UI [30] |
| UI shell | **Rust + egui/SDL3 (or C++ ImGui)** | Self-contained, controller-first, low latency, fast startup, good video via SDL3/ffmpeg | Building an expressive HTML-like theme engine/animation system is expensive; fewer UI devs | PinReady (Rust egui/SDL3) [13][14]; ASAPCabinetFE (C++ ImGui/SDL2/VLC) [17] |
| UI shell | **VPX 10.9 YAML themes only** | Almost no code; native to VPX; good for VPX-only | Beta engine; limited elements/text/rectangles (no scripting/shaders); VPX tables only; no Steam/other apps or manager | VPX 10.9 built-in frontend [40] |
| Catalog storage | **`.info` JSON files per table + SQLite index (WAL/FTS5)** | Portable source of truth; interop with VPX/VPinFE/VPX Manager; fast search/collections/jobs; `.info` survives moves | Multi-writer conflicts; need atomic writes, schema versioning, backups and re-index after external edits | VPX FileLayout `.info` [39]; OpenBox JSON + SQLite FTS5 read model [71]; VPinFE JSON schema + hashes [4] |
| Service/API | **Local REST + SSE/WebSocket + versioned schemas; plugin manifest/permissions** | Decouples UI from library/launcher; remote/phone control; automation; safe third-party extensions | Security surface (LAN auth/pairing; no-password defaults noted by vpin Studio/vPinOps); need versioning/sandboxing | VPinFE `/api/v1` + extensions [6][7]; OpenBox `/api/v2` + plugin API v2 + token auth [71]; vPinOps OpsLink [24] |
| Launch/display coordinator | **Native helper process** using SDL3/KWin/Hyprland rules (or kiosk compositor) | Owns screen placement, focus handoff, input, fullscreen/borderless, rotation | Per-desktop/Wayland differences; root/extension permissions; testing matrix | vPinOps tests KDE/Hyprland [23]; VPinFE focus add-on/experimental focus [2][4]; PinReady SDL3 displays [14] |

**Suggested custom architecture (inference):** one native supervisor/display service (Rust/SDL3 or Qt) + a themeable web UI rendered in Chromium (or platform WebView for secondary displays) + a local API/SQLite/`.info` catalog + launch adapters (VPX 10.8/10.9 with per-table INI/args, Steam `steam://rungameid`/`steam -applaunch`, Future Pinball, arbitrary commands) + provider plugin layer for VPS/VPinMediaDB/ScreenScraper/LaunchBox. Reuse `vpxtool`/`vpin` for `.vpx` parsing and consider calling VPinFE's headless manager rather than reimplementing ingestion.

---

## 5. Recommendation candidates, risks, and unknowns

### 5.1 Candidates

**A. Adopt/extend VPinFE 3.x as the default pinball frontend + manager (primary recommendation, inference).**
- **Why:** only open-source (MIT) project found that covers Linux multi-screen frontend, web-tech eye candy, VPS/VPinMediaDB-aware management, ROM/PUP/altcolor/altsound imports, backups, collections/scores, DOF/real DMD, device sync, extensions and API in one place; imports existing PinballX/PinballY/Popper libraries; active daily development through Dec 2026 [1][2][4][7][8].
- **How to integrate cheaply:** pin a release (e.g. 3.0.x or wait for a patch release), ship a curated theme/theme extension and default settings, choose slim (requires Chrome) vs full (Chromium bundled) per target, test Wayland/Deck, pre-seed config and library paths, contribute fixes upstream. Use PinReady as optional setup/configurator if desired.
- **Risks:** 3.0.0 is brand-new and large (Manager rewrite, `.info` schema 3 migration, new auth model); API explicitly unstable; Chrome/Chromium dependency and HEVC limitation; Wayland/multi-display focus issues reported; closed Linux Steam-game launch not implemented; bus factor/small team; upstream licence of VPS/VPinMediaDB unresolved.

**B. ES-DE 3.5 + VPX Manager for ES-DE (mature generic frontend route).**
- **Why:** ES-DE is polished, MIT, active, strong controller/Steam Deck/theming/scraping; VPX Manager adds serious VPX table/media/ROM/PUP/VPMU/Serum workflows and backglass companion, actively updated (v84 on 2026-12-18) [30][31][54][55][56].
- **Risks:** Linux manager is Beta and macOS-first; two processes and focus choreography; no documented plugin/API for VPX Manager; backglass companion is separate; manager/web server port 8746; VPX Manager GPL-3.0; potential duplication of ES-DE and pinball manager config.
- **When to choose:** user values ES-DE's theme/controller/Deck ecosystem and accepts beta manager/extra setup.

**C. VPX 10.9 built-in frontend + custom YAML theme, with a manager companion (lightweight route).**
- **Why:** no extra frontend runtime, native in-engine screens/media capture/capture-to-media, attract jukebox, themes, filters/sorts, performance; low integration effort [40].
- **Risks:** 10.9 is beta; only VPX tables (no Steam/Future Pinball/other apps); limited YAML theme semantics (no scripts/shaders); no online metadata/media acquisition or backups; theme ecosystem nascent; external manager still needed for table management.
- **When to choose:** VPX-only bundle, beta tolerance, prioritize low dependencies over eye-candy depth. Pair with vpxtool + PinReady/VPX Manager for management/setup.

**D. Custom frontend/manager (only if a differentiator demands it).**
- **Why:** own the eye-candy/kiosk/Steam Deck/Steam-game/sync/IP/API experience; avoid VPinFE/VPX Manager constraints; MIT-friendly if spending effort.
- **How to de-risk:** don't rebuild `.vpx` parsing, metadata matching or scraping; use `vpxtool`/`vpin` (Apache-2.0/MIT), VPinFE Manager/API headless or VPinFE code (MIT), and optionally OpenBox (AGPL) as architecture reference; follow VPX `.info`/FileLayout; build a display/focus supervisor and test KDE/Hyprland/SteamOS explicitly.
- **Risks:** high effort, duplicated work, Wayland/multi-display/focus complexity, metadata licensing, ongoing maintenance against VPX 10.9/10.10.

**E. Explicitly not recommended now (inference):**
- **LaunchBox for Linux**: not available until Jan 2027 beta/Q2 2027 1.0, separate licence [86][87].
- **PinballX Cross Platform beta**: promising but test-stage, no proven Linux parity yet [75][76]; Windows stable is irrelevant for Linux bundle.
- **HyperSpin 2**: Linux alpha, closed, $50 Platinum for attract/unlimited wheels; no VPX cabinet feature proof [81][82][84].
- **PinUp Popper / PinballX stable / Visual Pinball Infinite**: Windows-only [74][78][50].
- **Pinball Emporium**: legacy Windows PinUp Popper-based prebuilt packs (2021) [98]; not a Linux frontend.
- **VPinOS for general desktop/Deck**: beta appliance ISO with default credentials/SSH, x86-64 Vulkan target, not handheld UX; valuable reference but not the bundle OS [10][11].
- **Docker as player frontend**: wrong abstraction for GPU/display/input/focus/Steam; fine for CI/test/headless manager.

### 5.2 Suggested staged approach (inference)

1. **Validate VPinFE 3.0.x hands-on** on target hardware: Linux desktop X11 + Wayland (KDE/Hyprland at minimum), Steam Deck Game Mode + Desktop Mode, 1/2/3/4 displays, H.264/WebM/APNG themes, Pinscape/controller input, most-used VPX versions (10.8.0, 10.8.1, 10.9 beta 2), and 100+ table library performance. Measure startup, focus return and video smoothness.
2. **Run a parallel spike of ES-DE + VPX Manager** on the same hardware for theme/controller comparison and test VPX Manager's Linux backglass companion and table update workflow.
3. **Choose base by evidence.** If VPinFE passes, wrap/package VPinFE + theme + PinReady optional wizard; contribute Wayland/Steam fixes upstream. If it fails, fall back to ES-DE path or a thin custom layer reusing vpxtool/VPinFE headless manager.
4. **Build a thin distribution layer (not a new manager):** pinned versions, reproducible package (Flatpak/AppImage/OS image or scripted install), preconfigured controller mappings, curated theme, first-run library import, backup/restore wrapper, and smoke tests against sample tables.
5. **Address metadata licensing early:** request permission/clarify terms for VPS DB and VPinMediaDB or design runtime-fetch + user-provided credentials; keep user-provided art untouched (VPinFE's hash-based ownership check is a good pattern [4]).

### 5.3 Key risks

- **Licensing:** VPS DB and VPinMediaDB have no declared licence; VPinMediaDB media/art belongs to community authors; Pinball Primer CC BY-NC-ND; LaunchBox DB/ScreenScraper terms; bundling third-party metadata/media/tables could violate rights [45][47][53][30]. Modifying/redistributing GPL/AGPL code triggers source obligations (ASAP/PinReady/VPX Manager GPL; OpenBox AGPL; VPX GPLv3+ [43]).
- **Project immaturity:** VPinFE/ASAP/PinReady/VPX Manager/VPI/PinballUX/vPinOps are mostly 2025–2026 projects with small teams/stars; rapid architectural rewrites (VPinFE 3.0, OpenBox 3.0) can break APIs/configs. Pin versions and keep rollback.
- **VPX beta churn:** 10.9 Beta 1 was withdrawn and Beta 2 replaced it within days; settings path/schema/plugin changes break frontends; 10.8.0 remains stable [41][42]. Track supported versions explicitly.
- **Linux display/focus:** Wayland compositor differences (KDE vs Hyprland vs GNOME), mixed-DPI/resolution/rotation, screensaver/idle, focus stealing, Steam overlay/Game Mode; browsers add codec/GPU quirks [1][3][4][23][71].
- **Security:** LAN-exposed manager/remote surfaces (VPinFE 3.0 added pairing/confirm codes; vPin Studio warns its API/MCP has no password; VPinOps OpsLink is HTTP on port 7833; VPinOS ships default password/SSH) [2][11][23][24][35]. Default to localhost/trusted LAN and document.
- **Hardware coverage:** GPU/Vulkan (VPinOS notes poor NVIDIA NVK performance; requires proprietary/legacy drivers with Secure Boot off), controller boards, real DMDs, DOF boards, audio/SSF [10].
- **No verified hands-on compatibility:** this report is web-only; claims about smoothness/stability are vendor/community reports.

### 5.4 Unknowns to resolve with hands-on tests

- VPinFE 3.0.x actual multi-display placement and focus return on KDE/KWin Wayland, Hyprland, GNOME Wayland and SteamOS Game Mode; severity of the Ubuntu 26/Wayland issue reported on the VPUniverse thread [99].
- Steam Deck: a community post reported VPinFE working after updates in May 2026, but no official Game Mode integration is documented [3][99].
- Chrome vs bundled Chromium video performance and codec coverage; H.264 only vs HEVC; theme animation costs at 4K.
- PinReady 0.32.x + VPX 10.9 compatibility and behavior with existing 10.8 cabinet settings; whether its generated INI matches 10.9 layout.
- VPX Manager for ES-DE Linux beta stability, update safety, and whether its backglass companion works on multi-screen Wayland/X11.
- Exact legal terms/permission for VPS DB, VPinMediaDB, LaunchBox DB, ScreenScraper and whether redistributing cached metadata is permitted.
- Whether multiple `.info` writers (VPX 10.9 + VPinFE + VPX Manager) corrupt or silently drop fields in practice.
- Steam Deck: boot/launch latency, controller mapping in Game Mode, external display/backglass output, sleep/resume and Steam Input interaction.
- Longevity/roadmaps of VPinFE vs PinReady vs VPX 10.9 built-in frontend; whether LaunchBox Linux (2027) or PinballX Cross Platform matures into a viable option.
- Maintenance cost of pulling VPinMediaDB art from GitHub raw and VPS DB daily in a distributed bundle.

---

## 6. Sources

All sources accessed **2026-12-18** unless a publication/update date is given.

1. vpinfe/vpinfe — GitHub repository README. https://github.com/vpinfe/vpinfe
2. VPinFE v3.0.0 release — GitHub (released 2026-12-14). https://github.com/vpinfe/vpinfe/releases/tag/v3.0.0
3. VPinFE Wiki — Installation (last edited 2026-12-07). https://github.com/vpinfe/vpinfe/wiki/Installation
4. VPinFE — technical details (`docs/technical-details.md`). https://github.com/vpinfe/vpinfe/blob/master/docs/technical-details.md
5. VPinFE — theme documentation (`docs/theme.md`). https://github.com/vpinfe/vpinfe/blob/master/docs/theme.md
6. VPinFE — HTTP API documentation (`docs/http-api.md`). https://github.com/vpinfe/vpinfe/blob/master/docs/http-api.md
7. VPinFE — extension author documentation (`docs/extensions/README.md`). https://raw.githubusercontent.com/vpinfe/vpinfe/master/docs/extensions/README.md
8. VPinFE Theme List registry (`themes.json`). https://raw.githubusercontent.com/vpinfe/themes/main/themes.json
9. VPinFE releases index. https://github.com/vpinfe/vpinfe/releases
10. vpinos/vpinos — VPinOS README. https://github.com/vpinos/vpinos
11. VPinOS v1.1.19 release (2026-12-17). https://github.com/vpinos/vpinos/releases/tag/v1.1.19
12. VPinOS v1.1.18 release (2026-12-15). https://github.com/vpinos/vpinos/releases/tag/v1.1.18
13. PinReady — official website. https://le-syl21.github.io/PinReady
14. Le-Syl21/PinReady — GitHub README. https://github.com/Le-Syl21/PinReady
15. PinReady v0.32.2 release (2026-12-15). https://github.com/Le-Syl21/PinReady/releases/tag/v0.32.2
16. PinReady releases index. https://github.com/Le-Syl21/PinReady/releases
17. surtarso/ASAPCabinetFE — GitHub README. https://github.com/surtarso/ASAPCabinetFE
18. ASAPCabinetFE v1.2.15 release (2026-12-06). https://github.com/surtarso/ASAPCabinetFE/releases/tag/v1.2.15
19. keithbphillips/PinballUX — GitHub README. https://github.com/keithbphillips/PinballUX
20. PinballUX v0.7.1 release (2026-11-07). https://github.com/keithbphillips/PinballUX/releases/tag/v0.7.1
21. vPinOps/vPinOps — GitHub README. https://github.com/vPinOps/vPinOps
22. vPinOps — "What vPinOps is". https://vpinops.com/start/what-it-is/
23. vPinOps — "Install on Linux". https://vpinops.com/start/install-linux/
24. vPinOps — Roadmap. https://vpinops.com/reference/roadmap/
25. vPinOps — "What it is made of". https://vpinops.com/reference/built-with/
26. vPinOps — "The wheel". https://vpinops.com/using/wheel/
27. vPinOps — "What you supply". https://vpinops.com/start/requirements/
28. vPinOps — Licence. https://raw.githubusercontent.com/vPinOps/vPinOps/main/LICENSE.txt
29. vPinOps 1.0.10 release (2026-11-03). https://github.com/vPinOps/vPinOps/releases/tag/v1.0.10
30. macsobel/VPX-Manager-for-ES-DE — GitHub README. https://github.com/macsobel/VPX-Manager-for-ES-DE
31. VPX Manager for ES-DE v84 release (2026-12-18). https://github.com/macsobel/VPX-Manager-for-ES-DE/releases/tag/v84
32. VPX Manager for ES-DE v76 release (2026-06-14; first complete Linux support). https://github.com/macsobel/VPX-Manager-for-ES-DE/releases/tag/v76
33. syd711/vpin-studio — GitHub README. https://github.com/syd711/vpin-studio
34. VPin Studio — `LINUX-SERVER.md`. https://github.com/syd711/vpin-studio/blob/main/LINUX-SERVER.md
35. vpin-studio 6.0.5 release (2026-12-16). https://github.com/syd711/vpin-studio/releases/tag/6.0.5
36. francisdb/vpxtool — GitHub README. https://github.com/francisdb/vpxtool
37. vpxtool v0.40.5 release (2026-12-11). https://github.com/francisdb/vpxtool/releases/tag/v0.40.5
38. vpinball/vpinball — GitHub README. https://github.com/vpinball/vpinball
39. Visual Pinball X — `docs/FileLayout.md`. https://github.com/vpinball/vpinball/blob/master/docs/FileLayout.md
40. Visual Pinball X — `docs/Frontend.md`. https://github.com/vpinball/vpinball/blob/master/docs/Frontend.md
41. Visual Pinball X 10.9.0 Beta 2 release (2026-12-12). https://github.com/vpinball/vpinball/releases/tag/v10.9.0-7328-01908a0fb
42. Visual Pinball X 10.8.0 release (2025-01-29). https://github.com/vpinball/vpinball/releases/tag/v10.8.0-2051-28dd6c3
43. Visual Pinball — LICENSE (GPLv3+ plus legacy terms). https://github.com/vpinball/vpinball/blob/master/LICENSE
44. VirtualPinballSpreadsheet/vps-db — GitHub repository. https://github.com/VirtualPinballSpreadsheet/vps-db
45. VPS DB repository metadata — GitHub API (`license: null`). https://api.github.com/repos/VirtualPinballSpreadsheet/vps-db
46. superhac/vpinmediadb — GitHub repository README. https://github.com/superhac/vpinmediadb
47. VPinMediaDB license endpoint — GitHub API (HTTP 404). https://api.github.com/repos/superhac/vpinmediadb/license
48. xantari/VPS.Database — legacy VPS JSON database mirror. https://github.com/xantari/VPS.Database
49. VPUniverse — Visual Pinball 10.9 Frontend Themes category. https://vpuniverse.com/files/category/196-visual-pinball-109-frontend-themes/
50. Visual Pinball Infinite — official website. https://visualpinballinfinite.org/
51. VPinInfinite/VisualPinballInfinite — GitHub repository README. https://github.com/VPinInfinite/VisualPinballInfinite
52. Visual Pinball Infinite 0.3.5 release (2026-12-14). https://github.com/VPinInfinite/VisualPinballInfinite/releases/tag/v0.3.5
53. Visual Pinball Infinite — Credits page (updated 2026-12-10). https://visualpinballinfinite.org/resources/credits.html
54. ES-DE official website. https://es-de.org/
55. ES-DE Frontend Documentation — Changelog (3.5.0 2026-09-30, 3.4.1 2026-04-10, 3.4.0 2025-11-07). https://docs.es-de.org/changelog/
56. ES-DE / ES-DE Frontend — v3.5.0 release (2026-09-30). https://gitlab.com/es-de/emulationstation-de/-/releases/v3.5.0
57. ES-DE / ES-DE Frontend — v3.4.0 release (2025-11-07). https://gitlab.com/es-de/emulationstation-de/-/releases/v3.4.0
58. ES-DE — Themes list. https://docs.es-de.org/themes-list/
59. ES-DE — FAQ (MIT desktop / paid Android). https://git.es-de.org/application/es-de-frontend/src/branch/master/FAQ.md
60. Pegasus Frontend — official website. https://pegasus-frontend.org/
61. Pegasus Docs — Platform Notes: Linux. https://pegasus-frontend.org/docs/user-guide/platform-linux
62. Pegasus Docs — Theme development overview / QML API. https://pegasus-frontend.org/docs/themes/overview
63. Pegasus Docs — Scripting. https://pegasus-frontend.org/docs/user-guide/scripting
64. mmatyas/pegasus-frontend releases (continuous build 2026-11-11; weekly_2024w38 2024-10-05). https://github.com/mmatyas/pegasus-frontend/releases
65. mmatyas/pegasus-frontend — GitHub repository. https://github.com/mmatyas/pegasus-frontend
66. oomek/attractplus — GitHub repository README. https://github.com/oomek/attractplus
67. Attract-Mode Plus 3.2.3 release (2026-04-03). https://github.com/oomek/attractplus/releases/tag/3.2.3
68. Attract-Mode Plus 3.2.0 release (2025-12-23). https://github.com/oomek/attractplus/releases/tag/3.2.0
69. CoinOPS-Official/RetroFE — CHANGELOG (2504.2, 2025-05-05). https://raw.githubusercontent.com/CoinOPS-Official/RetroFE/master/CHANGELOG.md
70. CoinOPS-Official/RetroFE-MF-Dev — GitHub README. https://github.com/CoinOPS-Official/RetroFE-MF-Dev
71. vindeckyy/OpenBoxGL — GitHub README. https://github.com/vindeckyy/OpenBoxGL
72. OpenBox 3.1.0 release (2026-12-01). https://github.com/vindeckyy/OpenBoxGL/releases/tag/v3.1.0
73. OpenBox FAQ. https://openboxgl.github.io/faq
74. PinballX — official website. https://www.pinballx.com/
75. PinballX — "[NEWS] PinballX Cross Platform 7.38" (2026-11-08). https://www.pinballx.com/news/news-pinballx-cross-platform-7-38-2026-11-08/
76. PinballX — News index (7.41 2026-11-19; Cross Platform 7.40 2026-11-09; 7.39 2026-11-08). https://www.pinballx.com/news/
77. PinballX — VPDB integration page. https://www.pinballx.com/VPDB
78. NailBuster — "PinUP Popper Baller Installer". https://www.nailbuster.com/wikipinup/doku.php?id=baller_installer
79. NailBuster — PinUP Virtual Pinball System Wiki home. https://nailbuster.com/wikipinup/doku.php?id=start
80. ArcadeSystems — "PinUP Popper Setup on Windows | Add and Launch VPX Tables" (2026-12-03). https://arcadesystems.co.uk/blog/post/pinup-popper-virtual-pinball-frontend
81. HyperSpin 2 — official website. https://hyperspin-fe.com/
82. HyperSpin Documentation — Linux Support. https://docs.hyperspin-fe.com/docs/linux/overview/
83. HyperSpin Documentation — Install and Maintain on Linux. https://docs.hyperspin-fe.com/docs/linux/install-and-maintain/
84. HyperSpin Forum Store — Platinum Member ($50 one-time; Free vs Platinum). https://hyperspin-fe.com/store/product/1-platinum-member
85. HyperSpin Changelog (Dec 2026 entries, incl. Visual Pinball theme selection). https://changelog.hyperspin-fe.com/
86. LaunchBox for Linux — official page. https://www.launchbox-app.com/linux
87. LaunchBox for Linux — FAQ. https://www.launchbox-app.com/linux/faq
88. LaunchBox Community Forums — "The LaunchBox experience is headed to Linux" (2026-11-24). https://forums.launchbox-app.com/topic/94675-the-launchbox-experience-is-headed-to-linux-%F0%9F%90%A7
89. Steam Support — "Steam's Big Picture mode". https://help.steampowered.com/en/faqs/view/3725-76D3-3F31-FB63?l=english
90. ProtonDB — Pinball FX (app 2328760). https://www.protondb.com/app/2328760
91. SteamDB — Pinball FX (app 2328760). https://steamdb.info/app/2328760/
92. Heroic Games Launcher Wiki — Console Mode. https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher/wiki/Console-Mode
93. GamingOnLinux — "Heroic Games Launcher gets a slick full-screen console-like mode" (2026-04-23). https://www.gamingonlinux.com/2026/04/heroic-games-launcher-gets-a-slick-full-screen-console-like-mode/
94. ViaFaniq/GameHub — GitHub README (unified Linux launcher, Console Mode). https://github.com/ViaFaniq/GameHub
95. vpdb/server — GitHub repository README (GPL-2.0). https://github.com/vpdb/server
96. VPDB website (HTTP 522 at access check 2026-12-18). https://vpdb.io/
97. jsm174/vpx-standalone-scripts — GitHub repository README (updated 2026-12-13). https://github.com/jsm174/vpx-standalone-scripts
98. Arcade Punks — "Pinball Emporium Release 11" (2021; legacy Windows PinUp Popper-based build). https://www.arcadepunks.com/pinball-emporium-release-11-update-from-10/
99. VPUniverse — "VpinFE, a cool frontend for vpinball - Linux, Windows and Mac" thread (Feb–Sep 2026 posts, incl. Ubuntu 26/Wayland and Steam Deck reports). https://vpuniverse.com/forums/topic/14131-vpinfe-a-cool-frontend-for-vpinball-linux-windows-and-mac/
100. Lutris — official website. https://lutris.net/
