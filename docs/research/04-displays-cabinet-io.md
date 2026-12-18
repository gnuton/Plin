# 04 — Multi-Display, Cabinet Hardware, and I/O on Linux

**Date:** 2026-12-18  
**Scope:** Linux virtual-pinball bundle (Steam Deck, Linux desktop/PC, dedicated 1+ screen cabinets) — display topology, native Linux vs Wine/Proton cabinet capabilities, hardware/I/O, audio, drivers, and an output configuration model.  
**Method:** Desk research from primary project documentation, issue trackers, kernel/PipeWire/Steam/desktop documentation, and maintained community wikis. No physical cabinet hardware was tested for this report.

---

## 1. Executive summary / bottom line

1. **Build on native VPX Standalone, not Wine/Proton.** Native Linux VPX now bundles PinMAME, B2S, FlexDMD/UltraDMD, Serum/VNI, altSound, PUP (preliminary), DOF (`libdof`), and hardware-DMD support (`libdmdutil`) as built-in plugins on the 10.8.1/10.9 development line [1][2][6][11][13]. Wine/Proton is only a fallback for Windows-only tools (full PinUp Player/Popper, Freezy `dmdext`, legacy editors) and is fragile because those tools depend on .NET/COM/Windows graphics APIs [19][20][37].

2. **Pin a VPX build and expect configuration churn.** As of 2026-12-18 the newest GitHub "Latest" release is still **10.8.0 (2025-01-29)**; the mult-screen/frontend-friendly plugin architecture is in **10.8.1 pre-releases** (tagged "DO NOT USE" in places) and **10.9.0 Beta 2 (2026-12-12)** [2][25]. Settings paths, INI keys, plugin defaults, audio device handling, and colorization formats change between these lines (e.g. Serum `.cRZ` removed in 10.9; settings moved to per-minor-version folders) [3][6][13]. Our app must have a versioned adapter, not a single hard-coded INI writer.

3. **Displays: 3-screen cabinets are easy; 2-screen overlay cabinets are where desktop/Wayland pain lives.**
   - **Reliable cabinet pattern:** one window per role, each configured to a specific display and usually **borderless fullscreen** on its own output. This works on X11 and is the recommended simple case on KWin/Sway/Hyprland Wayland [15][16][23].
   - **2-screen cabinets** (playfield + backglass, with a windowed DMD/ScoreView over the backglass) need window positioning and focus rules; on Wayland that means compositor rules (KWin/Sway/Hyprland), not application placement. GNOME does not provide placement rules and is not a good cabinet target [15][23].
   - **Steam Deck Gaming Mode is single-display.** Connecting an external display blacks the internal panel in Gaming Mode; Valve directs multi-display use to **Desktop Mode** (KDE Plasma, Wayland by default since SteamOS 3.8) [26][27]. Gamescope as DRM master is limited to one output; multi-monitor is an open feature request [29].
   - **Set cabinet displays to 100% compositor scaling** where possible. Mixed-DPI Wayland/XWayland scaling is a known source of blurry, oversized, or wrongly-sized windows [30]. Rotation is better handled explicitly via VPX's viewport/render rotation or a deliberate OS rotation, stored separately in config [7][23].

4. **Hardware/I/O: Pinscape (Pico first, KL25Z second) is the sane MVP controller family; DOF is real but still maturing on Linux.**
   - `libdof` lists Pinscape, Pinscape Pico, PinOne/PinOne Ultra, LED-Wiz, PacLED64, Teensy/Wemos strips and FTDI as tested, with DudesCab, PacDrive/Ultimate I/O, PinControl, Art-Net/DMX, WS2811/WS2812 as implemented/ready-to-test; SSF controllers and Philips Hue are not implemented [11].
   - It is an AI-assisted C++ port with known bugs; 2025–2026 reports show DOF/B2S plugin interactions that broke outputs on Linux and were fixed over months, and a crash could leave a solenoid energized [12][13][17]. DOF should be **best-effort / opt-in** for MVP, never required to start or play a table.
   - Pinscape Pico's Open Pinball Device (OPD) input path was broken on Linux/macOS before builds after 2026-11-09; require a fresh build (or fall back to joystick/gamepad) [17]. The newest FRDM-KL25Z boards lack the accelerometer; older micro-USB stock or Pinscape Pico is preferred [17][34].

5. **Audio:** Modern VPX (10.9 line) opens separate SDL3/miniaudio outputs for playfield, backglass, and optional haptic device and exposes stereo/6-channel/SSF modes [7][8]. On 10.8.x, SSF was fixed in 10.8.1, but community docs note single-device limitations [16][38]. **One 7.1 USB card with SSF** is the simplest robust cabinet setup; separate devices are supported in 10.9 but add clock/device-selection complexity. Under PipeWire, route by stable node name and use `combine-stream` for virtual sinks when needed [32]. Store per-profile and per-table volume/routing, not raw SDL display strings alone.

6. **Recommended config approach:** A **TOML** source of truth owned by our app, with:
   - **Machine profiles** keyed by the set of connected display fingerprints (EDID-based, with connector hints) so docked/undocked and multi-cab configurations switch automatically.
   - **Role mapping** (`playfield`, `backglass`, `dmd`/ScoreView, `topper`, `apron`, `unused`) plus per-output mode, geometry, rotation, scaling, and windowed/embedded flags.
   - **Per-table override files** containing only deltas (DMD position, PUP layout option files, audio volumes, view/rotation, controller profile), emitted to VPX via `-Ini`/`-TableIni` or a generated sidecar INI rather than writing machine-specific data into the portable table library [3][4].
   - **Generated artifacts:** `VPinballX.ini`, compositor window rules (KWin/Sway/Hyprland), optional `xrandr` layout script, and a validation report. Generate rather than hand-edit VPX files.

---

## 2. Capability matrix: native Linux vs Wine/Proton vs Steam Deck

Legend: **Yes** = supported in current native/Windows builds; **Partial** = works with caveats, version locks, or missing features; **No** = not supported/recommended. "Native Linux" reflects VPX Standalone across 10.8.0 stable / 10.8.1 betas / 10.9.0 Beta 2; version specifics are noted.

| Capability | Native Linux (VPX Standalone) | Windows VPX under Wine/Proton | Steam Deck |
|---|---|---|---|
| Playfield rendering | **Yes.** BGFX/Vulkan on Linux (10.8+; BGFX default from 10.9), OpenGL legacy builds [2][6]. | **Yes.** Windows DX9/DX11 BGFX/GL under Wine/Proton, but extra layer and setup. | **Yes** in Desktop Mode or Gaming Mode (single screen); APU performance requires lowered settings/resolution (community Steam Deck guides) [36]. |
| Backglass (`.directb2s`) | **Yes, with version caveats.** Native B2S/B2SLegacy plugin; positioned via VPX INI, not Windows B2S Server's `ScreenRes.txt` in plugin mode [10][16][20][39]. 10.8.1 beta saw B2S regressions; keep a known-good build [10]. 10.9's new B2S renderer is default but described as still well short of feature complete [6]. | **Yes** if Windows B2S Server COM/.NET dependencies are installed in the prefix (`dotnet40`, `wsh57`, `gdiplus`, `oleaut32`); registration and exclusive fullscreen are common failure points [37]. | **Yes** in Desktop Mode; same native caveats. |
| ScoreView / emulated DMD (PinMAME, FlexDMD, UltraDMD) | **Yes.** 10.9 has a dedicated `ScoreView` output (window/floating/embedded) with PinMAME, FlexDMD, AlphaDMD, Nixie, Serum, VNI plugins [6][7][16]. Some older tables need `ImplicitDMD` script tweaks or sidecar script patches [1][18]. | **Yes.** Windows FlexDMD/UltraDMD + PinMAME; broadest table compatibility. | **Yes** (Desktop Mode multi-window; single-screen FSS/desktop otherwise). |
| Topper | **Yes** in 10.9 (`[Topper]` output window/embedded) [7]; PUP topper partial [14][20]. | **Yes** (VPX/PUP/Popper). | **Partial** (needs an extra display; not on internal Deck screen). |
| PUP packs (PinUp Player) | **Partial.** Preliminary native plugin (10.8.1/10.9): several packs playable, but missing functions, z-order/transparency issues, label font/image/animation gaps. Option `.bat` scripts are not executed; files must be copied by the user/installer [14][20][39]. Some tables require enabling PUP in the script [14][20]. | **Partial/best-effort.** PinUp Player is closed-source Windows software; no primary-source confirmation of reliable Wine operation. Full PUP is a Windows-stack feature. | **Partial** in Desktop Mode only. |
| DMD colorization (Serum / VNI) | **Partial / version-sensitive.** 10.9 includes Serum and VNI plugins; Serum now loads `.cROMc` only and `.cRZ`/`.cROM` are no longer loaded; 10.9 release notes state `.cRZ` files are no longer supported [6][13][16]. 10.8/10.8.1 used `.cRZ` under `altcolor/<rom>/` [1][3]. | **Yes** via Windows Serum/DMD Extensions setup. | **Same as native** (version-dependent). |
| Real DMD hardware (ZeDMD, Pixelcade, PIN2DMD, PinDMD3) | **Yes** via `libdmdutil`/DMDUtil plugin; ZeDMD and Pixelcade built in; PIN2DMD/PinDMD3 and DMD-server streaming supported [1][13]. Needs `DMDUtil` plugin enabled; 10.8 standalone README notes external DMD support on macOS/Linux [1]. | **Yes** via Freezy `dmd-extensions` (`DmdDevice.dll`) including virtual DMD and network streaming [19]. | **Partial/untested** on Deck with USB DMD hardware; same libdmdutil path. |
| Freezy's DMD Extensions (`dmdext`, `DmdDevice.dll`, virtual DMD) | **No / not portable.** .NET + Windows APIs; `libdmdutil`/`dmdserver` is the native replacement for VPX DMD frames, and can stream to a `dmd-extensions` WebSocket server on another machine [13][19]. | **Partial/best-effort.** Sometimes loads under Wine but not officially supported and can freeze/crash [19]. | **No** natively. |
| PinMAME ROM emulation | **Yes.** `libpinmame` built into standalone (10.8.1+/10.9) with bundled ROM/NVRAM lookup; 10.8.0 standalone works with standalone layout [1][2][3][38]. | **Yes** via Windows VPinMAME in prefix; most mature legacy path. | **Yes.** |
| AltSound / table audio (BASS/WMP legacy) | **Yes, improved in 10.8.1+.** BASS/SSF issues fixed in 10.8.1; 10.9 adds portable WMP plugin and SDL3/miniaudio audio stack; some old WMP tables lacked sound before fix [6][8][38]. | **Yes** in native Windows stack. | **Yes.** |
| DOF feedback (LEDs, solenoids, shaker, gear, knocker) | **Partial/Yes via `libdof`.** Pinscape, Pinscape Pico, PinOne/PinOne Ultra, LED-Wiz, PacLED64, LED strips and FTDI tested; PAC/Ultimate I/O etc. implemented and ready to test; SSF controllers and Philips Hue not implemented [11][39]. DOF/B2S plugin regressions occurred and were fixed across 2025–2026 betas; stuck outputs are a crash risk [10][12]. | **Yes** via original C# DirectOutput Framework + COM/.NET in prefix (feature-complete reference implementation, but Wine setup is brittle) [35][37]. | **Partial:** USB controllers can work through a powered hub in Desktop Mode; not an MVP target. |
| Cabinet inputs (buttons, plunger, nudge) | **Yes.** SDL3 controller/joystick, direct hidraw Open Pinball Device, velocity-based nudge and plunger speed inputs (10.8.1+/10.9) [1][9][17]. | **Yes** via XInput/DirectInput/SDL/Wine; broad controller support. | **Yes** but: Steam Input virtual gamepad can hide/duplicate controllers; SDL/Steam Deck controller quirks; analog stick tilt caused physics issues in 2025 reports [36]. |
| Multi-display layout | **Yes with caveats.** 10.9 gives per-output `Display` names, fullscreen/windowed modes, geometry, refresh/depth, rotation [7]. X11/kiosk reliable; Wayland needs compositor rules; GNOME poor [15][23]. | **Partial.** Wine windows under X11/XWayland can be positioned, but exclusive fullscreen traps cursor/breaks multi-window per community guides; virtual desktop or borderless preferred [37]. | **No in Gaming Mode; Yes in Desktop Mode** (KDE Plasma Wayland from SteamOS 3.8) [26][27]. |
| Multi-device audio / SSF routing | **Yes in 10.9 line** (separate playfield/backglass/haptic SDL devices, 7 playfield modes, 2 backglass modes) [7][8]. **10.8.x more limited:** 10.8.1 fixed SSF, but community docs note only one device supported/must match [16][38]. | **Yes** in native Windows audio stack (SSF 7.1, vendor/driver quirks) [6]. | **Yes** via PipeWire/ALSA; internal speakers/headphones + USB/HDMI devices. |
| Table/script compatibility | **Partial.** Uses Wine's VBScript engine (`libwinevbs`); many tables work, others need patched sidecar `.vbs` from `vpx-standalone-scripts` [1][10][18]. | **Partial.** Wine VBScript gaps historically; fixed substantially by 2026 [10]; native Windows contains the full Windows stack. | **Same as native.** |

### Version and stack notes

- **10.8.0 stable vs 10.8.1 vs 10.9.0 Beta 2:** 10.8.0 is the only non-prerelease "Latest" on GitHub at time of writing. 10.8.1 is a pre-release series whose tags are labelled "DO NOT USE" and which introduced the plugin-based B2S/PUP/PinMAME/DOF architecture. 10.9.0 Beta 2 (2026-12-12) adds a built-in minimal frontend, BGFX as the default flavor, Live Editor, per-minor-version settings folders, and a much broader plugin set [2][3][6]. vPinOps explicitly requires 10.8.1 or newer because it is "the first build that lets a front end put your backglass and DMD on the right screens" [25]. Plan for 10.9-line features while keeping a compatibility adapter for 10.8.0/10.8.1.
- **B2S configuration is not Windows B2S Server configuration.** In plugin mode, `ScreenRes.txt`, `B2STableSettings.xml`, and `DmdDevice.ini` are not the configuration path; VPX reads its own INI sections (`[Backglass]`, `[ScoreView]`, `[Topper]` in newer builds/plugins) [7][10][16][39]. Older 10.8/10.8.1 builds used `[Standalone]` keys such as `B2SBackglassX`, `B2SBackglassWidth`, `B2SDMDX`, etc., or `[Backglass] BackglassOutput = 2` plus `BackglassWndX/Y/Width/Height` [10][16]. vPinFE's docs likewise describe writing VPX's own INI settings rather than B2S Server files [23].
- **DOF on Linux is functional but still a moving target.** `libdof` explicitly warns it is an AI-assisted 1:1 port of >250 C# files and "NOT fully accurate" [11]. PinOne Linux users needed a serial `udev` rule plus a libdof fix in Dec 2025; shortly after, plugged-in solenoids could stick on in VPX 10.8.1 plugin mode [12]. A later DOF-outage issue with B2SLegacy enabled was confirmed working again at a Sep 2026 commit, and separate DOF-plugin reports continued on Windows too [10]. Treat DOF as best-effort and add an emergency "all outputs off" path if our launcher manages controller power.
- **PUP is genuinely partial.** The native plugin reverse-engineered 4 PUP config files (`PinUpPlayer.ini`-equivalent via VPX INI, `screens.pup`, `playlists.pup`, `triggers.pup`) and renders them into VPX auxiliary outputs. Known gaps include unimplemented `PinDisplay` methods, screen z-order/transparency problems, missing alpha for some BMP masks, label font scaling/image labels/animations, trigger priority quirks, and option `.bat` files that must be applied manually [14][20][39]. Some tables ship option folders that our installer can copy by convention, but arbitrary `.bat` logic cannot be trusted.
- **Wine/Proton stack today:** Legacy guides require a 32-bit prefix plus `winetricks` verbs (`d3dx9`, `dotnet40`, `wsh57`, and often `oleaut32`/`gdiplus`), and warn to disable exclusive fullscreen to avoid mouse trapping [37]. Wine's VBScript shortcomings were substantially fixed in 2026, and the same engine feeds standalone `libwinevbs` [10]. Freezy explicitly stated in 2025 that `dmdext` uses Windows APIs/.NET that are not easily portable to Linux [19]. PinUp Player is closed-source Windows software [14][20]. So Wine is only worth carrying as an optional "Windows compatibility" runner for users who need Windows-only tooling, not as the primary runtime.

### Linux ecosystem / prior art worth reusing

- **Batocera** ships VPX Standalone (v42 ships 10.8.0), added multi-screen cabinet support in v40, and its launcher code already generates screen roles/coordinates into `VPinballX.ini`, maps gamepads to keyboard/joystick controls, and writes `NoAutoLayout` per controller [20]. It explicitly disables gamescope for VPX because gamescope shows one window/output [20]. Its changelog records fixes for Wayland (labwc) VPX multi-screen placement and focus [20]. Its wiki is a practical reference for folder-per-table layout, PUP installation, and sidecar `.vbs` patches [20].
- **Recalbox 10.1** generates VPX settings at every launch from user-facing options (`pinball.profile`, `pinball.screen1/2` by output name, resolutions, cabinet mode PC-only), which is a good model for declarative config-to-INI generation [21].
- **VPinOS** is a beta Debian 13 + Hyprland appliance image bundling VPX, VPinFE, a web `vpxconfig` that writes `hyprland.conf` and `VPinballX.ini`, Pinscape-Cross for Pico configuration, SSF/DOF test tables, and a GPU-driver switcher (Mesa default; NVIDIA proprietary recommended for Turing+; NVIDIA legacy 580 for Maxwell/Pascal/Volta) [22].
- **VPinFE** is a mature Linux/Windows/macOS frontend with a "Screens" model very close to what we need: role mapping for playfield/backglass/score view/topper, identify-screens overlay, playfield rotation test card, per-window `x,y,width,height` overrides, per-launcher VPX screen settings, Sway/Hyprland rule generation, XWayland mode for GNOME/KDE, hotplug handling, and real DMD selection (PIN2DMD/Pixelcade/ZeDMD) [23]. Its `libdof-python`/`libdmdutil-python` integration and config model are worth studying or possibly embedding.
- **PinReady** is an SDL3 + Rust/egui configurator/launcher for VPX 10.8.1/10.9 with screen assignment, controller auto-detection (KL25Z, Pinscape Pico, DudesCab, PinOne), tilt/nudge, audio routing/SSF speaker tests, ZeDMD discovery, folder-per-table migration, and a Docker `virtual-cab` 4-screen test rig [34].
- **vPinOps** is another cabinet front end requiring VPX 10.8.1+ for backglass/DMD window placement [25].
- **`vpx-standalone-scripts` and `vpxtool`** are the standard tools for sidecar `.vbs` script patches, extracting/patching scripts, folder-per-table `.info` files, and shrinking tables [3][18][24].

---

## 3. Reliable topology patterns and pitfalls by OS / display server

### 3.1 X11

- **Use one X screen covering all monitors via RandR.** `xrandr` handles layout, mode, rotation, and primary selection: e.g. `xrandr --output DP-1 --auto --output HDMI-1 --right-of DP-1 --auto`, `--pos`, `--mode`, `--rotate left|right|inverted|normal` [31]. This is what Batocera's older scripts and many cabinet guides do [20].
- **Avoid Xinerama and legacy separate X screens for a cabinet.** Separate screens (`:0.0`, `:0.1`) cannot move/span windows between them and each application is tied to one `DISPLAY`; Xinerama merges screens but has only limited geometry information and is deprecated/removed from newer NVIDIA drivers [31]. A multi-window VPX cabinet (playfield + backglass + DMD) wants a **single logical X screen**.
- **Strengths:** absolute window placement and sizing work; SDL/VPX display enumeration is straightforward; focus control is explicit; reliable with VPX's per-output windows; works with minimal WMs/kiosks.
- **Weaknesses:** legacy stack; GNOME has dropped X11 and KDE plans to; modern Mesa/Wayland frame pacing and mixed scaling features may not be available; no HDR on X11 [15]. Cursor confinement in Wine/Proton fullscreen can still trap the mouse [37].
- **Cabinet recipe:** fix monitor layout/rotation at boot (udev/systemd oneshot calling `xrandr` or `autorandr`), set cabinet monitors primary/arranged consistently, launch a minimal WM, set VPX role displays to absolute/display names, disable screen blanking/compositor animations, hide panels/cursor. Confirm rotation visually (VPinFE's test-card idea is better than trusting connector order) [23].

### 3.2 Wayland (KWin, wlroots/Sway/Hyprland, GNOME)

- **Core behavioral problem:** Wayland compositors, not clients, place windows. Pure Wayland VPX cannot guarantee arbitrary global window positions; windows can pile on one screen or lose focus to the backglass [15][23]. In XWayland, placement requests may also be ignored depending on compositor [15][30].
- **KDE Plasma / KWin (desktop default and SteamOS 3.8 Desktop Mode):**
  - KWin supports manual window rules (position/size, layers, focus) so a 2-screen cabinet with a windowed DMD can work; community guidance uses rules for `Visual Pinball Player`, `Visual Pinball Backglass`, `Visual Pinball Score View`, forces positions, and sets **Focus under pointer** because the playfield pauses when it does not have focus [15].
  - For a **3-screen cabinet**, borderless fullscreen per output usually avoids needing position rules, but focus policy still matters [15].
  - **Pitfalls:** KDE bug 489135 — Wayland has no global "primary screen"; SDL2/GLFW apps may fullscreen on the wrong output because output order is arbitrary. KDE bug 480252 — adaptive sync with fullscreen on one monitor could stop rendering on other monitors; disable adaptive sync if encountered. KDE bugs 502390/504654 — XWayland mixed-resolution/scaling and cursor confinement failures when primary is not leftmost; workaround is 100% scaling and/or gamescope. All four bug reports are collected in [30]. Check current Plasma version before applying old workarounds.
  - **Frame pacing (Mesa/Wayland, 10.9 default):** community guidance requires `MaxPrerenderedFrames = 2` plus `KWIN_DRM_NO_DIRECT_SCANOUT=1` and `KWIN_WAYLAND_SUPPORT_COMMIT_TIMING_V1=0` for KWin, otherwise VPX can lock to half refresh [15]. Verify on target builds; this is a fast-moving area.
- **Sway / Hyprland (dedicated kiosk):**
  - Sway/Hyprland configs assign windows by title to outputs/workspaces; VPinFE can write those rules (`assign [title="^Visual Pinball Backglass$"] 2`, etc.) [15][23]. Sway monitors are addressed as pixel offsets from origin; KWin uses desktop logical arrangement [15].
  - Hyprland is the basis of VPinOS's appliance image [22]. Frame pacing may require `direct_scanout = false` and `commit_timing_enabled = false` on Hyprland per wiki guidance [15].
- **GNOME/Mutter:** no user window-placement rules; not recommended for multi-window cabinets [15][23]. VPinFE's workaround for GNOME/KDE frontends is to run Chromium under XWayland with `--ozone-platform=x11` so it can position its own windows [23]. This is acceptable for desktop use, not for a silent cabinet.
- **Gamescope:** nested use is convenient for single-screen handheld/desktop sessions and resolution/upscaling spoofing [29]. As a DRM-master session compositor it is **one output**; a multi-monitor DRM-master request (issue #1842) was still a feature request through 2026 [29]. Batocera explicitly disables gamescope for VPX because backglass/DMD need other outputs [20]. Gamescope with NVIDIA requires proprietary driver + `nvidia_drm.modeset=1` [29].
- **Wayland/XWayland scaling pitfalls:** XWayland runs at one global resolution/scale; mixed-DPI/multi-resolution setups can produce doubled/blurry windows and broken input hit-testing (KDE bug 502390, still discussed Nov 2025) [30]. Keep cabinet displays at 100% scale. Do not store global pixel coordinates as the canonical model across Wayland and X11.

### 3.3 Steam Deck / SteamOS specifics

- **Gaming Mode** runs a gamescope session. Connecting an external display makes the internal Deck screen go black ("expected behavior"), and Valve's docking FAQ says the only way to enable both/multiple displays is **Desktop Mode** [26]. There is no display picker in Gaming Mode; requests for one run through 2024–2026 [28]. Use Gaming Mode for handheld/single-screen play; use Desktop Mode for docked multi-display or cabinet use.
- **Desktop Mode** is KDE Plasma; **SteamOS 3.8 (2026-06-18) moved Desktop Mode to Wayland by default with Plasma 6.4.3**, adding rotated-display support, per-display scale factors, VRR display support, and external HDR [27]. SteamOS 3.7.8 (2025-05-22) had Plasma 6.2.5, Linux 6.11, newer Mesa, and VRR frame limiting for internal/external displays [27]. This shifts Deck desktop behavior from the older X11+KWin advice in 2025 guides.
- **Dock/bandwidth:** Official dock exposes DisplayPort 1.4 and HDMI 2.0, up to 4K60 or 1440p120, with MST multi-monitor support noted as requiring both HDMI and DP in use [26]. Steam Deck dock multi-monitor/DSC bandwidth failures were fixed by kernel 6.9 (SteamOS 3.7), though users still reported issues with the official dock and two monitors in mid-2025 [28]. Third-party docks vary widely; passive DP→HDMI adapters are unsupported per Valve [26].
- **Steam Deck controls/Steam Input:** Steam runs in the background in Desktop Mode and can present Steam's virtual Xbox gamepad (`28de:11ff`) / filter physical controllers; SDL and Wine/Proton have had multiple version-specific bugs around this [36]. For raw SDL3/Open Pinball Device cabinet mapping, avoid Steam Input indirection (per-game "Steam Input" off or disable Desktop layout), but expect built-in Deck controls to depend on Steam Input in Gaming Mode. Analog stick tilt/trigger inputs caused physics problems in community Steam Deck installs and were recommended disabled [36].
- **Performance:** Deck is a low-power AMD APU; lower render resolution/settings, avoid heavy DMD effects and high-res PUP videos, and expect external-display refresh modes to depend on dock/cable bandwidth. VPX's BGFX/Vulkan multithreaded path is the target [1][6].
- **Container note (inference):** Running our bundle as Docker on SteamOS is awkward in Gaming Mode and immutable-root Desktop Mode; native/Flatpak/AppImage/Distrobox or an appliance image (Batocera/VPinOS style) fits the Deck better. Host udev rules, DRM, PipeWire, and compositor integration are all outside a container unless explicitly passed through.

### 3.4 Fullscreen, focus, rotation, scaling, refresh, VRR

- **Windowed vs borderless vs exclusive:** 10.9 exposes Windowed / Borderless Fullscreen / Exclusive Fullscreen per output; exclusive falls back to borderless if the mode is unavailable [7]. For cabinets, **borderless fullscreen on the role display** is the most predictable. Exclusive fullscreen is riskier for multi-window cabinets and Wine (mouse trap reports) [37]. Some cabinet guides use windowed/positioned mode for DMD/ScoreView overlays over the backglass [15][16].
- **Focus:** VPX pauses/waits if the playfield does not have focus [15]. Use "focus under pointer" or compositor force-focus rules; make sure backglass/ScoreView/PUP/launcher windows never steal keyboard/controller focus. Hide the cursor and disable screen locks/notifications/panels on cabinet displays. VPinFE's experimental "Table Focus" feature exists for this reason [23].
- **Rotation:**
  - Playfield portrait: VPX 10.9 has viewport rotation for cabinet/desktop/FSS views, snapped to 90°; in Legacy/Camera mode 0 follows cabinet display orientation [7]. Auxiliary windows (Backglass/ScoreView/Topper) have their own `Rotation` property for physically rotated screens if the OS is not rotated [7].
  - OS rotation is appropriate only if every app on that display expects it; for example KDE cabinet guidance deliberately keeps the desktop in normal orientation on the playfield and lets VPX/VPinFE handle the portrait view [15][23]. Store **OS rotation** and **rendered/view rotation** separately to avoid double-rotating.
- **Scaling/coordinates:** VPX Linux uses physical pixels for window dimensions (unlike macOS HiDPI logical pixels) [16]. Store output-local rectangles and force 100% compositor scaling for cabinet displays; compute global coordinates at launch for X11/older VPX builds if needed. Note that 10.9 property descriptions call X/Y "position on the selected display" while older standalone/Batocera configs write global desktop coordinates (e.g. backglass on second screen at X=1080/3840) [7][29]; this is a known adapter point to verify per build.
- **Refresh/VRR:** Choose the playfield display's native refresh (e.g. 120/144 Hz) and a compatible fullscreen mode with size/rate/depth fields [7]. BGFX supports VRR when vsync is off [6]; 10.9 Frame Pacing is the recommended default sync mode [6][15]. Avoid enabling compositor adaptive sync if other outputs freeze [30]. Mixed-refresh multi-monitor is workable (playfield high refresh, backglass 60 Hz), but verify frame pacing after changing any monitor's mode.
- **Hotplug:** Displays appear/disappear and can renumber connectors; Wayland output disappearance can close/move windows. VPinFE tracks hotplug and closes/reopens windows when a role display returns, always opening the playfield on the main screen if its display is gone [23]. Our config model should match profiles by the set of display fingerprints and explicitly handle missing roles (fallback playfield to primary, disable missing aux windows).

### 3.5 Drivers, EDID, dummy plugs, and HDMI/refresh pitfalls

- **GPU drivers:** Mesa RADV (AMD), Intel Vulkan, and Mesa NVK (NVIDIA) are the open stack used by VPinOS; NVIDIA proprietary is explicitly recommended there for RTX 20/GTX 16+ (615.x) and Maxwell/Pascal/Volta (580.x legacy), with testers reporting poor pinball performance under NVK. Both NVIDIA proprietary drivers require Secure Boot off for unsigned modules in VPinOS [22]. NVIDIA on Wayland/gamescope requires `nvidia_drm.modeset=1` [29].
- **EDID overrides and dummy plugs:** Screens that report bad/no EDID (TVs, KVM, dummy plug) can be overridden with `drm.edid_firmware=[connector:]file` and forced on with `video=<connector>:<mode>e` [33]. HDMI dummy plugs can emulate a connected display for headless/extra outputs; dump a known-good EDID from `/sys/class/drm/card*-*/edid` and place it in `/lib/firmware` [33]. Connector names can change across suspend/reboot (documented example: DP-6 switched to DP-8), so never key configuration only on `DP-1`/`HDMI-A-1` [33].
- **TV/HDMI bandwidth:** Samsung TVs require "HDMI UHD Color"/Input Signal Plus enabled and sometimes NVIDIA `NVreg_UseHDMI2deepColor=1`; LG TVs require HDMI Deep Color for 4K60; otherwise Linux sees HDMI 1.4 limits [15]. AMD HDMI 2.1 FRL/DSC/VRR support is landing in Linux 7.2/7.3 and disabled by default; community workaround is `amdgpu.dcfeaturemask=0x402` (expected default later in 7.4) [15]. For a cabinet, use certified/active adapters and prefer native DP/HDMI inputs that support the desired resolution/refresh.
- **VRR/HDR:** 10.9 supports BGFX HDR output on Vulkan/Linux/Wayland and optional HDR ancillary windows; DMD reproduction benefits from HDR headroom but HDR is not required for play [6][7]. Treat HDR/VRR as best-effort tuning, not MVP requirements.

---

## 4. Recommended hardware/support tier and configuration data model

### 4.1 Hardware/support tiers

**Tier 0 — MVP target (must work reliably):**

- **Platforms:** x86_64 Linux desktop/PC; Steam Deck in Desktop Mode (single-screen handheld and docked single external display). Pinned VPX build with adapter (10.8.x and/or 10.9.x).
- **Displays:** 1–3 displays in desktop, 2-screen cabinet, or 3-screen cabinet roles (`playfield`, `backglass`, `dmd`/ScoreView; topper optional if a 4th display exists in 10.9). X11 single X screen, KDE KWin Wayland, Sway/Hyprland Wayland; borderless fullscreen per role. 100% scaling on cabinet displays; rotation tested with a visible test pattern.
- **Controllers:**
  - Keyboard and standard SDL3 Game Controller devices (Xbox/PlayStation/third-party gamepads) via SDL mappings [1][36].
  - **Pinscape Pico** using a recent build (after 2026-11-09 for OPD on Linux/macOS, or gamepad fallback), configured via Pinscape-Cross [17][22][34].
  - **Pinscape KL25Z** as joystick/HID device; note the 10-second reboot timeout workaround and missing accelerometer on newer USB-C FRDM-KL25Z boards [17][34].
  - USB HID keyboard encoders (I-PAC/KeyWiz-style) as keyboard input; standard SDL joystick fallback (`GamepadOverride = 0`) if needed [1].
- **Audio:** PipeWire/PulseAudio/ALSA; single stereo or 7.1 sound device. **One 7.1 device with SSF** is the primary cabinet recommendation; separate playfield/backglass device outputs are supported on 10.9 where validated [7][8]. Headphone/desk profile and per-table volumes.
- **Table features:** PinMAME ROMs, `.directb2s` backglass, FlexDMD/UltraDMD/PinMAME DMD via ScoreView, altSound, sidecar script patches. Basic PUP packs as best-effort (not required).
- **Feedback:** DOF via `libdof` on Pinscape/Pinscape Pico for basic LEDs/contactors is **opt-in beta**; provide a clean disable path and never make startup depend on DOF.

**Tier 1 — Best effort / advanced cabinet:**

- LED-Wiz, PacLED64, PinOne/PinOne Ultra, PacDrive/Ultimate I/O (libdof tested or implemented/ready-to-test; udev rules required) [11][12].
- Teensy/Wemos addressable LED strips, DudesCab, PinControl, Art-Net/DMX (some require `Cabinet.xml`) [11][39].
- Real DMD panels: ZeDMD (USB/SPI/WiFi), Pixelcade, PIN2DMD, PinDMD3 via DMDUtil/libdmdutil [1][13].
- Full PUP packs and PUP topper/video features, Serum/VNI colorization, HDR/VRR, 4+ displays, Steam Deck docked to two external displays, ARM SBCs (Raspberry Pi/RK3588), Batocera/Recalbox integration, Wine/Proton compatibility runner.
- Multi-device audio beyond one 7.1 card; haptic-tactile transducer output (10.9 haptic device) [7][8].

**Tier 2 — Not supported / not recommended:**

- DOF-controlled SSF/audio feedback controllers, Philips Hue (not implemented in libdof) [11]; use audio-driven SSF instead.
- Freezy `dmd-extensions`/virtual DMD on Linux (Windows-only; use `libdmdutil` or a separate Windows/remote DMD server) [13][19].
- PinUp Player Windows `.exe`/`.bat` mini-games and arbitrary option scripts; demanding PUP packs as a baseline requirement [14][20].
- Multi-display Gaming Mode / gamescope-as-DRM-master cabinet; GNOME Wayland cabinet without XWayland workarounds; mixed-DPI Wayland cabinet.
- Running the app as root/sudo, or requiring `sudo` at runtime for hardware access (install udev rules at package/setup time; tighten rules with VID/PID and group/uaccess where possible instead of blanket `MODE="0666"`).

**Hardware notes / udev:**

| Device | Linux status | Notes / udev |
|---|---|---|
| Pinscape Pico | Tested in libdof; OPD + gamepad + keyboard + XInput interfaces [11][34] | VID:PID `1209:eaeb`; udev rules must grant `hidraw`/USB access, and Pinscape-Cross's packaged `99-pinscape.rules` must also cover bootloader `2e8a` IDs for firmware updates [34]. IR TV on/off via `hidapitester` is possible on Linux [17]. |
| Pinscape KL25Z | Tested in libdof [11] | HID VID/PID `FAFA:00F0`–`00FF`; udev `hidraw` rule e.g. `SUBSYSTEM=="hidraw", ATTRS{idVendor}=="fafa", ATTRS{idProduct}=="00f0", GROUP="plugdev", MODE="0666"` (adjust per unit) [11][17]. Default firmware can reboot every 10 s if joystick is unread; disable via Windows Config Tool or Linux Python/HID workaround [17][34]. Newer USB-C FRDM-KL25Z lacks accelerometer [17][23]. |
| PinOne / PinOne Ultra | Tested in libdof [11] | Classic PinOne: serial `/dev/ttyACM*` VID `0e8f`, PID `9207`; issue #31 needed `SUBSYSTEM=="tty", ENV{ID_VENDOR_ID}=="0e8f", ENV{ID_MODEL_ID}=="9207", MODE="0660", GROUP="plugdev"` [12]. PinOne Ultra/current firmware: HID VID `39f5`, PID `9200`–`92ff`; use `ComPort = HID`, do not point at its serial port (can enter firmware-update mode); udev `SUBSYSTEM=="hidraw", ATTRS{idVendor}=="39f5", MODE="0666"` [11]. |
| LED-Wiz | Tested in libdof [11] | 32 outputs, 49 PWM levels per DirectOutput docs; shares `FAFA:00Fx` ID family—libdof distinguishes LedWiz vs Pinscape via joystick capability/HID [11][35][39]. |
| PacLED64 / PacDrive / Ultimate I/O | PacLED64 tested; PAC controllers implemented via libusb, ready to test [11] | VID `d209`; udev USB rules for PIDs `1401`–`1404`, `1500` (PacLED64/PacDrive) in libdof NOTES; Ultimate I/O also referenced by cyberpinball/DOFLinx [12][35][39]. Do not assume feature parity with Windows DOF. |
| Standard gamepads / arcade encoders | Supported via SDL3 controller/joystick | Store SDL GUID + mapping; VPX controller button indices are 1-based; `GamepadOverride=0` switches to SDL joystick [1]. Steam Input may create a virtual `28de:11ff` gamepad [36]. |
| DOF config files | Import only | Our app should import/validate Config Tool exports (`directoutputconfig*.ini`, `GlobalConfig_B2SServer.xml`, optional `Cabinet.xml`) rather than generate DOF logic. `libdof` auto-detects major controllers without `Cabinet.xml`; `Cabinet.xml` is needed for Teensy/Wemos/PinControl/Art-Net and explicit mappings [11][12][39]. |

**Latency notes:** VPX polls input targeting <1 ms resolution and syncs PinMAME/physics to ~0.5 ms; BGFX's multithreaded engine lowers latency vs legacy single-threaded GL/DX9; FastFlips skips emulated CPU steps for flipper response; visual latency is at least one display frame plus compositor/USB/display processing [5]. Practical implications (inference): use wired USB, avoid unnecessary Steam Input remapping layers for cabinet controllers when raw SDL/OPD works, prefer BGFX + Frame Pacing/Vsync tuned for the display, avoid compositor scaling/upscaling where possible, and test input/display latency in the actual cabinet rather than assuming.

### 4.2 Recommended configuration model (TOML + generated artifacts + per-table deltas)

**Why TOML:** comments, strong typing, no significant whitespace, easy to diff and script, mature parsers in Python/Rust/Go/JS; good for a user-editable appliance config while still machine-friendly. Keep JSON for interchange/table metadata (VPX already proposes `.info` JSON for portable table metadata) and for API responses; do not make users hand-edit generated `VPinballX.ini` or compositor rules.

**Design principles:**

1. **Separate portable vs machine-specific data.** Portable table files live in the table folder (`<table>.vpx`, `.directb2s`, `pupvideos/`, `altsound/`, `pinmame/`, `.vbs` patch, `.info`) [3]. Machine-specific display/audio/controller overrides live in our config, keyed by a stable table identifier (folder path + table filename, plus VPS/ROM ID if known), never in the shared table folder.
2. **Abstract VPX concepts, adapt per build.** Store semantic values (`role = "dmd"`, `fullscreen = "borderless"`, `output_mode = "floating"`, `rotation = 90`) and map them to 10.8/10.8.1 legacy keys vs 10.9 keys at launch. This avoids leaking changing raw integers (`BackglassOutput = 1/2` semantics moved between docs/builds) into user config [7][10][16].
3. **Identify displays by EDID fingerprint, not connector order.** Fingerprint = hash of EDID base block / manufacturer+model+serial; store connector as a hint and allow manual alias ("left playfield", "backglass TV"). Profile matching uses the set of connected fingerprints so dock/undock and cable changes select the right profile. Keep a fallback: if no profile matches, offer auto-detected role suggestions and an identify-screens/test-card flow [23].
4. **Store output-local geometry, not global desktop coordinates.** Store `rect = {x,y,width,height}` relative to the output in that output's pixel space with `scale = 1.0` expected; compute global coordinates/VPX fields per display-server adapter. Record whether a rotation is an OS display rotation or a VPX render/view rotation.
5. **Audio by logical route + discovered device identity.** Store profile routes (`playfield_sink`, `backglass_sink`, `haptic_sink`) and modes; resolve sinks at launch from PipeWire node names / ALSA card+device with human SDL names as fallback, because SDL device names are what VPX matches (case-sensitive, exact) and can change when PipeWire profiles or USB devices change [8][16][32].
6. **Input by controller identity + action map.** Store OPD preference, SDL controller GUID/name, udev serial/port where available, action map, nudge/plunger sensor units, and NoAutoLayout choices. Let users disable Steam Input for cabinet profiles. Keep keyboard mappings as a fallback.
7. **DOF by reference.** Store DOF enabled flag, config directory path, selected feedback profile, and controller safety options; import Config Tool exports unchanged.
8. **Per-table overrides are sparse deltas.** Only store changed fields; generate a temporary table INI and pass `-TableIni` with `-Play`, or write `<table>.ini` only if the user explicitly wants it in the table folder [3][4]. 10.9 supports `Global/ProfileName` for `<table><profile>.ini` selection too [3][7]. Verify `-TableIni` behavior on the pinned build.
9. **Versioning and migration.** Include `schema = 1` and record the tested VPX build and settings path. VPX paths/sections differ across 10.8/10.8.1/10.9 (`~/.vpinball` in old README vs `~/.local/share/VPinballX/<minor>/` in 10.9) [1][3][24]; detect installed builds and keep per-build generated trees. Never overwrite unknown user settings silently; back up and diff generated INI.

**Example canonical config (illustrative, recommendation):**

```toml
schema = 1

[app]
session = "auto"                    # auto | x11 | wayland | steamdeck-desktop | kiosk
default_profile = "cabinet"
vpx_build = "10.9.0-7328"           # pinned/tested build; adapter chooses INI keys
frontend = "vpinfe"                 # builtin | vpinfe | external
require_scale_1 = true              # warn/refuse cabinet profile on scaled outputs

[profiles.cabinet]
# Auto-selected when the connected display fingerprint set matches (order-independent)
match_displays = [
  "edid:sha256:<playfield-edid-hash>",
  "edid:sha256:<backglass-edid-hash>",
  "edid:sha256:<dmd-edid-hash>",
]

[[profiles.cabinet.displays]]
id = "edid:sha256:<playfield-edid-hash>"
connector_hint = "DP-1"             # informational; may change across boots
role = "playfield"
mode = { width = 1080, height = 1920, refresh = 120, depth = 32 }
os_rotation = "normal"              # normal | left | right | inverted
render_rotation = 90                # VPX cabinet viewport rotation, quarter turns
scale = 1.0
primary = true                      # X11 primary/frontend convention only
fullscreen = "borderless"           # windowed | borderless | exclusive

[[profiles.cabinet.displays]]
id = "edid:sha256:<backglass-edid-hash>"
connector_hint = "HDMI-A-1"
role = "backglass"
mode = { width = 1920, height = 1080, refresh = 60, depth = 32 }
fullscreen = "borderless"
output_mode = "floating"            # disabled | floating | embedded
rotation = 0                        # rendered content rotation if screen is mounted rotated

[[profiles.cabinet.displays]]
id = "edid:sha256:<dmd-edid-hash>"
connector_hint = "DP-2"
role = "dmd"                        # maps to VPX ScoreView window
mode = { width = 1024, height = 768, refresh = 60, depth = 32 }
fullscreen = "windowed"
output_mode = "floating"
rect = { x = 148, y = 64, width = 728, height = 640 } # output-local physical px
rotation = 0
scale = 1.0

[profiles.cabinet.audio]
route_profile = "cabinet"           # cabinet | headphones | desk
playfield_sink = "alsa_output.usb-XXXX-analog-surround-71" # PipeWire node.name preferred
backglass_sink = "alsa_output.usb-XXXX-analog-surround-71"
haptic_sink = ""                    # optional 10.9+ haptic output; empty = disabled
playfield_mode = "ssf"              # stereo | rear | surround | 6ch | ssf | front_right
backglass_mode = "front"            # front | front_left
volume = { backglass = 100, playfield = 100, haptic = 100 }

[profiles.cabinet.input]
controller_profile = "pinscape-pico-opd"
use_steam_input = false
nudge = { sensor = "opd", cabinet_weight_kg = 90, gravity_range = 2 }
plunger = { position = true, velocity = true }

[profiles.cabinet.dof]
enabled = true                      # opt-in/beta; false = play without feedback
config_dir = "~/.local/share/VPinballX/10.9/directoutputconfig"
safety_all_off_on_exit = true

# Sparse machine-specific per-table deltas (keyed by stable table id)
[profiles.cabinet.tables."vps:1234"]
dmd = { rect = { x = 200, y = 100, width = 624, height = 480 }, rotation = 0 }
pup = { option_dir = "PuP-Pack_Options/Option 2 - FullDMD on Backglass" } # copied as files, never executed as .bat
audio = { backglass_volume = 85, playfield_volume = 100 }
view = { render_rotation = 90 }
```

**Adapting to VPX and OS:** The emitter should produce a complete per-launch INI derived from defaults + machine profile + table deltas, using 10.9 keys such as `[Player] PlayfieldDisplay`, `PlayfieldFullScreen`, `PlayfieldWndX/Y`, `PlayfieldWidth/Height`, `PlayfieldFSWidth/Height/RefreshRate/ColorDepth`, `[Backglass] BackglassOutput/Display/FullScreen/WndX/WndY/Width/Height/FSWidth/FSHeight/RefreshRate/ColorDepth/Rotation`, `[ScoreView] ...`, `[Topper] ...`, `[Player] SoundDevice/SoundDeviceBG/SoundDeviceHaptic`, `Sound3D/Sound3DBackglass/Sound3DHaptic`, `MusicVolume/SoundVolume/HapticVolume`, and `[Plugin.*] Enable` toggles [7]. For 10.8/10.8.1, map to `[Standalone]`/`[Backglass]` legacy keys (`B2SBackglassX`, `B2SBackglassWidth`, `B2SDMDX`, `DMDX/Y`, `FlexDMDWindowX`, etc.) [1][10][16]. On Wayland, additionally generate compositor rules:
- KWin: window rules for role window titles/positions/layers + focus-under-pointer guidance, or rely on per-output borderless fullscreen for 3-screen cabinets [15].
- Sway/Hyprland: `assign [title="..."] output` rules and focus rules; VPinFE already implements this pattern [23].
- X11: optional `xrandr` layout/rotation script and WM rules; watch primary monitor ordering for XWayland cursor bugs [30].

**Auto-detection vs explicit:** Auto-detect outputs via SDL3/kernel sysfs/XWayland/Wayland compositor; auto-detect audio sinks via PipeWire (`pactl`/`pw-dump`/`wpctl`) plus SDL name; auto-detect input devices via SDL GUIDs and USB/HID IDs; auto-detect DOF controllers via USB IDs [8][11][22][23]. Store the auto-detected inventory only as cache/diagnostics; require explicit confirmation of screen roles (identify overlay + rotation test card) and audio/controller mapping the first time a profile is created. Never depend on enumeration order [30].

**Per-table vs per-machine split:** Per-table data = DMD/backglass window rect/rotation override if the table's backglass art needs it, PUP layout option files, table view/POV, audio volumes, controller profile, PUP/DOF enabled flags. Per-machine = display fingerprints, topology/roles, GPU/session rules, device names/IPs, udev/DOF paths. Portable media, ROMs, `.vbs` patches, `.directb2s`, `altsound`, colorization files stay in the table folder following VPX FileLayout [3].

---

## 5. Risks and unknowns

1. **VPX release churn / beta instability:** No 10.9 stable release exists as of 2026-12-18; 10.8.1 builds are pre-releases tagged "DO NOT USE"; plugin defaults, INI keys, settings paths, audio device semantics, B2S/PUP behavior, and Serum file formats changed across 10.8/10.8.1/10.9 [2][3][6][7][10][13][16]. Our installer must pin/record a build and validate compatibility; users upgrading VPX can break previously working cabinets.
2. **Wayland fragmentation:** Compositor-specific rules, output ordering, mixed DPI, focus, frame pacing env vars, and XWayland cursor/scaling bugs are active areas; SteamOS 3.8 switching Desktop Mode to Wayland changes assumptions from 2025 guides [15][23][27][30]. Pure Wayland window placement for multi-window VPX relies on compositor policy that may change. X11 remains deterministic but is slowly being deprecated [15].
3. **Steam Deck dock/Gaming Mode uncertainty:** Multi-display in Gaming Mode is unavailable today; future SteamOS updates could change this [26][28]. Dock MST/bandwidth behavior varies by dock/monitor/cable/kernel; official dock user reports still conflict [26][28]. Gaming Mode controller path is Steam-Input-dependent and has version-specific SDL/Proton regressions [36].
4. **DOF safety and maturity:** `libdof` is an AI-assisted port with acknowledged inaccuracies; plugin regressions have broken outputs and crashes could strand solenoids energized [10][11][12]. Udev permissions for hidraw/tty/USB vary across distros; Flatpak/Snap/Steam Deck immutable root complicate rule installation. DOF Config Tool exports are external/online and account-bound; an offline standalone config path needs validation.
5. **PUP parity and scripts:** Native PUP remains partial and some packs rely on Windows `.bat` option scripts, executables/minigames, fonts, or exact z-order/alpha behavior [14][20][39]. Table script patches are community-maintained and version-specific [18]. Supporting "any PUP pack" is not realistic for MVP.
6. **Audio device identity and latency:** SDL/PipeWire device names can change with profiles/reboots/USB enumeration; separate USB devices can have clock drift and independent buffering (inference); PipeWire quantum tuning trades latency against xruns [32]. Version-specific VPX audio behavior (10.8 single-device limitation vs 10.9 three devices; SSF bugs fixed in 10.8.1) may surprise users on old builds [8][16][38].
7. **Hardware availability/config tools:** Windows-only Pinscape Config Tool remains the upstream default; Pinscape-Cross is the Linux option; newest KL25Z boards lack accelerometers; Pinscape Pico OPD was broken on Linux until Nov 2026 builds; PinOne Ultra serial port must not be opened as a normal serial device [11][17][22][23][34]. Real-DMD hardware and LED/Ultimate I/O support are listed as tested or ready-to-test with limited independent evidence on Linux.
8. **Container packaging:** Docker is poorly suited for host display layout, udev rules, DRM/KMS, PipeWire, and compositor rule generation; it can work with bind-mounted devices/sockets on a desktop but adds failure modes on Steam Deck/immutable distros (inference). Native package/AppImage/Flatpak+host helper or appliance image is safer.
9. **Untested in this research:** No measurements were made of input latency across controllers, audio latency/clock drift with multiple cards, Steam Deck performance on VPX 10.9, real hardware DMDs, PUP packs, or actual 10.8.1/10.9 multi-window placement on every compositor. Claims above are sourced from docs/issues/community wikis, and all support-tier assignments should be verified on reference hardware before publishing a compatibility list.

---

## 6. Numbered source list (all accessed 2026-12-18)

1. **Visual Pinball Standalone README** (build/run, paths, `-listsnd`, SDL controller mappings, external DMDs, ImplicitDMD/script workarounds, OPD notes): https://github.com/vpinball/vpinball/blob/standalone/standalone/README.md
2. **Visual Pinball releases** (10.9.0 Beta 2, 2026-12-12; 10.8.1 pre-release builds marked "DO NOT USE"; 10.8.0, 2025-01-29): https://github.com/vpinball/vpinball/releases ; https://github.com/vpinball/vpinball/releases/tag/v10.9.0-7328-01908a0fb ; https://github.com/vpinball/vpinball/releases/tag/v10.8.0-2051-28dd6c3
3. **VPX docs — FileLayout.md** (10.9 folder-per-table layout, settings paths, `.info`, per-table/profiles, `serum/`, `pupvideos/`, `altcolor/`): https://github.com/vpinball/vpinball/blob/master/docs/FileLayout.md
4. **VPX docs — Command Line.md** (`-Play`, `-Edit`, `-PrefPath`, `-Ini`, `-TableIni`, `-CaptureAttract`): https://github.com/vpinball/vpinball/blob/master/docs/Command%20Line.md
5. **VPX docs — Latency.md** (input poll <1 ms, PinMAME/physics sync ~0.5 ms, FastFlips, visual/compositor latency): https://github.com/vpinball/vpinball/blob/master/docs/Latency.md
6. **VPX docs — Changelog.txt** (10.9 plugin list/features, BGFX default, audio haptic device, HDR/VRR, PUP/B2S/DOF caveats): https://github.com/vpinball/vpinball/blob/master/docs/Changelog.txt
7. **VPX — Settings_properties.inl (master / 10.9 line)** (authoritative settings for displays, fullscreen modes, rotation, audio devices/modes, volumes, plugins): https://github.com/vpinball/vpinball/blob/master/src/core/Settings_properties.inl
8. **VPX — AudioPlayer.h and AudioPlayer.cpp (master)** (SDL3/miniaudio, separate backglass/playfield/haptic devices, SSF modes, device selection by name): https://github.com/vpinball/vpinball/blob/master/src/audio/AudioPlayer.h ; https://github.com/vpinball/vpinball/blob/master/src/audio/AudioPlayer.cpp
9. **VPX docs — Open Pinball Device User Guide** (OPD support, Linux/macOS signature caveat): https://github.com/vpinball/vpinball/blob/master/docs/Open%20Pinball%20Device%20User%20Guide.md
10. **VPX issues — B2S/standalone configuration and regressions:** #2461 (B2S visible by default, 2025-05 to 2025-08): https://github.com/vpinball/vpinball/issues/2461 ; #3014 (B2SLegacy defaults/frozen animations, 2026-01): https://github.com/vpinball/vpinball/issues/3014 ; #3517 (DOF not working on some tables/Linux, 2026-06 to 2026-09 comments): https://github.com/vpinball/vpinball/issues/3517 ; #3322 (Pinscape DOF plugin malfunction/plugin architecture, 2026-04 to 2026-09 comments): https://github.com/vpinball/vpinball/issues/3322 ; #582 (Wine VBScript fixes, 2026-09): https://github.com/vpinball/vpinball/issues/582
11. **vpinball/libdof README** (tested/implemented controllers, PinOne Ultra HID IDs/udev, AI-assisted port warning, platforms): https://github.com/vpinball/libdof
12. **vpinball/libdof NOTES.md and issue #31** (PAC udev rules; PinOne Linux DOF detection/stuck solenoid discussion, 2025-12): https://github.com/vpinball/libdof/blob/master/NOTES.md ; https://github.com/vpinball/libdof/issues/31
13. **vpinball/libdmdutil README** (ZeDMD, Pixelcade, PIN2DMD, PinDMD3, dmdserver, Serum `.cROMc` only): https://github.com/vpinball/libdmdutil
14. **VPX Standalone: Reverse Engineering PinUP Player (jsm174 gist, 2025-03)** and **dekay wiki PUP Reverse Engineering (updated 2026-10)**: https://gist.github.com/jsm174/e5aa4ebe70052b5cf2ef49ab40c35dfb ; https://github-wiki-see.page/m/dekay/vpinball-wiki/wiki/PUP-Reverse-Engineering
15. **dekay vpinball wiki — Linux (updated 2026-12-15)** (Wayland placement/focus, KWin/Sway/Hyprland rules, Frame Pacing env vars, TV/HDMI/VRR troubleshooting): https://github-wiki-see.page/m/dekay/vpinball-wiki/wiki/Linux
16. **dekay vpinball wiki — VPinball Ini** (10.8/10.8.1 INI keys, SoundDevice/SoundDeviceBG notes, Sound3D modes, display sizes): https://github-wiki-see.page/m/dekay/vpinball-wiki/wiki/VPinball-Ini
17. **dekay vpinball wiki — Pinscape KL25Z and Pinscape Pico Controllers (updated 2026-11)** and **DOF page**: https://github-wiki-see.page/m/dekay/vpinball-wiki/wiki/Pinscape-KL25Z-and-Pinscape-Pico-Controllers ; https://github-wiki-see.page/m/dekay/vpinball-wiki/wiki/DOF-%E2%80%90-The-Direct-Output-Framework
18. **jsm174/vpx-standalone-scripts** (sidecar `.vbs` table patches): https://github.com/jsm174/vpx-standalone-scripts
19. **freezy/dmd-extensions README / Server docs and issue #532** (dmdext features, Windows-only nature, Linux inquiry 2025): https://github.com/freezy/dmd-extensions ; https://github.com/freezy/dmd-extensions/tree/master/Console/Server ; https://github.com/freezy/dmd-extensions/issues/532
20. **Batocera wiki — Visual Pinball X (updated 2026-10)** and **Batocera vpinball windowing/emulator code** and **Batocera Changelog**: https://wiki.batocera.org/systems:vpinball ; https://github.com/batocera-linux/batocera.linux/blob/master/python-src/batocera-launch/batocera_launch/emulators/vpinball/windowing.py ; https://github.com/batocera-linux/batocera.linux/blob/master/python-src/batocera-launch/batocera_launch/emulators/vpinball/emulator.py ; https://github.com/batocera-linux/batocera.linux/blob/master/batocera-Changelog.md
21. **Recalbox Wiki — Visual Pinball usage and settings (2026)** (auto-generated settings, cabinet mode, screen output names): https://wiki.recalbox.com/en/tutorials/games/guides/vpinball/usage-and-settings
22. **VPinOS README** (Debian 13/Hyprland appliance, vpxconfig, Pinscape-Cross, GPU driver selection): https://github.com/vpinos/vpinos
23. **VPinFE README and Screens wiki (updated 2026-12-14)** (screen roles, test card/rotation, Wayland rules/XWayland, hotplug, real DMD, per-table profiles): https://github.com/vpinfe/vpinfe ; https://github.com/vpinfe/vpinfe/wiki/Screens
24. **PinReady README** (SDL3 configurator/launcher for VPX 10.8.1/10.9, controllers, audio/SSF, ZeDMD, virtual-cab Docker): https://github.com/Le-Syl21/PinReady
25. **vPinOps — Get Visual Pinball** (10.8.1+ requirement for frontend window placement): https://vpinops.com/start/get-visual-pinball
26. **Steam Support — Docking the Steam Deck** (Gaming Mode single-display behavior, external display basics): https://help.steampowered.com/en/faqs/view/4C18-08B5-DEC9-3AF4 ; **Steam Deck Dock tech specs** (DP 1.4/HDMI 2.0, MST caveat): https://www.steamdeck.com/en/tech/dock
27. **SteamOS release notes** — 3.8 (2026-06-18: Plasma 6.4.3 Wayland default, rotation/per-display scaling/VRR) and 3.7.8 (2025-05-22: Plasma 6.2.5, kernel 6.11, VRR frame limiting): https://store.steampowered.com/news/app/1675200/view/697641379212298072 ; https://store.steampowered.com/news/app/1675200/view/820329049655084700
28. **ValveSoftware/SteamOS issues** — #1399 multi-monitor dock/DSC fix (2024–2025): https://github.com/ValveSoftware/SteamOS/issues/1399 ; #1568 monitor selection in Gaming Mode (2024–2026): https://github.com/ValveSoftware/SteamOS/issues/1568
29. **ValveSoftware/gamescope README, issue #1842, ArchWiki Gamescope** (nested compositor, single DRM-master output limitation, NVIDIA requirements): https://github.com/ValveSoftware/gamescope ; https://github.com/ValveSoftware/gamescope/issues/1842 ; https://wiki.archlinux.org/title/Gamescope
30. **KDE bug reports** — 480252 (adaptive sync fullscreen/other monitors): https://bugs.kde.org/show_bug.cgi?id=480252 ; 489135 (Wayland no primary output/fullscreen wrong screen): https://bugs.kde.org/show_bug.cgi?id=489135 ; 502390 (XWayland mixed-resolution scaling): https://bugs.kde.org/show_bug.cgi?id=502390 ; 504654 (XWayland fullscreen cursor confinement): https://bugs.kde.org/show_bug.cgi?id=504654
31. **ArchWiki — Multihead** (RandR/xrandr, separate X screens, Xinerama): https://wiki.archlinux.org/title/Multihead
32. **PipeWire documentation** — combine-stream module: https://docs.pipewire.org/page_module_combine_stream.html ; pipewire.conf/default quantum/latency: https://docs.pipewire.org/page_man_pipewire_conf_5.html ; pw-top: https://docs.pipewire.org/page_man_pw-top_1.html
33. **Linux kernel docs — EDID and kernel parameters (`drm.edid_firmware`, `video=`)** and connector-name drift example: https://docs.kernel.org/admin-guide/edid.html ; https://docs.kernel.org/admin-guide/kernel-parameters.html ; https://foosel.net/til/2023-04-11-how-to-override-the-edid-data-of-a-monitor-under-linux
34. **Pinscape documentation** — Pinscape Controller KL25Z README: https://github.com/mjrgh/Pinscape_Controller ; Pinscape Pico README: https://github.com/mjrgh/PinscapePico ; Pinscape-Cross Linux user guide: https://github.com/superhac/pinscape-cross/blob/master/docs/USER_GUIDE.md ; Open Pinball Device HID spec: http://mjrnet.org/pinscape/OpenPinballDevice/OpenPinballDeviceHID.htm
35. **DirectOutput hardware documentation** and **DOFLinx Linux overview**: https://directoutput.github.io/DirectOutput/hardware.html ; https://doflinx.github.io/docs/linux/01_Overview.html
36. **Steam Input / Steam Deck controller sources** — Steamworks Steam Input gamepad emulation best practices: https://partner.steamgames.com/doc/features/steam_controller/steam_input_gamepad_emulation_bestpractices ; ArchWiki Steam Deck controller/Steam Input: https://wiki.archlinux.org/title/Steam_Deck ; SDL issues #11861: https://github.com/libsdl-org/SDL/issues/11861 ; #14410: https://github.com/libsdl-org/SDL/issues/14410 ; Steam Deck vpxinstaller: https://github.com/M0J0144/vpxinstaller
37. **Legacy Wine/VPX guides** — VPINBALL.COM Visual Pinball on Linux via Wine guide (2021): https://vpinball.com/forums/topic/visual-pinball-on-linux-via-wine-a-guide/ ; VPForums Wine/VPM setup discussion (2020): https://www.vpforums.org/index.php?showtopic=43650
38. **VPForums — Linux Pinscape support in VPX? thread (Nov 2025)** (Batocera 42 ships 10.8.0, DOF support, SSF/BASS fixes in 10.8.1): https://www.vpforums.org/index.php?showtopic=56285
39. **Cyber Pinball manual (French community guide) — VPX plugins: backglass, PUP and DMD; LED and feedback (DOF)** (plugin-mode config replaces ScreenRes/B2STableSettings/DmdDevice.ini; PUP `.bat`/priority behavior; libdof USB IDs/Cabinet.xml): https://github.com/gocode/cyberpinball/blob/main/docs/manual/vpx-plugins-backglass-pup-and-dmd.md ; https://github.com/gocode/cyberpinball/blob/main/docs/manual/led-and-feedback-dof.md
