# Plin (working name)

Plin is a planned Linux virtual pinball bundle for Steam Deck, desktop Linux,
and home pinball cabinets. This repository currently contains a **scoped
walking skeleton**: Rust configuration/core crates, a small `plin` CLI, and
local verification scripts, plus the planning documents that define the
product. It is not yet a playable bundle.

- **Repository:** <https://github.com/gnuton/Plin.git>
- **Status:** walking skeleton in progress (a slice of Phase 0/1 work; it does
  not close Phase 0, RG-0, or RG-1)
- **License:** GPL-3.0-or-later (`LICENSE`); see `NOTICE`
- **Pinned Rust toolchain:** 1.100.1 via `rust-toolchain.toml`

## What exists now

- `plin-core` (library): shared `PlinError`/`Result`, version helper, XDG path
  model, display roles, stable table IDs, EDID SHA-256 fingerprints, safe
  atomic file writes, and UTC timestamp helpers.
- `plin-config` (library): schema-1 TOML configuration types, strict
  validation with field paths, `config.toml.bak` snapshot recovery, atomic
  saves, EDID-set profile resolution, and deterministic precedence resolution
  (`resolve_profile`, `resolve_table`).
- `plin-open-tables` (library + `plin-feed-sign` offline helper): strict
  schema-1 Open Tables manifest validation, RFC 8785 JCS canonicalization and
  Ed25519 verification, SPDX/license/attestation curation policy, host/IP/URL
  and redirect download guards, payload allowlist, private staging, atomic
  install/uninstall with provenance and attribution, and opt-in feed state.
- `plin-cli` (`plin` binary): `--version`, `validate-config <path> [--json]`,
  `detect [--json]`, and `feed validate|list|status|enable|disable|install|uninstall`.
- `config/examples/cabinet.toml`: example schema-1 cabinet configuration.
- `feed/`: feed policy (`feed/README.md`), production public key ring
  (`feed/keys/`, public only), curation checklist, JSON Schema, and test-only
  fixtures (`feed/fixtures/`, test keys marked `test_only: true`).
- `scripts/ci/rust.sh`: local Rust format/lint/test entry point.
- `scripts/ci/test-feed.sh`: Open Tables feed security fixture test runner
  (TI-10; local fixtures, no live network).
- `docs/`: architecture, requirements, delivery plan, CI/CD contract, and
  research.

Not yet implemented in this slice: `plind` daemon/API/supervisor, `plin-vpx`
INI generation, `plin-display` probe/placement, Svelte control UI, VPinFE
integration, packaging artifacts, and GitHub Actions workflows. Those are
planned for subsequent walking-skeleton steps; real
engine/frontend/hardware/legal validation remains deferred to Phase 0/1 work.

## Quickstart (current walking skeleton)

Prerequisites: Linux x86_64, a C linker driver such as `cc` (GCC/Clang), and
Rust 1.100.1 with `rustfmt` and `clippy` (rustup reads
`rust-toolchain.toml`). The local toolchain can be installed in user scope
with rustup.

```sh
# Validate the example configuration
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  validate-config config/examples/cabinet.toml

# Machine-readable validation
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  validate-config config/examples/cabinet.toml --json

# Lightweight environment detection
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  detect --json

# Open Tables feed: validate/list fixture with test keys (read-only, no network)
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed validate feed/fixtures/valid-feed.json --keys-dir feed/fixtures/keys --json

# Opt-in feed state (disabled by default; installs require an enabled feed)
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed enable --accept-policy --data-dir /tmp/plin-data --json
cargo run --locked --manifest-path rust/Cargo.toml -p plin-cli --bin plin -- \
  feed status --data-dir /tmp/plin-data --json

# Format, lint, and test everything
bash scripts/ci/rust.sh

# Feed security fixtures (TI-10)
bash scripts/ci/test-feed.sh
```

Feed curation, key custody, license allowlist, and the offline `plin-feed-sign`
procedure are documented in [feed/README.md](feed/README.md) and
[feed/curation/CHECKLIST.md](feed/curation/CHECKLIST.md). The production private
key stays offline outside the repository.

Planned (not yet available) commands include `plin launch <table-id>`,
`plin profile apply`, `plin runtime verify`, and the `plind` daemon serving the
setup/control UI.

## Documentation

- [docs/README.md](docs/README.md): documentation index and summary
- [docs/00-problem-statement.md](docs/00-problem-statement.md): problem,
  goals, and constraints
- [docs/01-requirements.md](docs/01-requirements.md): functional and
  non-functional requirements, acceptance scenarios
- [docs/02-options-research.md](docs/02-options-research.md): research
  synthesis
- [docs/03-architecture-decision.md](docs/03-architecture-decision.md):
  binding architecture decision, configuration schema (§5), display tiers, and
  validation gates
- [docs/04-delivery-plan.md](docs/04-delivery-plan.md): scoped walking-skeleton
  execution slice, phases, repository layout, test strategy
- [docs/05-ci-cd-and-verification.md](docs/05-ci-cd-and-verification.md):
  CI/CD workflows, test inventory, iteration loops, feed key custody

## Configuration snapshot scheme

`plin-config` stores the active config at `$XDG_CONFIG_HOME/plin/config.toml`
and keeps the last valid previous snapshot alongside it as
`$XDG_CONFIG_HOME/plin/config.toml.bak`. Every save validates the new config,
atomically writes the old valid active file to the backup, then atomically
replaces the active file (same-directory temp file, fsync, rename, directory
fsync, mode 0644). `ConfigStore::load_with_recovery` falls back to the backup
when the active file is corrupt or truncated and returns a warning; symlink
config paths are refused. Loads do not overwrite the corrupt active file.

## License, legal, and naming boundary

Plin code in this repository is **GPL-3.0-or-later**. The first release is
planned as free and non-commercial, pending a file-level legal audit and
counsel review of upstream components and old-MAME-like license residues. No
Steam store listing or commercial activity is planned before clearance.

This repository and its future artifacts are content-free: no ROMs, community
tables, unlicensed artwork, media, or metadata dumps are bundled. Community
sites such as VPUniverse and VPForums remain manual browser links and manual
imports only. The only planned automated content path is an opt-in,
off-by-default curated Open Tables feed (owned by `plin-open-tables`) for
original or explicitly licensed ROM-free tables with declared and evidenced
permissions plus a trusted Ed25519 signature; production signing private keys
stay offline outside the repository.

"Plin" is a **working codename** pending trademark, domain, and package
namespace clearance; it is not a claim of trademark rights, and Plin does not
claim endorsement by or affiliation with Valve, Visual Pinball, VPinFE, or
other upstream projects. Third-party notices are pending until components are
actually bundled; see `NOTICE`.
