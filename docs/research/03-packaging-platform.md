# 03 — Packaging, Distribution, Runtime, and Platform Constraints

**Research date:** 2026-12-18
**Scope:** Linux virtual-pinball bundle (Visual Pinball X / libPinMAME + frontend, table manager, multi-display setup) targeting Steam Deck / SteamOS, Linux desktop/PC, and dedicated multi-display cabinets.
**Method:** Fresh web research using primary documentation first (Valve, Flatpak/Flathub, AppImage, Distrobox, Docker/Podman, NVIDIA, Wine/Proton, Visual Pinball/PinMAME, PipeWire, KDE/systemd, licensing bodies), supplemented by community reports and issue trackers where noted. All sources are numbered in §6 and accessed 2026-12-18 unless otherwise stated.

**Reading conventions:**
- Statements backed by a source carry a `[n]` citation.
- Recommendations and architectural judgments that go beyond a direct source statement are marked **[Inference]**.
- Source types are tagged in §6: **[P]** primary/official, **[S]** secondary/journalism, **[C]** community/issue tracker/wiki.
- Legal notes are a risk summary, not legal advice.

---

## 1. Executive summary / bottom line

### 1.1 Version snapshot (2026-12-18)

- **Visual Pinball X (VPX):** The latest GitHub "Latest" non-prerelease is **10.8.0 (2025-01-29)**; the newest pre-release is **10.9.0 Beta 2 (2026-12-12)** with a 109.5 MB `linux-x64` tarball asset [71]. The 10.8.1+ development line introduced the cross-platform plugin system (PinMAME, B2S, DOF, PUP, Serum/VNI, DMD plugins), which is still described by contributors as work-in-progress [73][74][76][80]. Linux standalone BGFX is the actively developed target; legacy GL/DX9 flavors are deprecated [62][63].
- **SteamOS:** Stable is **SteamOS 3.9.5 (2026-10-23)**, rebased on Linux 7.2 and KDE Plasma 6.7.3, with a **3.9.8** patch on 2026-12-10 [1][2]. SteamOS 3.8 (2026-06-18) moved Desktop Mode to **Wayland by default**, while keeping X11 selectable via developer settings/`steamosctl` [3]. SteamOS 3.7.8 (2025-05-22) was the first stable 3.7 release and brought kernel 6.11 / Plasma 6.2.5 / VRR frame limiting [4].
- **Hardware support:** Valve lists only **Steam Deck, Steam Machine, Steam Frame, and Lenovo Legion Go S** as officially "Powered by SteamOS"; other AMD handhelds/desktops are **beta** support, and Valve's PC installation path currently supports **AMD GPUs only** [7][16].
- **Linux desktop packaging status:** We found a community AUR package (`vpinball`, packaging a 10.8.1 snapshot) [85], Linux frontends shipping `.deb`/AppImage (PinballUX) [83] and `VPinFE` [82], and Batocera v40+ pincab integration [79]. We did **not** find an existing Visual Pinball Flatpak on Flathub in this research pass. **[Inference]** This is a greenfield opportunity, but also means there is no prior art for Flathub permission review or Steam Deck Flatpak testing.

### 1.2 Bottom line by target

| Target | Recommended primary delivery | Secondary / fallback | Why (short) |
|---|---|---|---|
| **Steam Deck / SteamOS** | **Flatpak** (Flathub or self-hosted OSTree repo), installed in Desktop Mode / Discover, added as a non-Steam Steam shortcut for Gaming Mode | AppImage or `~/.local/bin` binary in Desktop Mode; Distrobox only for extra dependencies; Steam store app later if legally/operationally justified | Valve explicitly recommends Flatpak on SteamOS; Flatpaks live on the writable portion and survive OS updates; Gaming Mode is single-display only; root/pacman installs are wiped by OS updates [5][8][9][18][22] |
| **Linux desktop / PC** | **Flatpak** as the default GUI install | AppImage for "one file" / offline; native `.deb`, `.rpm`, AUR for distro-integrated users | Best balance of install UX, sandbox, updates, and cross-distro reach; Flatpak GPU/audio/X11/Wayland support is already designed in; AppImage is simpler but unmanaged and unsandboxed [25][26][29][37] |
| **Dedicated multi-display cabinet** | **Native package on a mutable X11 distro session** (or a purpose-built appliance image/profile) with host udev rules, display-layout script, autologin, and autostart unit | Flatpak engine + documented host helper/config (less turnkey); Batocera-style appliance image as reference | VPX relies on absolute window coordinates across playfield/backglass/DMD outputs; Wayland does not let clients position themselves, and KDE's "Force screen" rule is broken on Wayland; `gamescope` is single-output; cabinet also needs udev/uaccess, audio, auto-start, and recovery [72][92][87][88][89][79] |
| **Docker / containers** | **Build/CI and optional power-user runtime**, not core delivery | Distrobox (preinstalled on SteamOS 3.5+) is the better container wrapper for a desktop app; Podman rootless preferred over rootful Docker | Docker adds a root daemon/security surface and still requires GUI sockets, GPU devices, audio sockets, udev/input plumbing, and host display configuration; SteamOS does not ship Docker and is immutable; Distrobox is designed for host-integrated GUI apps [41][42][46][49] |

**Bottom line:** Use **Flatpak as the primary desktop + Steam Deck artifact**, a **native cabinet profile** (not Flatpak-only, not Docker-only) for multi-display pincabs, and **AppImage + distro packages as fallbacks**. **Docker should be optional, not core** — very useful for CI/reproducible builds and headless tests, but a poor primary runtime for a low-latency, multi-window, USB-heavy desktop/cabinet application.

### 1.3 Should the bundle run native Linux VPX or Windows VPX under Wine/Proton?

**Native Linux VPX (BGFX) should be the primary runtime.** VPX has official Linux standalone builds with libPinMAME bundled/available, multithreaded rendering, low-latency Frame Pacing, VRR support, a built-in frontend, and a growing cross-platform plugin ecosystem [62][63][64][67][71][77]. Wine/Proton is still useful as an **isolated compatibility fallback** for Windows-only tables/frontends/tools, but wrapping the whole bundle in Proton/Wine imports multi-monitor placement bugs, VBScript/COM/.NET compatibility risk, and extra maintenance without a clear performance win [60][61][75][86].

### 1.4 Recommended release architecture (summary)

**[Inference]** Build one shared native payload (VPX BGFX + libPinMAME + bundled plugins/scripts + our frontend/manager + licensed themes/assets), then ship thin adapters:

1. **Flatpak** — primary desktop/Deck channel; permissions scoped to `dri`, `input`, `usb`, `fallback-x11`/`wayland`, `pulseaudio`, `ipc`, and user-selected table directories; no `host`/`device=all` by default.
2. **Cabinet native package + host setup** — `.deb`/`.rpm` (or an appliance image) with a first-run host setup script for udev rules, X11 display layout, user service, and logs; target an X11 session.
3. **AppImage** — single-file offline/test artifact, with update information embedded if you want AppImageUpdate; never bundle GPU drivers.
4. **Optional Distrobox recipe** — documented container definition for SteamOS Desktop Mode power users; not required for the default Flatpak path.
5. **Steam depot** — optional later once licensing/Steamworks review is complete; not required to run on Deck because non-Steam shortcuts work.

---

## 2. Comparison matrix

Ratings below are our assessment **[Inference]**, grounded in the cited constraints. Legend: ✅ strong, ◐ workable/conditional, ❌ poor fit.

### 2.1 Packaging / delivery options

| Option | Steam Deck / SteamOS | Linux desktop | Cabinet | Ease of install | GPU / audio / USB / multi-display | Effort | Maintainability |
|---|---|---|---|---|---|---|---|
| **Flatpak (Flathub or self-hosted repo)** | ✅ Official recommended path; Discover/Flathub preconfigured; survives OS updates; add non-Steam shortcut for Gaming Mode [5][22] | ✅ Distro-agnostic; sandboxed; delta updates; desktop integration [25][26] | ◐ Engine runs, but cannot ship udev rules/systemd units; multi-display setup must be host-side; Wayland placement limitations remain [25][72] | ✅ One-click in Discover / `flatpak install`; offline needs bundles or `create-usb` [22][27][28] | ◐ GPU (`dri`), audio (`pulseaudio` socket), input (`input` since Flatpak 1.15.6), raw USB (`usb` since 1.15.11 / USB portal); multi-output geometry and compositor config are host-controlled [26][34] | Medium (manifest, SDK/runtime updates, permission review) | ✅ Shared runtime, delta updates, easy rollback/update, reproducible build manifests; Flathub review overhead; Flathub rejects Wine-wrapper submissions unless official upstream [30][32][33] |
| **Flatpak single-file bundle / USB sideload** | ◐ Works in Desktop Mode; no Discover listing; dependencies missing from single-file bundle [27] | ◐ Good for offline delivery on USB; requires GPG/collection-ID/remotes for `create-usb` [28] | ◐ Same sandbox limits as Flatpak | ◐ Manual `flatpak install file.flatpak`; USB flow less obvious | Same as Flatpak | Low–medium | ◐ Manual updates; best as an offline mirror, not primary channel |
| **AppImage** | ◐ Runs from `$HOME`/external disk in Desktop Mode; add as non-Steam game; needs FUSE or extract-and-run fallback [39][22] | ✅ Download + chmod + run on most distros; no root; ideal for offline USB | ◐ Runs, but still needs host udev/display setup and X11; unsandboxed | ✅ Very easy for technical users; desktop integration not automatic without AppImageLauncher/appimaged [38] | ◐ Direct host GPU/audio/input access (good compatibility); does not bundle GPU drivers; multi-monitor relies on host/X11 as with native; no sandbox at all [37][38] | Low–medium | ◐ No built-in repo/updates unless AppImageUpdate info embedded; single-file verification/reproducibility is manual [40] |
| **Native distro package (`.deb` / `.rpm` / Arch / AUR)** | ❌ pacman/system packages wiped on OS update; not the supported SteamOS style [5][9][22] | ✅ Fully integrated (udev, systemd, menus, dependencies); `.deb` is common for Linux pinball frontends [83] | ✅ Best fit for a dedicated cabinet appliance; can install udev rules, services, X11 session files, display scripts | ◐ Per-distro repos; dependency conflicts; Ubuntu/Fedora/Arch separate builds | ✅ Native GPU/audio/input; can own udev rules, xrandr/kscreen setup, systemd services; no sandbox unless hardened | High (multiple distros; AUR is community-maintained) | ◐ More packaging work; strong integration and debuggability; AUR package exists for VPX [85] |
| **Nix (flake / nixpkgs)** | ◐ SteamOS 3.5+ provides persistent `/nix` offload; official installer lists Steam Deck as stable, but SteamOS upgrades/installer quirks are reported [20][53][54] | ✅ Reproducible, atomic generations/rollback; excellent for NixOS users | ◐ Can pin everything, but compositor/udev/hardware integration still needs NixOS modules or host config | ❌ Not consumer-friendly for Steam Deck/desktop pinball users; requires Nix knowledge | ✅ Native GPU/audio/input; declarative udev/systemd/display config possible on NixOS | High | ✅ Excellent reproducibility/rollback for maintainers; small audience for primary delivery |
| **Distrobox (Podman/Docker) + launcher** | ✅ Preinstalled on SteamOS 3.5+ (may be outdated); containers live in home and survive OS updates; export `.desktop` into host [20][42][44] | ✅ Good on immutable desktops; shares HOME, Wayland/X11, audio, USB, `/dev`, udev DB, D-Bus [41] | ◐ Containers share host kernel and hardware; still need host udev/display/X11; not a sandbox | ◐ Terminal one-time setup; `distrobox-export`; Xwayland/xhost quirk on Steam Deck [44] | ✅ Host GPU via Mesa; NVIDIA via `--nvidia` or toolkit; audio/display/USB tightly integrated [43] | Medium | ◐ Container can break across SteamOS upgrades; recreate via manifest (`distrobox-assemble`); versions in SteamOS lag [44][45] |
| **Docker / Podman Compose runtime** | ❌ Docker daemon not preinstalled/root-dependent; immutable OS; Podman/Distrobox is the supported-ish route [5][42][46] | ◐ Workable for developers/appliance profiles, but lots of host plumbing; rootless Podman preferred [47][52] | ◐ Works for a fixed-profile kiosk if display/udev/USB/audio are carefully pinned; host setup still required | ❌ Requires Docker/Podman knowledge, UID/group/socket setup, compose file editing | ◐ GPU via `/dev/dri` (+ NVIDIA Toolkit); X11/Wayland socket bind mounts; PipeWire/Pulse sockets; `/dev/input` + cgroup rules; multi-monitor config is host-side [48][49][50][51] | High | ◐ Image tag pinning/rollback easy; host integration/security and regression surface high; not for mainstream users |
| **Steam native Linux app (Steamworks depot)** | ✅ Steam handles install/update/launch; Steam Input works natively; can earn Deck/SteamOS ratings [9][10][12] | ✅ Huge reach; Linux depot works on Steam Linux clients; Steam Play runtime helps | ◐ Cabinet still needs host config/non-Steam-like setup? Steam launches app normally, but udev/display config still host-side; Steam client overhead | ✅ Familiar to Steam users; requires Steam client/login; $100 Steam Direct fee; review/waiting periods [14][15] | ✅ Steam Input native API/glyphs; Vulkan recommended; Proton available if needed [11][12][13] | Medium–high (Steamworks onboarding, store/build review, ratings, licensing audit) | ✅ Updates/rollback/branches/telemetry-free app possible; Valve content/licensing rules apply; legacy non-commercial license portions block commercial sale without audit/remediation [69][78] |
| **Windows build via Wine/Proton bundle** | ◐ Steam can run Windows builds through Proton automatically; outside Steam needs UMU/Wine setup [55][56] | ◐ Lutris/UMU/Bottles make it workable; dependency on Wine/Proton versions | ❌ Multi-monitor/window placement and COM/.NET/DOF/B2S legacy stack add fragility; native plugins now exist [60][73][74] | ◐ Installer complexity; prefixes; winetricks; no clear single artifact | ◐ DXVK/VKD3D give good GPU compatibility but add translation; our container/audio plumbing adds more layers [58][59] | High | ❌ Chasing Wine/Proton + Windows tooling regressions; better as an isolated compatibility profile for legacy tables/frontends |

### 2.2 Runtime and display stack choices

| Dimension | Better fit | Weaker fit / caveat |
|---|---|---|
| **Graphics API** | **Vulkan via BGFX** (default VPX flavor; also supports OpenGL/GLES) [62][63] | Legacy OpenGL flavor is deprecated; HDR is currently only documented for BGFX D3D11/12 on Windows, not Linux [63] |
| **Display server for desktop** | **Wayland** (modern, VRR/HDR/per-monitor scaling improvements in SteamOS 3.8+ [3]); XWayland for X11-only apps | Multi-window pinball cabinet placement is **not** reliable on Wayland; use X11 session for multi-display cabinets [72][92] |
| **Display server for multi-display cabinet** | **X11** (absolute window positions via XRandR geometry; VPX configured with WxH/X/Y) [72][79] | Wayland compositors disallow client-controlled positioning; KDE Force Screen rule broken; workaround via window rules/offsets is fragile [72][92][81] |
| **Gamescope** | Single-display Deck Gaming Mode / single-screen kiosk; resolution spoofing, HDR/VRR, low-latency direct scanout [87] | Single output limitation; nested multi-monitor unsupported; private Xwayland sandbox means separate backglass/DMD windows are not visible on other host outputs [87][88][89] |
| **GameMode** | Optional desktop wrapper for CPU governor/priority/screensaver; `gamemoderun` [91] | Not a compositor; SteamOS Gaming Mode already applies platform perf settings; SteamOS 3.9.8 fixed an LD_PRELOAD/gamescope interaction, so pin/test combinations [1][2] |
| **GPU vendors** | **AMD/Intel Mesa** are the best-supported Linux + gamescope + SteamOS path [87][7]; **NVIDIA** works with proprietary/open drivers but needs newer drivers, `nvidia-drm.modeset=1` for gamescope, NVIDIA Container Toolkit in containers, and has more Wayland/HDR rough edges [87][50][51] | SteamOS PC install is AMD-only today [7][16]; NVIDIA cabinets should target a mainstream distro + X11 or validated Wayland setup |
| **Audio** | **PipeWire** with PulseAudio/ALSA compatibility; low-latency quantum tuned per device [93][94] | ALSA direct gives minimal path but exclusive device access complicates mixing/system sounds; container audio needs socket mounts; latency is device/config-dependent and was not measured here |
| **Input / cabinet I/O** | Standard HID joysticks via evdev/uaccess; VPX supports Open Pinball Device HID and DOF/LedWiz etc. plugins [68][73][74][80] | Raw HID (`/dev/hidraw*`) often needs explicit udev uaccess rule; systemd 258 requires `ACTION!="remove"` rules; Flatpak/containers must expose device nodes; Linux OPD cannot read signature string and supports one OPD unit [68][96][98][99] |
| **HDR / VRR** | VRR supported by VPX BGFX; SteamOS 3.7+ VRR frame limiting, 3.8+ external HDR/VRR improvements [62][4][3] | VPX HDR rendering not available on Linux build per current docs; gamescope/KWin HDR is compositor-side and does not make SDR VPX HDR [63] |

---

## 3. Platform-specific constraints and concrete patterns

### 3.1 SteamOS / Steam Deck (2025–2026)

#### 3.1.1 Read-only root, A/B updates, and what persists

SteamOS 3 is an immutable, A/B image-based Arch Linux derivative: OS updates replace the root image, and any packages installed to the root filesystem (e.g. `pacman -S`) can be wiped by the next SteamOS update [5][9][19]. Valve explicitly recommends installing additional applications via **Flatpak** and says anything installed outside Flatpak may be wiped [5][9].

Practical consequences for an installer:

- **Rootfs is read-only by default.** `sudo steamos-readonly disable` makes `/` writable, and `steamos-readonly enable` restores protection; this is for developers/power users, not a supported app installation mechanism [5][23]. Developer Mode does **not** itself turn off the read-only root [9]. A `sudo` password is unset by default; users must run `passwd` first [5].
- **Pacman keyring/state is not guaranteed.** Community guides show `pacman-key --init`, `pacman-key --populate`, and `pacman -Sy` being needed after unlocking read-only, and state that installed packages are removed on OS updates [23]. Treat `pacman`/`-Syu` on SteamOS as unsupported for product installers **[Inference]**; use Flatpak/Distrobox or document a manual, reversible dev-mode step.
- **`/home` persists** across SteamOS updates; Flatpak apps/data live on the writable portion and survive OS updates [5][22]. Distrobox/Podman containers and Nix's `/nix` store live on persistent storage (Nix `/nix` is an offload since SteamOS 3.5) [20][23][44]. Community checks report `/var/lib/flatpak` and `/var/lib/docker` are offloaded to `/home` while `/var` itself is per-slot; verify on the target SteamOS build before relying on specific paths [109].
- **`/etc` is a writable overlay, but only an allowlist is kept across updates.** SteamOS 3.6+ introduced a keep-list for `/etc` modifications (Igalia explains the mechanism and `/etc/atomic-update.conf.d` escape hatch) [19]. Community checks report udev rules under `/etc/udev/rules.d` are **not** kept by default and require adding exact paths to `/etc/atomic-update.conf.d/*.conf` [23][109]. This matters for custom cabinet controller udev rules.
- **`/etc` keep-list caveat:** the keep-list can be extended via `/etc/atomic-update.conf.d/*.conf`, but the file must list specific paths (and systemd enable symlinks), not whole directories, and raw `/etc` edits are otherwise backed up/discarded on update [19][23][109]. Do not rely on raw `/etc` or `/usr` edits for app setup; installers should be idempotent and user-level where possible.
- **Rollback:** SteamOS recovery provides "Rollback to previous OS" / "Previous B" while retaining user data, plus repair/re-image options [6]. This is OS-level rollback, not app-level rollback; app artifacts still need their own versioning.

**Recommended SteamOS deployment style:** Flatpak (or a self-contained binary in `/home`) + no root changes. If you need extra OS packages, use Distrobox (preinstalled on SteamOS 3.5+ with Podman) rather than unlocking the root [20][42]. If you need a udev rule, document it as a manual host step with the keep-list snippet; don't make it silently required for launch.

#### 3.1.2 Desktop Mode vs Gaming Mode

- **Desktop Mode** is KDE Plasma; in SteamOS 3.8+ it uses **Wayland by default**, while X11 can still be selected via Steam developer settings or `steamosctl` [3]. Community guides show `steamos-session-select plasma-wayland-persistent` or `plasma-x11-persistent` to boot directly to Desktop Mode; verify on current 3.9.x because Valve renamed many `steamos-*` tools to `holo-*` (with aliases) in 3.9 [1][21].
- **Discover** installs Flatpaks from Flathub by default [5][22]. Updates are applied in Desktop Mode/Discover or via CLI (`flatpak update`); they are not applied automatically while in Gaming Mode [22].
- **Adding a Desktop app to Gaming Mode:** add it as a non-Steam game in Desktop Mode (Flatpak exports appear in `/var/lib/flatpak/exports/bin/`). Steam then launches it from Gaming Mode [5][22].
- **Steam Input:** In Gaming Mode, Steam Input is active and non-Steam games launched through Steam can use Steam Input controller configurations; native Steam Input API support and glyphs apply to Steamworks titles, while non-Steam games generally use legacy mappings [12][24]. For cabinet controls, do not depend on Steam Input: bind directly to evdev/SDL/joystick and keep Steam Input optional.
- **Gamepad-first UX:** Steam Deck Verified criteria require full controller support in the default config, controller-appropriate glyphs, on-screen keyboard for text input, no warnings, controller-navigable launchers, and 30 fps at 800p by default (plus readable text ≥9 px at 1280×800) [10][18]. Even if you do not seek a badge, this is a good UX checklist for Deck.

#### 3.1.3 Displays/docks, HDR, gamescope, suspend/resume

- **Gaming Mode is single-display.** Valve's docking FAQ states the Deck's internal screen is disabled when an external display is connected in Gaming Mode, and "the only way to enable both/multiple displays is by rebooting into Desktop mode" [8]. Multi-monitor selection in Gaming Mode is still an open feature request as of late 2026 [100]. **A multi-display pincab is not a Gaming Mode workload on Steam Deck.**
- **Desktop Mode supports multi-display** through KDE display settings, and SteamOS 3.8+ brought external HDR displays, per-display scaling, and VRR support in Desktop Mode; 3.9 fixed multi-monitor audio hotplug issues [3][1].
- **gamescope is the Gaming Mode compositor and is single-output**: open issues request multi-monitor DRM-master and multiple nested monitors [88][89]. gamescope is excellent for a single-screen Deck/kiosk but is not a multi-display cabinet compositor [87]. Also note that installing a separate gamescope Flatpak on Steam Deck has previously crashed HDR/non-Steam games due to version mismatch [90]. Rely on SteamOS's system gamescope, don't bundle another one.
- **HDR:** SteamOS OLED/external-display HDR is a compositor/platform feature; VPX's own HDR rendering is currently documented only for the Windows BGFX D3D11/12 path, so a Linux VPX build should be treated as SDR [63].
- **Suspend/resume:** SteamOS supports Gaming Mode suspend; however, issue reports through 2025–2026 document input loss after resume, Steam Input failures after dock/undock/sleep cycles, and external display blanking on wake/boot [101][102][103]. SteamOS 3.9 fixed some RDNA1/2 suspend-resume issues and multi-monitor audio hotplug issues [1]. **[Inference]** Cabinets should prefer controlled shutdown/boot over suspend/resume, and Deck apps should test suspend/resume explicitly.
- **Steam Input / external controllers:** some controllers are accessed through `/dev/hidraw*` with `uaccess` rules supplied by Valve's `steam-devices` package [17]; custom cabinet controllers or raw HID devices may not have a matching rule [96][97]. Steam Deck's own controller works through Steam Input in Gaming Mode; direct evdev access in Desktop Mode or a non-Steam shortcut needs testing.

#### 3.1.4 SteamOS beyond Steam Deck

- SteamOS 3.8+ officially added a **PC installation image** and support for more AMD hardware, but Valve's support matrix lists only Steam Deck, Steam Machine, Steam Frame, and Legion Go S as "Powered by SteamOS"; other AMD PCs/handhelds are beta, and only AMD GPUs are supported [7][16]. Valve warns support may be limited on non-official hardware [7].
- The install image is shared across Deck/Machine/PC and wipes the target device; writing it requires a USB key and may require disabling Secure Boot on non-Valve hardware [7]. For a dedicated AMD cabinet, SteamOS PC is a possible appliance base, but it inherits SteamOS's immutable-root and Wayland-default constraints; a mainstream mutable distro with an X11 session is lower-risk for a multi-display pincab **[Inference]**.

### 3.2 Multi-display / cabinet constraints (the hard part)

#### 3.2.1 How VPX expects multi-display to work

VPX's Linux standalone build renders the playfield and optional ancillary outputs (Backglass, ScoreView, DMD/topper) as native windows or embedded outputs; configuration lives in `VPinballX.ini` with per-table override files and explicit `X/Y/Width/Height`/display selectors for outputs [64][66][76]. The 10.9 frontend can also broadcast table media to cabinet displays [64]. Older docs/community guides show the same pattern: absolute window coordinates derived from output geometry, set in the INI or generated by a frontend [66][79][81].

Consequences:

- Window positioning is a **core feature**, not cosmetic. VPX's own issue tracker confirms that on Wayland the display selector "can't take effect and snaps back" because clients cannot position their windows; on X11 and Windows it works normally [72].
- KDE's "Force screen" window rule is also broken on Wayland, and VPX users report needing per-window KWin rules with explicit **Position** offsets; that is a fragile workaround, not a shipping default [72][92][81].
- `gamescope` cannot solve this: it exposes a single virtual output and runs clients in its own private Xwayland sandbox; separate backglass/DMD windows do not appear on other physical monitors [87][88][89].
- **X11 remains the reliable multi-window cabinet display stack.** On X11, a session script can set geometry with `xrandr` — a community Batocera pincab guide uses `xrandr --output ... --right-of ...` in `/userdata/system/custom.sh` and writes coordinates into `VPinballX.ini` [111]. On KDE Wayland, output layout can be configured with KDE display tools (e.g. `kscreen-doctor`), but window placement still depends on compositor rules [92].
- Steam Deck Gaming Mode does not support multi-display; Desktop Mode does, but Wayland window-placement limits still apply, so X11 session selection (available in Desktop Mode) is the safer pincab choice on SteamOS [3][8][72].

#### 3.2.2 Recommended cabinet pattern

**[Inference]** For a multi-display cabinet, package a **native cabinet profile**:

1. **OS/session:** Mutable distro (e.g. Debian/Ubuntu LTS, Fedora, Arch) with a dedicated user, autologin, and an **X11 session** (openbox/KDE X11/etc.) — or a purpose-built appliance image that already manages X11/display layout (Batocera-style) [79][80].
2. **Display layout:** At session start, set outputs/resolutions/rotation/mapping (playfield, backglass, DMD/topper) with `xrandr` or compositor-specific config; generate or write VPX output coordinates into `VPinballX.ini` (or pass `-Ini`/`-PrefPath`) [65][66][111].
3. **Input:** Install udev rules with `TAG+="uaccess"` (or appropriate group) for any controller/board not covered by standard joystick rules; use `ACTION!="remove"` for systemd 258 compatibility [95][96][98][17]. Test Pinscape/Open Pinball Device, LedWiz/DOF boards, and raw HID devices; remember Linux OPD cannot read its signature string and supports one OPD unit [68].
4. **Audio:** Run PipeWire with Pulse/ALSA compat; route playfield/backglass/callout audio intentionally; set PipeWire quantum/rate per hardware if needed; verify no xruns under load [93][94].
5. **Auto-start/kiosk:** A user systemd service or autostart entry launches the frontend + VPX after the X11 display script completes. Avoid gamescope as the session compositor for multi-display. Disable screen blanking/lock/suspend for the kiosk user. Provide a safe shutdown hook (button/power management) rather than simply cutting power.
6. **Recovery/updates:** Keep table data/config in a stable user directory; version the payload; keep an offline installer; provide logs. Use a read-only root/atomic image (Batocera style) or package snapshots if you want rollback.

Important config locations to respect when packaging: VPX config is under `~/.local/share/VPinballX` on Linux (per-version subfolders starting 10.9), with `-PrefPath`, `-Ini`, and `-TableIni` overrides available [65][66]. Legacy `~/.vpinball` and legacy table-folder layouts are still accepted by some builds but discouraged [66][81]. Tables should be stored one folder per table with `pinmame/roms`, `directb2s`, `pupvideos`, `altsound`, `serum`, `music`, `medias`, etc. [66].

### 3.3 Graphics, audio, input, and hardware constraints

- **OpenGL vs Vulkan:** BGFX is the default/recommended VPX flavor and supports Vulkan, OpenGL/OpenGL ES, Metal, DX11/12, etc.; GL and DX9 flavors are deprecated [62][63]. Vulkan is also Valve's recommended primary API for Steam Deck/Steam Machine compatibility and battery/performance [11]. Gamescope itself uses a Vulkan compositor and works best on Mesa AMD/Intel (NVIDIA requires 515.43.04+ and `nvidia-drm.modeset=1`) [87].
- **X11 vs Wayland vs XWayland:** Wayland is the modern desktop default (including SteamOS Desktop Mode 3.8+), and is good for single-window games, VRR, HDR compositor support, and security isolation [3]. For VPX multi-window cabinet output, X11/XWayland is needed for client-positioned windows; however pure Wayland SDL sessions fail placement, and XWayland behavior depends on compositor/backend. **[Inference]** Prefer a real X11 session for cabinets; test XWayland if you must stay in Plasma Wayland, and pin SDL/compositor versions.
- **HDR/VRR:** VPX BGFX has VRR support and low-latency frame pacing, with SteamOS 3.7+/3.9 fixing VRR frame limiter issues [62][4][1]. HDR rendering in VPX is currently D3D11/12-only per docs; Linux HDR remains a compositor feature (gamescope/KWin) and should not be promised for the Linux player [63].
- **NVIDIA/AMD/Intel:** AMD and Intel open-source Mesa are the lowest-friction path, especially on SteamOS and gamescope; NVIDIA works on desktop distros but adds driver/EGL/Vulkan/container complexity, and SteamOS PC support is AMD-only [7][87]. AppImage/Flatpak should never bundle GPU drivers; use host drivers.
- **Audio latency:** PipeWire provides PulseAudio/ALSA compatibility and low-latency routing; quantum/latency is adjustable via config and stream properties (e.g. Pulse compatibility defaults show `pulse.min.req = 256/48000` ≈ 5.3 ms minimum, with CPU/latency trade-offs) [93][94]. ALSA direct is an option but is exclusive per card without a sound server; for a cabinet, route through PipeWire and measure xruns/latency on the actual hardware. VPX's documented latency focus is primarily input/physics/visual latency, with input polled below 1 ms and BGFX multithreading decoupling rendering from gameplay [67].
- **USB/input permissions:** Linux input devices use udev; `uaccess` gives the active seat's user a dynamic ACL, which is why ordinary gamepads work without adding users to `input` [95][96]. Not all HID devices get this (hidraw generally does not), and systemd 258 changed uaccess handling so rules should use `ACTION!="remove"` [96][98][99]. Valve's steam-devices rules cover Valve and many common controllers [17]. In Flatpak, use `--device=input` for `/dev/input` (gamepads) and `--device=usb`/USB portal for raw USB; `--device=all` is a broad hammer [26][34]. In containers, expose `/dev/input` (and `/dev/hidraw*` if needed), add `/run/udev:ro` for enumeration, and add cgroup device rules for hotplug [49].
- **Cabinet auto-start/kiosk & power:** X11 session autostart/user systemd units, autologin, screen blanking/suspend disabled for the kiosk user, and explicit shutdown scripts are the reliable pattern. On SteamOS, don't edit root files; Flatpak + non-Steam shortcut works for Deck-style Gaming Mode, and persistent Desktop Mode boot is possible via `steamos-session-select` [21]. On a custom appliance image, Batocera's `/userdata` layout with startup hooks is a proven reference for VPX pincab multi-screen [79][111].

### 3.4 Wine/Proton viability: Windows binaries vs native Linux

**What works / what doesn't**

- **Native Linux VPX is mature enough to be the default:** official Linux x64 builds, bundled/available libPinMAME, BGFX/Vulkan, multithreaded low-latency engine, and cross-platform plugins (PinMAME, B2S, DOF, PUP, Serum/VNI, DMD) are present in 10.8.1+/10.9 builds [62][63][71][73][74][77][80]. The 10.9 frontend and FileLayout reduce the need for Windows frontends/tools for core browsing/launching [64][66].
- **Legacy Windows stack is still a source of gaps:** older B2S/DOF setups used Windows COM (`VPinMAME.dll`, `B2S.Server`, DirectOutput `.msi` plugins) [74][86]; some tables still need script patches or specific layouts [75][81]. The new plugin model is explicitly work-in-progress, and there are recent Linux DOF/B2S/PUP bugs and workarounds (e.g. disabling B2S Legacy to get DOF working in a June 2026 report, later fixed) [73][74].
- **Wine VBScript engine:** VPX standalone uses `libwinevbs`; Wine's VBScript implementation has been actively fixed, and standalone tables/scripts now work better, but Windows VPX under Wine has historically had controller.vbs issues [75].
- **Windows-only frontends/add-ons:** PinballX's classic product is a Windows frontend [110]; its new **PinballX Cross Platform** beta (Sep–Nov 2026) targets Linux/macOS/Android and added multi-display support, with the author asking for Linux testers [84]. Legacy Windows-oriented frontends and DOF/PUP tooling remain risky under Wine; native VPinFE, PinballUX, and Batocera cover Linux frontend needs [79][82][83]. **[Inference]** Budget for table-level compatibility testing; don't assume every Windows table/add-on works identically via native plugins or Wine.
- **Running Proton outside Steam:** Proton is "a tool for use with the Steam client" and most users should use Steam's Proton [55]. For non-Steam use, **umu-launcher** (`umu-run`) repackages Valve's Steam Linux Runtime + Proton so it can run outside Steam without Steam installed [56]. Lutris/Heroic/Bottles use similar mechanisms. Expect to manage Wine prefixes (`WINEPREFIX`), Proton versions, DXVK/VKD3D, and per-app fixes [55][56][58][59].
- **DXVK/VKD3D-Proton:** DXVK translates D3D8/9/10/11 to Vulkan (requires Wine 10+ to build; runtime needs a recent Vulkan driver) [58]; vkd3d-proton implements D3D12 on Vulkan with strict Vulkan 1.3/descriptor-indexing/driver requirements [59]. Proton enables these by default; `PROTON_USE_WINED3D=1` falls back to OpenGL wined3d [55].
- **Wine 11 / Wayland:** Wine 11.0 stable arrived in January 2026 with continued Wayland driver work (EGL default on X11; Wayland driver remains experimental in the 11.x cycle) [57]. Proton/adjacent builds still show multi-monitor bugs (wrong monitor, resolution limited by another display) when native Wayland is enabled; X11/XWayland is the fallback [60][61]. Wine/Proton can move windows under X11, but Wayland compositor restrictions still apply to native Wayland clients.
- **Performance/input latency:** Native VPX BGFX is explicitly designed for multithreaded rendering and low/stable input latency; Wine/Proton adds translation and a Windows compatibility layer, and frame pacing/VRR behavior depends on the Proton/DXVK/driver stack [62][67][58]. We did not find a trustworthy controlled benchmark for pinball under Wine vs native on the same hardware; **[Inference]** treat Wine as a compatibility fallback, measure latency/frame pacing on the cabinet, and prefer native for the primary playfield path.

**Recommendation:** Ship native Linux VPX. Offer an optional, clearly labeled "Windows compatibility" profile only if specific user-requested tables/frontends require it; use UMU/Proton (or Wine) with a pinned prefix/version, isolated from the native install, and document logs (`PROTON_LOG=1`, `UMU_LOG=1`) [55][56].

### 3.5 Concrete packaging patterns

#### Pattern A — Flatpak + host-side helper/config (preferred desktop + Steam Deck)

**[Inference]** Flatpak is the cleanest default because it is Valve's recommended app path on SteamOS, works across distros, sandboxes by default, and supports delta updates [5][25][26].

Manifest sketch (illustrative, not a complete manifest):

```yaml
finish-args:
  - --share=ipc                 # X11 shared-memory performance [26]
  - --socket=wayland
  - --socket=fallback-x11       # use X11 when Wayland unavailable / for cabinet X11 [26]
  - --socket=pulseaudio         # audio (PulseAudio/PipeWire-Pulse) [26]
  - --device=dri                # OpenGL/Vulkan GPU [26]
  - --device=input              # /dev/input gamepads (Flatpak >= 1.15.6) [26]
  # - --device=usb              # only if raw USB needed (Flatpak >= 1.15.11) [26]
  - --filesystem=xdg-data/VPinballX:create   # persistent user data if not using default XDG dirs
  # Table directories: prefer portal/file chooser, or explicit user-selected paths
  # - --filesystem=/path/to/tables:ro
```

- **Do not request `--filesystem=host`, `--device=all`, or `--talk-name=org.freedesktop.Flatpak` by default.** Flatpak docs explicitly warn these broaden access substantially; Flathub reviews/minimizes static permissions and the linter flags `flatpak-spawn` access [26][32][33].
- **USB portal vs `--device=usb`:** `--device=usb` grants access to all `/dev/bus/usb`; the USB portal allows user-consented per-device access but requires the app to use the portal API and the host portal to support it [26][34]. For pinball controllers that are standard HID/gamepads, `--device=input` + libudev/SDL is usually enough; raw USB output controllers need `usb`/portal and host udev permissions.
- **What Flatpak cannot do:** no SUID/sudo/pkexec, no host `/proc`, no kernel modules/drivers, no exporting udev rules or systemd services from the sandbox; newer device permissions are ignored on old Flatpak versions [25][26]. So a Flatpak cannot install a custom cabinet udev rule or a host autostart service by itself.
- **"Flatpak + host helper" pattern:** Either (a) ship a small host-side setup script/package (udev rule, X11 layout script, optional user systemd unit) that the user runs once, or (b) invoke a narrowly scoped host helper through `flatpak-spawn --host` with `--talk-name=org.freedesktop.Flatpak`. Option (b) is a **sandbox hole** (effectively host command execution) and Flathub treats it as a warning/exception requiring justification; don't use it for ordinary GUI operation [31][33]. Prefer (a) plus in-app guidance, especially for a cabinet.
- **Host helper for display layout:** In X11, the app could in theory change monitors via XRandR if it bundles tools and has X11 access, but that relies on X11 auth and is not available under Wayland. For multi-monitor cabinets, ship a host-side X11 display script/systemd unit (using `xrandr` or compositor-specific tooling) rather than granting the Flatpak broad host access [111][92].
- **Sandbox holes to disclose if used:**

| Permission | What it exposes | Notes |
|---|---|---|
| `--filesystem=host` | Most of host filesystem | Avoid; use explicit paths or portals [26] |
| `--filesystem=home` | Entire home dir | Broad; prefer XDG dirs/portals [26] |
| `--device=all` | All devices except `/dev/shm` | Broad hammer; prefer `dri`/`input`/`usb` [26] |
| `--device=usb` | All raw USB devices | Use portal for narrower per-device access [26][34] |
| `--talk-name=org.freedesktop.Flatpak` | Run commands on host via `flatpak-spawn --host` | Undermines sandbox; Flathub linter warning/exception [31][33] |
| `--socket=system-bus` / `session-bus` | Entire D-Bus | Security risk; avoid [26] |
| `--socket=x11` | Host X11 server | X11 has no client isolation (keylogging/input); `fallback-x11` preferred when Wayland supported [26] |
| `--share=network` | Network; also reaches abstract Unix sockets on host | Needed only for network features (e.g. WiFi DMD, remote management); note abstract socket caveat [26] |

- **Offline/Flatpak distribution:** single-file bundles (`flatpak build-bundle`) are convenient but do not include dependencies/AppStream; use `flatpak create-usb` with GPG/collection IDs and configured remotes for offline USB distribution [27][28]. A self-hosted OSTree repo is better for updates.
- **Flathub caveats:** Flathub does not accept a third-party Wine/translation-layer submission unless upstream itself submits and maintains it [32]; static permissions are reviewed; runtime branches (Freedesktop/GNOME/KDE) have EOL policies [30][32]. If you self-host, you own signing/updates but avoid Flathub policy constraints.

#### Pattern B — Distrobox + pinned image + launcher script (SteamOS Desktop Mode / immutable desktops)

- Distrobox is **preinstalled on SteamOS 3.5+** with Podman, and containers are stored under the user's home so they survive OS updates; the preinstalled versions can be stale, so installing a newer static Distrobox/Podman in `~/.local` is a documented option [20][42][44].
- Distrobox shares `$HOME`, X11/Wayland sockets, audio, removable USB devices, `/dev`, udev database, D-Bus, and networking; it is **not a security sandbox** — it is a tightly integrated mutable userland [41].
- GPU: Mesa/DRI support for Intel/AMD is built into container images; NVIDIA needs `--nvidia` or NVIDIA Container Toolkit [43]. On Steam Deck, add `xhost +si:localuser:$USER` to `~/.distroboxrc` for Xwayland GUI support and export the app with `distrobox-export --app ...` [44][82].
- Updates/breakage: `distrobox-upgrade` updates packages; if a SteamOS update breaks the container or Podman integration, recreate it from an `distrobox-assemble` definition rather than patching it [45]. This is the main reason Distrobox is a power-user fallback, not the default App Store-like delivery.
- **[Inference]** A Distrobox image is a reasonable way to ship a **cabinet-only stack** (e.g. a Fedora/Debian userland with pinned libs, Wine tools, or a specific frontend) on top of SteamOS/immutable hosts, but it still shares the host kernel, GPU drivers, display server, and input permissions; it does not solve Wayland placement or udev rules by itself.

#### Pattern C — AppImage (portable fallback / offline)

- AppImages bundle app dependencies but rely on host kernel/FUSE and host GPU drivers; build on old glibc systems to maximize compatibility [37]. Newer AppImages use a static FUSE3 runtime, but FUSE exposure varies; if FUSE is unavailable, `APPIMAGE_EXTRACT_AND_RUN=1` unpacks to a temp dir [39].
- AppImages do **not** self-integrate with the desktop by default; AppImageLauncher/appimaged are separate common tools [38]. Plan to instruct users to add the AppImage to Steam as a non-Steam game or create a `.desktop` file.
- Updates are not automatic: embed update information (zsync/range requests) and ship AppImageUpdate/appimageupdatetool if you want delta updates; otherwise provide a download link and version check [40].
- AppImages are unsandboxed and run with full user access; don't let the convenience hide that from users. **[Inference]** Use AppImage as the "no package manager needed" fallback and for testing, not as the only channel.

#### Pattern D — Native cabinet package / appliance image

- Package engine + libs in a distro-native format (`.deb`/`.rpm`) or build an image in the style of Batocera. Batocera's VPX recipe (updated Nov 2026) builds VPX with `bgfx`, `ffmpeg`, `libpinmame`, `libdmdutil`, `libdof`, `libserum`, `libvni`, `libpupdmd`, `sdl3`, `libaltsound`, `libwinevbs`, `openxr-sdk`, Vulkan headers, etc. [80].
- Batocera v40+ supports VPX pincab multi-screen with EmulationStation multi-screen config, per-table folders, DMD server/real DMD options; v39 and lower had no multi-screen support [79]. This validates the "appliance + `/userdata` + X11/display script" pattern for cabinets [79].
- Keep cabinet config/scripts in a persistent data directory and make updates atomic (image slot or package snapshots). Provide an offline install path and a rollback method.

### 3.6 Developer ergonomics, release engineering, and support matrix

#### Reproducible builds and CI

- **Pin sources and toolchains.** Build VPX/PinMAME/plugins from pinned commits/tags (e.g. 10.9.0 Beta 2 is commit `01908a0fb` with a published Linux tarball) and verify checksums of upstream release assets [71]. Build inside a pinned Flatpak SDK/runtime, container image, or Nix derivation; record an SBOM and license notices per artifact.
- **Pick one canonical build and wrap it.** Building the native payload once per release and producing Flatpak, AppImage, `.deb`/`.rpm`, and optional containers from that output avoids divergent behavior across channels [25][30][37]. Check that bundled scripts/assets carry the right notices and that source links satisfy GPL/legacy license obligations [69][78].
- **Runtime lifecycle:** Freedesktop/Flathub runtimes have a 2-year support window and EOL policies, so budget an annual runtime branch update [30][32]. Flathub's `flatpak-builder-lint` can be run locally and in CI, and Flathub validates builds and moderates permission changes [33].
- **CI checks that pay off here:** (1) manifest/package lint; (2) clean-room build of each artifact from a pinned container; (3) headless smoke test (table scan, script extraction, config generation); (4) checksum/signature verification; (5) a small hardware test matrix for audio/GPU/input/multi-display. PinMAME supports headless execution for CI/Docker-style automation [77].
- **Disk footprint:** the VPX 10.9.0 Beta 2 `linux-x64` tarball is ~109.5 MB compressed [71]; installed binary + runtime + plugins + media/themes/tables/ROMs will be larger (tables and video media dominate). Flatpak/container artifacts add a shared base runtime; measure final installed sizes per channel in CI rather than guessing. **[Inference]**

#### Update mechanism and rollback

- **Flatpak:** delta updates from a signed OSTree repo (Flathub or self-hosted) and easy install/uninstall; single-file bundles are for offline delivery, not automatic updates [25][27][28]. Keep user data in XDG paths (`~/.local/share/VPinballX`, user-selected table folders), never inside `/app`.
- **AppImage:** embed update information and use AppImageUpdate for optional zsync updates; otherwise provide checksums and a manual update path [40].
- **Native packages:** distro repo updates, or versioned offline packages; keep a copy of the previous package for rollback.
- **Steam (if used):** Steam depots/branches handle install/update/rollback; OS-level rollback is separate (SteamOS uses A/B "Previous B") [6][14][15].
- **Config/data migrations:** VPX 10.9 moved settings to per-minor-version subfolders and changed input/display/nudging defaults; preserve older settings and offer migration/backup instead of overwriting user data on upgrade [66][71].
- **OS vs app rollback:** SteamOS rollback restores the OS, not necessarily app/config state; bundle-level version pinning and data backups remain necessary [6].

#### Telemetry-free by default and privacy

- VPX's published privacy policy (currently scoped to its mobile apps) states the apps do not collect, store, transmit, or share personal information; network is used only for optional local web server, configured external DMD devices, or opened links [70]. The desktop bundle should match that stance: **no analytics, crash upload, or background network calls by default**.
- For Flatpak, do not request `--share=network` unless a feature needs it (e.g. WiFi DMD, optional remote table manager); keep table/media imports user-driven. If network is needed optionally, document why in the manifest/review [26][32].
- Make diagnostics **opt-in**: an explicit "Export logs" action that writes a local bundle (VPX log, INI redacted, `vpinball.log`, system/GPU info, Flatpak/OS version). Don't silently upload.

#### Debugging logs

- **VPX:** enable logging in preferences; logs are written as `vpinball.log` in the preferences/config area; use `-PrefPath`, `-Ini`, and `-TableIni` to isolate test runs and reproduce issues [65][66]. Batocera docs also point to `vpinball.log` in the config directory for table launch failures [79].
- **Flatpak:** run a shell in the sandbox (`flatpak run --command=sh --devel ...`), inspect running instances with `flatpak ps`, enter with `flatpak enter`, and audit session bus access with `flatpak run --log-session-bus` [29].
- **User services / OS:** `journalctl --user -u <unit>` and `systemctl --user status` for cabinet autostart units; SteamOS/OS logs for compositor/display/driver issues.
- **Wine/Proton fallback only:** `PROTON_LOG=1` (Proton logs), `UMU_LOG=1` (UMU logs), DXVK HUD/log variables (`DXVK_HUD`, `DXVK_LOG_PATH`) [55][56][58].

#### Support matrix (proposed)

**[Inference]** Define support tiers explicitly; test only what you can name.

| Tier | Configurations | Notes |
|---|---|---|
| **Tier 1 — validated** | Desktop x86_64 with AMD/Intel Mesa; Wayland single-screen or X11 multi-screen; Steam Deck LCD/OLED on SteamOS 3.9.x with Flatpak in Desktop Mode + non-Steam Gaming Mode shortcut; cabinet with X11 session, multi-display coordinates, udev rules, PipeWire audio | Primary release gates; include suspend/resume, multi-display, controller, audio, table-load tests |
| **Tier 2 — expected / best effort** | NVIDIA proprietary/open drivers on X11 (Wayland with caveats); Debian/Ubuntu/Fedora/Arch native packages; AppImage on mainstream distros; Distrobox on SteamOS Desktop Mode; SteamOS on generic AMD PC (Valve beta) | Document known issues; require user to select X11 for multi-display; NVIDIA needs recent drivers/container toolkit [87][50] |
| **Tier 3 — community / experimental** | Multi-display cabinets on Wayland via compositor window rules; SteamOS Gaming Mode multi-display (not supported by Valve today); Docker/Podman Compose runtime; full Windows VPX stack under Wine/Proton; ARM/Raspberry Pi builds (VPX upstream supports, not part of this bundle initially) | No release blocking; accept community reports; revisit as upstream/Valve support changes [8][72][77] |

### 3.7 Legal, licensing, and store rules

**This is a risk map, not legal advice.** Get counsel before paid distribution or before bundling any third-party table/art/ROM/codec assets.

#### What can be bundled (subject to license compliance)

- **Our own frontend, table manager, installer, configurator, and assets we create or license** (code under our chosen license; themes/fonts/images/music only if their licenses permit redistribution).
- **Visual Pinball X engine:** The repository license is split: since October 2025 the "vast majority" of files are **GPLv3+**, but files without an explicit license marker remain under the inherited **old MAME-like license**, and third-party libraries keep their own licenses listed in the source tree/docs [69]. The legacy license permits redistribution only under conditions including: **redistributions may not be sold nor used in a commercial product/activity**; modified redistributions must include complete source; copyright notice and disclaimer must be reproduced [69]. Therefore:
  - Shipping unmodified VPX binaries with source/offers and notices is compatible with free/community distribution if all conditions are met.
  - **Commercial sale or a commercial product requires a file-by-file audit/remediation** to confirm no legacy-licensed files remain, or separate permission.
  - Mark the project license accurately; do not label the whole binary "GPLv3-only" without audit.
- **PinMAME / libPinMAME:** Mixed **3-Clause BSD** (new contributions/files marked BSD-3-Clause) and inherited **old MAME-like license** for unmarked files; old license says PinMAME is non-profit, **selling is not allowed**, ROM images are copyrighted and must be provided by the user, and binary distribution should include source or a source link; official-distribution archives have integrity rules, and derivative works must be renamed and make source available [78]. libPinMAME is included in VPX 10.8.1+ downloads and supports Linux [77].
- **Third-party libraries/plugins:** Each has its own license (e.g. B2S, libdof, libdmdutil, libserum, libvni, libpupdmd, libaltsound, libwinevbs, SDL3, FFmpeg, bgfx, OpenXR SDK, etc. [80]); inspect and include notices/source obligations per component. GPL/BSD/legacy mixing across the stack means a real license scan is required.
- **Example/own tables and themes:** Only ship tables/backglasses/media whose authors explicitly licensed them for redistribution (e.g. original homebrew with clear license/permission). "Free download" on a forum is not the same as a redistribution license.

#### What users must supply (do not bundle)

- **PinMAME ROM images:** PinMAME's README/license state that the emulator requires original ROM images, no ROM code is included, and ROMs are copyrighted material that the user must provide; distributing PinMAME on the same medium as illegal ROM copies is forbidden [77][78]. Not all ROMs are freely redistributable; some manufacturers have published ROMs or permissive terms, many have not [106][107][108]. Do not bundle ROMs, do not auto-download them, and be careful about linking to ROM sites.
- **Copyrighted table recreations and assets:** `.vpx` tables, `.directb2s` backglasses, PUP packs, altcolor/altsound/serum/VNI files, music, logos, and artwork generally belong to their authors and/or original pinball manufacturers. Ship only with permission/license. Document clearly that users must hold rights to any ROMs/tables they import.
- **Manufacturer EULAs:** e.g. Williams/Planetary Pinball's ROM license text restricts use to the specific pinball machines for which the software is intended, limits copies, and prohibits publishing or electronic transmission [107]; IPDB notes Gottlieb required removal of its manuals/ROMs [108]; MAME's legal FAQ notes ROM ownership/download legality is unclear and depends on jurisdiction [106]. Keep the bundle ROM-free and require users to confirm entitlement.

#### Steam distribution rules

- **Steam Direct / onboarding:** Steam primarily accepts games; non-game software is accepted only in listed categories (Animation & Modeling, Audio/Video Production, Design & Illustration, Photo Editing, Educational & Tutorials, Finance & Accounting, Player Tools, SteamVR Tools) [14][15]. Publishing requires a **$100 Steam Direct fee per product** (non-refundable; recoupable after $1,000 Adjusted Gross Revenue), bank/tax/identity verification, and compliance with the Steam Distribution Agreement, Steam Subscriber Agreement, Online Conduct, and Privacy Policy [14][15]. If the bundle is a "Player Tool" for VPX, confirm acceptance with Valve; **[Inference]** budget for the per-product fee/review even if the app is free.
- **Steam Deck / Steam Machine ratings:** Valve reviews compatibility and publishes separate ratings for Steam Deck, Steam Machine, and other SteamOS devices [10]. Requirements include default controller access, controller glyphs, on-screen keyboard, readable text/display support, no unsupported-hardware warnings, controller-navigable launchers (Valve recommends none), 30 fps at 800p/1080p defaults, and Proton middleware support [10][11][18]. Ratings are optional; running a Flatpak/native app as a **non-Steam shortcut** requires no Valve review, but also gets no store/persistence/update integration.
- **Steam Input:** For Steamworks titles, native Steam Input API/action manifests provide controller support and glyphs; non-Steam titles generally rely on legacy Steam Input mappings [12][13][24]. Do not assume native Steam Input API benefits outside an actual Steam app.
- **Licensing conflict:** Selling a bundle that includes legacy non-commercial VPX/PinMAME code is a legal risk; audit/relicense or distribute the engine under compliant terms before charging money. Steam store rules also prohibit infringing content; ROMs/copyrighted tables cannot be included [14][15][69][78].

#### Codecs and media

- VPX's frontend decodes video media through FFmpeg runtime libraries and captures media as H.264 (`f4v`) via x264, while also supporting images/animated images and audio formats like Ogg/Opus/FLAC/WAV/MP3 [64].
- **H.264/AVC is patent-encumbered:** Via LA administers an AVC/H.264 patent portfolio license covering encoders/decoders and PC/media-player software, with royalties/rules separate from copyright [104]; Fedora's documentation explains that even independent FOSS implementations of patent-encumbered codecs face patent risk, and that codecs like Ogg/FLAC are treated as patent-unencumbered [105]. The Freedesktop SDK maintainers likewise described H.264/H.265 codecs as a legal grey area and moved them out of the base runtime into `org.freedesktop.Platform.codecs-extra`, automatically installed as an extension with Freedesktop 25.08+ [35][36]. Users/administrators can mask that extension if they do not want it [35].
- **Packaging implication:** Prefer open media formats supplied by us (PNG/WebP/APNG, WebM/VP9/AV1 where tooling supports, Ogg/Vorbis/Opus/FLAC) and rely on the host/runtime's codec extension (Flatpak `codecs-extra` or distro FFmpeg) for H.264/AAC/etc. Avoid bundling extra H.264/H.265 encoder/decoder binaries without legal review; VPX capture produces H.264, so gate/document that feature accordingly. Codec patent risk is distinct from FFmpeg's LGPL/GPL copyright license.

---

## 4. Docker verdict

### 4.1 Where containers help

- **Build/CI:** Pin the entire VPX/PinMAME/frontend/SDK toolchain in a container image; build Flatpak/AppImage/deb/rpm artifacts reproducibly; run unit/script tests. Valve's own Proton build uses Docker or Podman (rootless Podman recommended) [55]. PinMAME even documents headless Linux operation for CI/Docker environments [77].
- **Headless services/tests:** Table-scanning, catalog/media tooling, and headless PinMAME checks can run with no GUI and only data volumes.
- **Optional "appliance profile":** For an expert user who wants a pinned image of the whole app on a mutable desktop, a Podman/Docker Compose definition can be a reproducible alternative; but it is not simpler than Flatpak or a native package for normal users **[Inference]**.

### 4.2 Where Docker hurts for this app

- **Host integration is the product.** A virtual pinball cabinet needs GPU/render nodes, multiple displays at fixed coordinates, audio with low latency, USB/input devices (often hotplugged), and persistent user data. Docker's defaults isolate all of these; you must punch each through with bind mounts/devices/groups/sockets [49][26].
- **SteamOS is not a Docker host out of the box:** it ships Distrobox + Podman from SteamOS 3.5+, the root filesystem is immutable, and installing Docker via `pacman` is wiped by OS updates; Docker also normally runs a root daemon and requires trusted users [5][9][42][46]. Distrobox + Podman is the purpose-built path for a mutable userland on immutable hosts [20][42].
- **Security:** A container is not a strong security boundary once you pass `/dev/dri`, `/dev/input`, `/dev/bus/usb`, the X11/Wayland/PipeWire sockets, and possibly the session bus; the Docker daemon is root, and any user who can talk to it is effectively root-equivalent [46][47]. Rootless mode reduces daemon risk but does not make host device/socket sharing a sandbox [47].
- **Multi-monitor/Wayland:** Mounting the Wayland socket lets the app draw on the host compositor but does **not** give it the ability to place separate windows on chosen outputs [72][92]. X11 socket forwarding gives full X11 access, but X11 auth/Xauthority quirks and `xhost` are common friction points, and X11 access allows reading/injecting input across X clients [26][51].
- **Performance:** A Linux container shares the host kernel and bind-mounted GPU device, so it is not a VM and raw CPU/GPU overhead is typically small; however overlay filesystems, socket hops for audio/display, NVIDIA driver injection, user-namespace mapping, and GPU/driver library mismatches can add latency/complexity and must be measured [48][50][51]. **[Inference]** Do not expect containerization to improve pinball latency; the lowest-risk path is native/Flatpak with host drivers.

### 4.3 Exact flags/mounts if Docker or Podman is used

Use **rootless Podman or Distrobox** where possible; if using Docker, run as the host user UID/GID and avoid `--privileged`. Typical device/socket plumbing:

| Need | Docker flags / mounts | Notes |
|---|---|---|
| GPU (AMD/Intel Mesa) | `--device /dev/dri:/dev/dri` `--group-add <video-gid>` `--group-add <render-gid>` | May need `--device /dev/dri` directory support; group IDs differ per host; `getent group video render` [51] |
| GPU (NVIDIA) | Install NVIDIA Container Toolkit, then `--gpus all`; set `NVIDIA_DRIVER_CAPABILITIES=graphics,utility,display,compute` (or at least `graphics,utility,display` for rendering + window display) | Default capabilities are `utility,compute`; `display` implies `graphics`; rootless/CDI setups need current toolkit [48][50] |
| X11 display | `-v /tmp/.X11-unix:/tmp/.X11-unix:ro -e DISPLAY="$DISPLAY"` plus Xauthority or narrow `xhost +SI:localuser:$USER` | Xauthority cookie/hostname mismatch is common; avoid `xhost +`; X11 access is broad [51] |
| Wayland display | Bind `$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY` into container (e.g. `/tmp/$WAYLAND_DISPLAY`), set `XDG_RUNTIME_DIR=/tmp` and `WAYLAND_DISPLAY` | Compositor still controls window placement; no multi-display positioning [72] |
| Audio (PipeWire/Pulse) | Bind `$XDG_RUNTIME_DIR/pipewire-0` (and `$XDG_RUNTIME_DIR/pulse/native` if Pulse clients); optionally `--device /dev/snd` + `--group-add <audio-gid>` | Socket-only routing is usually cleaner than exposing `/dev/snd`; PipeWire latency is configurable [93][94] |
| Input / gamepads | `--device /dev/input:/dev/input`; add `--device-cgroup-rule='c 13:* rmw'` for hotplug; mount `/run/udev:ro` for enumeration | Cgroup rule needed for devices appearing after container start; host udev uaccess still applies [49][96] |
| Raw USB / hidraw | `--device /dev/bus/usb:/dev/bus/usb` and/or explicit `/dev/hidrawN` devices; cgroup rules for hotplug | Broad; prefer host udev rules and narrow device exposure [26][34] |
| Shared memory / IPC | `--ipc=host` or `--shm-size` (e.g. 1–2 GiB) | X11 MIT-SHM needs shared IPC; `--ipc=host` weakens isolation [26] |
| Host networking | `--network=host` | Only if the app needs host loopback/LAN discovery/services; otherwise default bridge is safer [46] |
| Persistence | `--user "$(id -u):$(id -g)" -v "$HOME/.local/share/VPinballX:/home/vpin/.local/share/VPinballX" -v /path/to/tables:/tables` | Run as host UID for socket/data permissions; avoid mounting entire `$XDG_RUNTIME_DIR` or `$HOME` [46] |

Illustrative Compose file (Podman or Docker; adapt UIDs/GIDs and paths):

```yaml
services:
  vpinball:
    image: ghcr.io/example/plin:2026.12
    user: "${UID}:${GID}"
    ipc: host
    shm_size: "1gb"
    devices:
      - /dev/dri:/dev/dri
      - /dev/input:/dev/input
      # - /dev/bus/usb:/dev/bus/usb   # only if raw USB is needed
    group_add:
      - "${VIDEO_GID}"
      - "${RENDER_GID}"
      - "${INPUT_GID}"                # if host device uses a group instead of uaccess
    volumes:
      - "${XDG_RUNTIME_DIR}/wayland-0:/tmp/wayland-0"
      - "${XDG_RUNTIME_DIR}/pipewire-0:/tmp/pipewire-0"
      - "${XDG_RUNTIME_DIR}/pulse/native:/tmp/pulse/native"
      # X11 alternative:
      # - /tmp/.X11-unix:/tmp/.X11-unix:ro
      # - "${XAUTHORITY}:/tmp/.Xauthority:ro"
      - "${HOME}/.local/share/VPinballX:/home/vpin/.local/share/VPinballX"
      - "${TABLES_DIR}:/tables:ro"
    environment:
      XDG_RUNTIME_DIR: /tmp
      WAYLAND_DISPLAY: wayland-0
      PIPEWIRE_RUNTIME_DIR: /tmp
      PULSE_SERVER: unix:/tmp/pulse/native
      DISPLAY: "${DISPLAY}"
      XAUTHORITY: /tmp/.Xauthority
      # For NVIDIA Container Toolkit:
      # NVIDIA_DRIVER_CAPABILITIES: graphics,utility,display,compute
      # deploy:
      #   resources:
      #     reservations:
      #       devices:
      #         - driver: nvidia
      #           count: all
      #           capabilities: [gpu]   # NVIDIA driver libs/caps via NVIDIA_DRIVER_CAPABILITIES
    # network_mode: host             # only if needed
    # device_cgroup_rules:
    #   - "c 13:* rmw"               # input hotplug; confirm major with /proc/devices
```

- **Cgroup hotplug caveat:** Docker assigns devices at container creation; for devices added later use `--device-cgroup-rule` (or Compose `device_cgroup_rules`) in addition to the initial `--device` [49]. Confirm major numbers from `/proc/devices`; do not copy rules blindly.
- **Never** use `--privileged`, mount `/var/run/docker.sock`, or pass the whole user D-Bus/runtime directory for a game app; those are effectively host-root/credential compromises [46].

### 4.4 Final Docker call

**Docker/Podman Compose is optional.** Use it for CI/build/reproducibility and as an expert-only pinned runtime; use **Distrobox/Podman** when a containerized desktop environment is needed on SteamOS/immutable desktops; use **Flatpak** for normal desktop/Deck installs and a **native X11 package/appliance** for multi-display cabinets. Do not make Docker the core delivery mechanism.

---

## 5. Risks / unknowns

1. **VPX beta churn:** 10.9.0 Beta 2 (2026-12-12) is a pre-release; 10.9 changes settings (input/display/nudging need reconfiguration) and plugin behavior is still evolving [71][73][74]. Pin exact build/commit, keep table/INI overrides compatible, and test both 10.8.x/10.8.1 and 10.9 lines before declaring support.
2. **Wayland multi-display fragility:** VPX cannot place windows on pure Wayland; KDE's Force Screen rule is broken; compositor rules vary. SteamOS defaults to Wayland in Desktop Mode. X11 session availability/behavior could change in future SteamOS/KDE releases; test `plasma-x11-persistent` on current 3.9.x [3][21][72][92].
3. **SteamOS policy/tooling changes:** 3.9 renamed `steamos-*` tools to `holo-*` with aliases; hibernation is preliminary/disabled on Deck; official support is limited to four devices; generic PC support is AMD-only beta [1][7][16]. Don't hardcode `steamos-*` commands without checking aliases; don't require root.
4. **udev/controller permissions:** cabinet-specific controllers may lack `uaccess` rules; hidraw devices often need custom rules; systemd 258 changes affect rule syntax; Linux OPD signature handling and single-unit limit may affect multi-board cabinets [68][96][98][99]. Persisting a custom udev rule on SteamOS requires `/etc/atomic-update.conf.d` and root, conflicting with a pure Flatpak install [19][23].
5. **Plugin/table compatibility:** B2S/DOF/PUP/Serum/VNI/FlexDMD plugin ports are WIP; recent bugs show regressions (e.g. DOF vs B2S plugin interaction) and some tables may need script patches or legacy layouts [73][74][75][81]. Real-hardware testing (Pinscape Pico, LedWiz, PinOne, real DMDs, ZeDMD/Pixelcade) is essential.
6. **Suspend/resume and external displays:** reported input/Steam Input/display failures after sleep/dock cycles; 3.9 fixes some issues but not all. Test on the exact Deck/dock/OS build; don't promise seamless suspend for cabinets [8][100][101][102][103].
7. **HDR expectations:** Steam Deck OLED and KDE/gamescope support HDR output, but Linux VPX HDR rendering is not documented as available (D3D11/12 only) [63]. Avoid marketing HDR on Linux until upstream supports it.
8. **Flathub/Flatpak constraints:** `device=all`/`flatpak-spawn` permissions need justification; Flathub won't accept third-party Wine wrappers; Flathub runtime EOL policies require active maintenance; no existing VPX Flatpak means permission review is untested [30][32][33]. Codec extensions (`codecs-extra`) are auto-downloaded in Freedesktop SDK 25.08+ and carry patent-policy considerations [35][36].
9. **Legal/licensing:** VPX and PinMAME are mixed-license (GPLv3+/BSD-3 portions and legacy non-commercial MAME-like portions); commercial sale/redistribution restrictions may apply; PinMAME ROMs are copyrighted and user-supplied; tables/artwork/music/backglasses have separate author/manufacturer rights; Steam store/Direct rules apply. Get counsel before selling or bundling third-party assets [69][78][104][106][107][108].
10. **Codec patents:** H.264/AVC patent licensing is separate from copyright; Via LA administers an AVC patent pool, and Fedora notes even FOSS implementations face patent risk [104][105]. VPX frontend uses FFmpeg/x264 for media/capture [64]. Prefer runtime-provided codec extensions/system FFmpeg, avoid bundling encumbered codecs where possible, and obtain legal guidance for distribution.
11. **Performance/latency not measured here:** We found no controlled, recent head-to-head latency/FPS comparison of native Linux VPX vs Wine/Proton vs containerized VPX on identical cabinet hardware. Container overhead is architectural inference; Wine/Proton translation and extra layers need measurement [58][59][62][67]. Audio latency and xrun behavior depend on PipeWire config/hardware [93][94].
12. **Distrobox/Nix maintenance on SteamOS:** Distrobox/Podman versions in SteamOS lag; container breakage across OS updates is reported; Nix installers have had SteamOS-specific issues; these are power-user options, not zero-support paths [44][45][53][54].
13. **Offline/update ergonomics:** Flatpak single-file bundles omit dependencies; offline USB distribution needs GPG/collection-ID/remotes; AppImage needs embedded update data for AppImageUpdate; Steam requires login/onboarding; define a clear offline artifact and update story [14][27][28][40].
14. **Security:** Any host helper, X11 forwarding, `device=all`, udev rule, or container socket mount broadens attack surface. Keep the default mode least-privilege; document why cabinet mode requires broader host integration [26][31][46].

---

## 6. Sources

All URLs accessed **2026-12-18**. Tags: **[P]** primary/official, **[S]** secondary/journalism, **[C]** community/issue tracker/wiki.

### Valve / SteamOS / Steamworks

1. **[P]** Valve, "Steam Deck - SteamOS 3.9" (SteamOS 3.9.5 stable notes, 2026-10-23). https://store.steampowered.com/news/app/1675200/view/694275728822244963
2. **[P]** Valve, "Steam Deck - SteamOS 3.9.8" (2026-12-10). https://store.steampowered.com/news/app/1675200/view/687524796634759350
3. **[P]** Valve, "Steam Deck - SteamOS 3.8" (SteamOS 3.8.10 notes, 2026-06-18). https://store.steampowered.com/news/app/1675200/view/697641379212298072
4. **[P]** Valve, "Steam Deck - SteamOS 3.7.8: Go Country" (2025-05-22). https://store.steampowered.com/news/app/1675200/view/820329049655084700
5. **[P]** Valve Support, "Steam Deck and Steam Machine Desktop: FAQ". https://help.steampowered.com/en/faqs/view/671A-4453-E8D2-323C
6. **[P]** Valve Support, "SteamOS Recovery and Troubleshooting". https://help.steampowered.com/en/faqs/view/1b71-edf2-eb6d-2bb3
7. **[P]** Valve Support, "SteamOS Installation and Repair". https://help.steampowered.com/en/faqs/view/65B4-2AA3-5F37-4227
8. **[P]** Valve Support, "Docking the Steam Deck". https://help.steampowered.com/en/faqs/view/4C18-08B5-DEC9-3AF4
9. **[P]** Steamworks Documentation, "Steam Deck FAQ". https://partner.steamgames.com/doc/steamdeck/faq
10. **[P]** Steamworks Documentation, "Steam Deck and Steam Machine Compatibility Review". https://partner.steamgames.com/doc/steamdeck/compat
11. **[P]** Steamworks Documentation, "Getting your game ready for Steam Deck and Steam Machine". https://partner.steamgames.com/doc/steamhardware/recommendations
12. **[P]** Steamworks Documentation, "Steam Input". https://partner.steamgames.com/doc/features/steam_controller
13. **[P]** Steamworks Documentation, "Action Manifest Files". https://partner.steamgames.com/doc/features/steam_controller/action_manifest_file
14. **[P]** Steamworks, "Steam Direct" (including $100 fee and accepted content categories). https://partner.steamgames.com/steamdirect?l=english
15. **[P]** Steamworks Documentation, "Onboarding". https://partner.steamgames.com/doc/gettingstarted/onboarding
16. **[P]** Valve, "Steam Hardware - Steam Machine launches today!" (2026-06-22). https://store.steampowered.com/news/group/45479024/view/685257114654870245?l=english
17. **[P]** ValveSoftware/steam-devices, `60-steam-input.rules`. https://github.com/ValveSoftware/steam-devices/blob/master/60-steam-input.rules
18. **[P]** Steam Deck, "Deck Verified". https://www.steamdeck.com/en/verified

### SteamOS ecosystem (secondary/community)

19. **[P/S]** Alberto Berto (Igalia), "Keeping your system-wide configuration files intact after updating SteamOS" (2025-02-05). https://blogs.igalia.com/berto/2025/02/05/keeping-your-system-wide-configuration-files-intact-after-updating-steamos
20. **[P/S]** Alberto Berto (Igalia), "More ways to install software in SteamOS: Distrobox and Nix" (2024-06-05). https://blogs.igalia.com/berto/2024/06/05/more-ways-to-install-software-in-steamos-distrobox-and-nix
21. **[S]** GamingOnLinux, "How to get SteamOS to always boot into Desktop Mode" (2026-07-21; updated 2026-09-10). https://www.gamingonlinux.com/guides/view/how-to-get-steamos-to-always-boot-into-desktop-mode
22. **[S]** GamingOnLinux, "How to install extra software, apps and games on SteamOS and Steam Deck" (2025-01-13). https://www.gamingonlinux.com/guides/view/how-to-install-extra-software-apps-and-games-on-steamos-and-steam-deck
23. **[C]** Root Pages, "SteamOS 3" (community documentation). https://rootpages.lukeshort.cloud/latest/unix_distributions/steamos.html
24. **[C]** SteamInputWiki, "Adding Non-Steam Games to Steam". https://github.com/SteamInputWiki/SteamInputWiki/blob/main/chapter-7/07a_non_steam_games.md

### Flatpak / Flathub / portals

25. **[P]** Flatpak documentation, "Introduction to Flatpak". https://docs.flatpak.org/en/latest/introduction.html
26. **[P]** Flatpak documentation, "Sandbox Permissions". https://docs.flatpak.org/en/latest/sandbox-permissions.html
27. **[P]** Flatpak documentation, "Single-file bundles". https://docs.flatpak.org/en/latest/single-file-bundles.html
28. **[P]** Flatpak documentation, "USB Drives". https://docs.flatpak.org/en/latest/usb-drives.html
29. **[P]** Flatpak documentation, "Debugging". https://docs.flatpak.org/en/latest/debugging.html
30. **[P]** Flatpak documentation, "Available Runtimes". https://docs.flatpak.org/en/latest/available-runtimes.html
31. **[P]** Flatpak documentation, "Flatpak Command Reference" (`flatpak-spawn`). https://docs.flatpak.org/en/latest/flatpak-command-reference.html
32. **[P]** Flathub documentation, "Requirements". https://docs.flathub.org/docs/for-app-authors/requirements
33. **[P]** Flathub documentation, "Flatpak builder lint". https://docs.flathub.org/docs/for-app-authors/linter
34. **[P]** XDG Desktop Portal documentation, "Usb" (`org.freedesktop.portal.Usb`). https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Usb.html
35. **[P]** Flathub Discourse, "Freedesktop SDK 25.08.0 released!" (2025-09-03). https://discourse.flathub.org/t/freedesktop-sdk-25-08-0-released/10399
36. **[S]** bbhtt, "Closing the chapter on OpenH264" (2025-03-22; `codecs-extra` rationale). https://bbhtt.in/posts/closing-the-chapter-on-openh264

### AppImage

37. **[P]** AppImage documentation, "Introduction". https://docs.appimage.org/introduction/index.html
38. **[P]** AppImage documentation, "Running AppImages". https://docs.appimage.org/user-guide/run-appimages.html
39. **[C]** AppImage/AppImageKit wiki, "FUSE". https://github.com/AppImage/AppImageKit/wiki/FUSE
40. **[P]** AppImageCommunity/AppImageUpdate README. https://github.com/AppImageCommunity/AppImageUpdate

### Distrobox / containers / Nix

41. **[P]** Distrobox documentation (home/README: what it does, integration). https://distrobox.it/
42. **[P]** Distrobox documentation, "Compatibility" (SteamOS preinstalled Podman/Distrobox; static install). https://distrobox.it/compatibility
43. **[P]** Distrobox documentation, "Useful tips" (GPU, NVIDIA, X11/Wayland, audio). https://distrobox.it/useful_tips
44. **[P]** Distrobox documentation, "Install Distrobox and Podman PERMANENT on Steam Deck >= 3.5". https://github.com/89luca89/distrobox/blob/main/docs/posts/steamdeck_guide.md
45. **[C]** Distrobox issue #1776, "Unclear how to migrate legacy container to newer version of SteamOS" (2025-06-20). https://github.com/89luca89/distrobox/issues/1776
46. **[P]** Docker documentation, "Docker Engine security". https://docs.docker.com/engine/security/
47. **[P]** Docker documentation, "Rootless mode". https://docs.docker.com/engine/security/rootless/
48. **[P]** Docker documentation, "GPU access". https://docs.docker.com/engine/containers/gpu/
49. **[P]** Docker documentation, "docker container run" reference (`--device`, `--device-cgroup-rule`, `--ipc`, `--group-add`). https://docs.docker.com/reference/cli/docker/container/run/
50. **[P]** NVIDIA Container Toolkit documentation, "Specialized Configurations with Docker" (driver capabilities). https://docs.nvidia.com/datacenter/cloud-native/container-toolkit/latest/docker-specialized.html
51. **[C]** x11docker wiki, "Hardware acceleration". https://github.com/mviereck/x11docker/wiki/Hardware-acceleration
52. **[P]** Podman documentation, `podman-run(1)` (`--device`, `--group-add keep-groups`). https://docs.podman.io/en/latest/markdown/podman-run.1.html
53. **[P]** NixOS/nix-installer README (supported platforms incl. Steam Deck). https://github.com/NixOS/nix-installer
54. **[C]** DeterminateSystems/nix-installer issue #1485 (Steam Deck/SteamOS installer issues). https://github.com/DeterminateSystems/nix-installer/issues/1485

### Wine / Proton / compatibility layers

55. **[P]** ValveSoftware/Proton README. https://github.com/ValveSoftware/Proton
56. **[P]** Open-Wine-Components/umu-launcher README. https://github.com/Open-Wine-Components/umu-launcher
57. **[P]** WineHQ, "Wine 11.0" announcement (January 2026). https://www.winehq.org/announce/11.0
58. **[P]** DXVK README. https://github.com/doitsujin/dxvk
59. **[P]** vkd3d-proton README. https://github.com/HansKristian-Work/vkd3d-proton
60. **[C]** ValveSoftware/Proton issue #9804, "Since the latest Proton Experimental almost all games open on the wrong monitor in a multimonitor setup" (2026-05-21). https://github.com/ValveSoftware/Proton/issues/9804
61. **[C]** CachyOS/proton-cachyos issue #104, "PROTON_ENABLE_WAYLAND limits resolution on multimonitor setup" (2026-03-09). https://github.com/CachyOS/proton-cachyos/issues/104

### Visual Pinball / PinMAME / pinball ecosystem

62. **[P]** vpinball/vpinball README. https://github.com/vpinball/vpinball
63. **[P]** VPX docs, "Visual Pinball X Flavors" (`docs/Build Differences.md`). https://github.com/vpinball/vpinball/blob/master/docs/Build%20Differences.md
64. **[P]** VPX docs, "Mini Frontend" (`docs/Frontend.md`). https://github.com/vpinball/vpinball/blob/master/docs/Frontend.md
65. **[P]** VPX docs, "Command Line" (`docs/Command Line.md`). https://github.com/vpinball/vpinball/blob/master/docs/Command%20Line.md
66. **[P]** VPX docs, "File Layout" (`docs/FileLayout.md`). https://github.com/vpinball/vpinball/blob/master/docs/FileLayout.md
67. **[P]** VPX docs, "Latency" (`docs/Latency.md`). https://github.com/vpinball/vpinball/blob/master/docs/Latency.md
68. **[P]** VPX docs, "Using an Open Pinball Device in VPX". https://github.com/vpinball/vpinball/blob/master/docs/Open%20Pinball%20Device%20User%20Guide.md
69. **[P]** vpinball/vpinball LICENSE (GPLv3+ and legacy MAME-like license). https://github.com/vpinball/vpinball/blob/master/LICENSE
70. **[P]** vpinball/vpinball PRIVACY.md. https://github.com/vpinball/vpinball/blob/master/PRIVACY.md
71. **[P]** Visual Pinball X 10.9.0 Beta 2 release (2026-12-12; Linux asset sizes). https://github.com/vpinball/vpinball/releases/tag/v10.9.0-7328-01908a0fb
72. **[C]** vpinball/vpinball issue #3175, "Wayland Window positionning: Unable to send Floating windows to Screen F12" (2026-02-24). https://github.com/vpinball/vpinball/issues/3175
73. **[C]** vpinball/vpinball issue #3517, "VPX 10.8.1 BGFX linux x64: DOF not working on some tables" (2026-06-13). https://github.com/vpinball/vpinball/issues/3517
74. **[C]** vpinball/vpinball issue #3322, "BGFX Win64 Pinscape - DOF Plugin Malfunctions" (2026-04-13; plugin architecture explanation). https://github.com/vpinball/vpinball/issues/3322
75. **[C]** vpinball/vpinball issue #582, "Visual Pinball X 10.8.0 beta 3 64 bits running on WINE not load controller.vbs" (2023–2026 comments). https://github.com/vpinball/vpinball/issues/582
76. **[C]** vpinball/vpinball issue #2461, "standalone: B2S not visible by default" (2025-05-24). https://github.com/vpinball/vpinball/issues/2461
77. **[P]** vpinball/pinmame README. https://github.com/vpinball/pinmame
78. **[P]** vpinball/pinmame LICENSE (mixed BSD-3-Clause and legacy MAME-like license). https://github.com/vpinball/pinmame/blob/master/LICENSE
79. **[C]** Batocera wiki, "Visual Pinball X" (v40+ multi-screen pincab instructions). https://wiki.batocera.org/systems:vpinball
80. **[P]** batocera-linux/batocera.linux, `package/batocera/emulators/vpinball/vpinball.mk` (VPX build dependencies, updated Nov 2026). https://github.com/batocera-linux/batocera.linux/blob/master/package/batocera/emulators/vpinball/vpinball.mk
81. **[C]** dekay/vpinball-wiki, "Linux" (Wayland window-placement workarounds, config notes). https://github.com/dekay/vpinball-wiki/wiki/Linux
82. **[P]** vpinfe/vpinfe README (Linux/macOS/Windows frontend, multi-screen). https://github.com/vpinfe/vpinfe
83. **[P]** keithbphillips/PinballUX README (Linux VPX frontend, `.deb`/AppImage, multi-monitor). https://github.com/keithbphillips/PinballUX
84. **[P]** PinballX, "PinballX Cross Platform 7.38" news (2026-11-08; Linux/macOS/Android beta, multi-display support). https://www.pinballx.com/news/news-pinballx-cross-platform-7-38-2026-11-08
85. **[C]** AUR, `vpinball` package (10.8.1 snapshot; GPL-3.0-or-later + LicenseRef-MAME). https://aur.archlinux.org/packages/vpinball
86. **[P]** DirectOutput/DirectOutput README (Windows DirectOutput framework/MSI). https://github.com/DirectOutput/DirectOutput

### Graphics / compositors / audio / input / platform issues

87. **[P]** ValveSoftware/gamescope README. https://github.com/ValveSoftware/gamescope
88. **[C]** ValveSoftware/gamescope issue #1842, "Feature Req: Multi monitor support as DRM master" (2025-05-11). https://github.com/ValveSoftware/gamescope/issues/1842
89. **[C]** ValveSoftware/gamescope issue #753, "Support multiple nested monitors" (2023-01-18). https://github.com/ValveSoftware/gamescope/issues/753
90. **[C]** ValveSoftware/gamescope issue #1239, "3.14.3 refresh on Apr 9 crashes/freezes flathub apps on Steam Deck" (2024-04-12). https://github.com/ValveSoftware/gamescope/issues/1239
91. **[P]** FeralInteractive/gamemode README. https://github.com/FeralInteractive/gamemode
92. **[C]** KDE bug #483503, "Window rules: Force app to specific screen don't work with Wayland" (2024–2026 comments incl. VPX use case). https://bugs.kde.org/show_bug.cgi?id=483503
93. **[P]** PipeWire documentation, `pipewire-props(7)` (latency/quantum properties). https://docs.pipewire.org/page_man_pipewire-props_7.html
94. **[P]** PipeWire documentation, "Protocol Pulse" (Pulse compatibility buffering/quantum options). https://docs.pipewire.org/devel/page_module_protocol_pulse.html
95. **[C]** ArchWiki, "udev" (uaccess tag and modern device permissions). https://wiki.archlinux.org/title/Udev
96. **[C]** systemd/systemd issue #38991, "RFE: Add udev rule to grant uaccess for all hidraw devices" (2025-09-18). https://github.com/systemd/systemd/issues/38991
97. **[C]** ValveSoftware/SteamOS issue #1635, "USB serial (and other exposed devices) not available to the deck user" (2024-09-13). https://github.com/ValveSoftware/SteamOS/issues/1635
98. **[C]** ValveSoftware/steam-for-linux issue #12310 (systemd 258 `ACTION!="remove"` uaccess change, 2025-09-06). https://github.com/ValveSoftware/steam-for-linux/issues/12310
99. **[P]** Linux kernel documentation, "HIDRAW - Raw Access to USB and Bluetooth Human Interface Devices". https://docs.kernel.org/hid/hidraw.html
100. **[C]** ValveSoftware/SteamOS issue #1568, "Add the ability to select between multiple monitors in gaming mode" (2024-07-08; comments through 2026). https://github.com/ValveSoftware/SteamOS/issues/1568
101. **[C]** ValveSoftware/SteamOS issue #1895, "Steam Deck - Controller Input Doesn't Work After Wake From Sleep (SteamOS 3.6.24)" (2025-05-17). https://github.com/ValveSoftware/SteamOS/issues/1895
102. **[C]** ValveSoftware/SteamOS issue #2253, "Steam OS and Steam Input Crash When Using External Displays" (2025-12-28). https://github.com/ValveSoftware/SteamOS/issues/2253
103. **[C]** ValveSoftware/SteamOS issue #2508, "External display blank on boot/wake when docked" (2026-06-24). https://github.com/ValveSoftware/SteamOS/issues/2508

### Licensing / codecs / ROMs

104. **[P]** Via Licensing Alliance, "AVC/H.264" licensing program. https://www.via-la.com/licensing-2/avc-h-264
105. **[P]** Fedora Docs, "Fedora and Software Patents". https://doc.fedoraproject.org/en-US/quick-docs/fedora-and-software-patents/
106. **[P]** MAME, "Legal Information". https://www.mamedev.org/legal.html
107. **[P]** Planetary Pinball, Williams ROM license terms. https://www.planetarypinball.com/mm5/Williams/tech/rom6816.html
108. **[P]** Internet Pinball Database, "The Internet Pinball Database FAQ" (Gottlieb ROM removal notice). https://www.ipdb.org/faq.html
109. **[C]** MasonRhodesDev/steam-notes, "SteamOS: what survives updates" (community notes verified July 2026). https://github.com/MasonRhodesDev/steam-notes/blob/main/steamos-persistence.md
110. **[P]** PinballX, "Virtual Pinball Cabinet Front End for Windows" (product homepage). https://www.pinballx.com/
111. **[C]** jsm174, "Batocera 39 VPinball Cabinet.md" (community multi-display/X11/xrandr gist). https://gist.github.com/jsm174/19e9841174dada68d01026b2763f0f06
