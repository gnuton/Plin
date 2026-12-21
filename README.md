# Plin (working name)

Plin is a planned Linux virtual pinball bundle for Steam Deck, desktop Linux,
and home pinball cabinets. The planned bundle covers one install path, a
controller-first frontend, managed tables, and display setup for one or more
screens.

**Status:** early development. This repository contains an engineering walking
skeleton. It is not playable yet: there is no pinball runtime, table content,
or playable frontend.

- **Repository:** <https://github.com/gnuton/Plin.git>
- **Current prerelease:** `v0.1.0-alpha.1` is an engineering preview of the
  CLI, daemon, and setup/control UI. It is not playable. See
  [CHANGELOG.md](CHANGELOG.md).
- **License:** GPL-3.0-or-later ([LICENSE](LICENSE)). See [NOTICE](NOTICE) and
  `legal/`.

## Planned for the first release

- Native Visual Pinball X 10.9 with its plugin stack, built from pinned source
  for SteamOS and desktop Linux. No Wine or Proton layer.
- VPinFE 3.0.0 as the frontend and table manager.
- Machine profiles stored in TOML and matched by display EDID, covering
  playfield, backglass, DMD, and topper roles. Multi-display support on
  Wayland is gated on hardware validation.
- Flatpak packages for Steam Deck and desktop Linux, native packages and an
  optional host helper for X11 cabinets, and AppImage as a portable fallback.
- An opt-in Open Tables feed, off by default, for original or explicitly
  licensed ROM-free tables with verified signatures and recorded provenance.

These features still need Phase 0 validation. Real VPX, VPinFE, and Flatpak
builds, hardware checks, and the final legal audit have not run yet.

## Content and privacy

Plin releases will not include ROMs, community tables, unlicensed artwork,
media, or metadata dumps. Community sites such as VPUniverse and VPForums stay
manual browser links and manual imports. The Open Tables feed is the only
planned automated content path. It requires opting in, accepting the feed
policy, and verifying an Ed25519 signature before install.

Plin will not collect telemetry by default and will not listen on the LAN
without explicit pairing.

## Documentation

- [docs/README.md](docs/README.md): project overview, requirements,
  architecture, delivery plan, and research
- [docs/06-development.md](docs/06-development.md): development setup, code
  layout, local CI, and release packaging
- [CHANGELOG.md](CHANGELOG.md)
- [CONTRIBUTING.md](CONTRIBUTING.md)
- [feed/README.md](feed/README.md): Open Tables feed contract

## License and naming

Plin code is **GPL-3.0-or-later**. The first release is planned as free and
non-commercial, pending a file-level legal audit and counsel review of upstream
components and old-MAME-like license residues. No Steam store listing or
commercial activity is planned before clearance. The preliminary compliance
artifacts in `legal/` (`license-inventory.json`, `NOTICES.txt`, `SBOM.json`) are
generated from committed lockfiles and inventory. They mark unknown or
transitive packages `NOASSERTION` or "see upstream" and are **not** a completed
legal audit.

"Plin" is a **working codename** pending trademark, domain, and package
namespace clearance. It is not a claim of trademark rights, and Plin claims no
endorsement by or affiliation with Valve, Visual Pinball, VPinFE, or other
upstream projects.
