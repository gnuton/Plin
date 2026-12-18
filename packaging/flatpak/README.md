# Flatpak Prototype Scaffold

**Status: static manifest scaffold only — NOT YET VERIFIED; Flatpak build and
clean-host validation are deferred to VG-4.**

`io.github.gnuton.Plin.yml` declares the prototype app ID
`io.github.gnuton.Plin`, Freedesktop runtime branch `25.08` (to be audited and
pinned at VG-4), `command: plin`, and the R1 default `finish-args` from
[docs/03-architecture-decision.md](../../docs/03-architecture-decision.md) §8:

- `--share=ipc`
- `--socket=wayland`
- `--socket=x11` (XWayland/SDL compatibility, documented)
- `--socket=pulseaudio`
- `--device=dri`
- `--device=input`

Intentionally excluded: `--filesystem=host`, `--filesystem=home`,
`--share=network`, `--device=all`, `--device=usb`, `--socket=session-bus`,
`--socket=system-bus`, and `--talk-name=org.freedesktop.Flatpak` (no
`flatpak-spawn --host` hole). Host udev/systemd/compositor integration is
native-package/helper work, not a Flatpak permission.

The manifest parses as YAML locally, but it is **not buildable today**: the
placeholder module has an empty `sources` list and a build command that exits
non-zero with a clear message. VG-4 must add offline pinned local cargo sources
generated from `rust/Cargo.lock`, the pinned production web bundle, a pinned
runtime artifact when available, AppStream/metadata as needed, build/install
smoke tests in a clean host and network-disabled launch, and
`flatpak-builder-lint`/permission review before claiming a working Flatpak.
