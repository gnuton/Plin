# Contributing to Plin

Plin is a Linux virtual pinball bundle. This repository is currently a scoped
walking skeleton (see `README.md` and `docs/04-delivery-plan.md`); contributions
should keep the walking-skeleton claims honest and follow the contracts in
`docs/05-ci-cd-and-verification.md`.

## Loop policy

Follow the loop contract in [docs/05-ci-cd-and-verification.md](docs/05-ci-cd-and-verification.md) §3:

1. **Inner loop:** make the smallest coherent change, format/lint touched
   languages, run targeted tests, then run the relevant local script under
   `scripts/ci/`.
2. **Fresh review loop:** reviewers check correctness, security guards, test
   coverage, docs consistency, and scope claims against `docs/01`–`docs/05`.
   Fix findings and re-review; maximum three review cycles before escalation.
3. **Packaging loop:** build all release artifacts, extract/install into a
   temporary prefix, smoke-check binaries/web/units/notices/SBOM, and reject
   forbidden files.
4. **CI parity loop:** local scripts under `scripts/ci/` are the source of
   truth; keep toolchains, lockfiles, and CI invocations aligned. Do not add a
   local-only required check.

GitHub Actions workflows in `.github/workflows/` invoke the same local scripts;
run `bash scripts/ci/verify.sh` (or the individual scripts below) before
declaring a change ready.

## Setup

Prerequisites (Linux x86_64):

- Rust 1.100.1 with `rustfmt` and `clippy` via `rustup` (pinned by
  `rust-toolchain.toml`), plus a C linker/driver.
- Node 22 (pinned by `.nvmrc` and `web/.node-version`) and pnpm 10.34.9 (pinned
  by `web/package.json` `packageManager`).
- Python 3.11+ (stdlib only for `scripts/ci/generate_notices.py`).
- `bash`, `git`, `tar`, `gzip`, `sha256sum`, `dpkg-deb`, and binutils
  (`objdump`/`readelf`) for packaging and ELF checks.

Install web dependencies with the committed lockfile:

```sh
pnpm --dir web install --frozen-lockfile
```

## Tests and local checks

Run from the repository root:

```sh
bash scripts/ci/format-rust.sh       # TI-01 cargo fmt + Cargo.lock unchanged
bash scripts/ci/lint-rust.sh         # TI-02 cargo clippy -D warnings
bash scripts/ci/test-rust.sh         # TI-03/TI-04/TI-05 cargo tests
bash scripts/ci/rust.sh              # thin wrapper running the three above
bash scripts/ci/test-web.sh          # TI-06/TI-07/TI-08 web typecheck/tests/build
bash scripts/ci/test-scripts.sh      # TI-09 shell/script tests + CLI smoke
bash scripts/ci/test-feed.sh         # TI-10 feed security fixtures
bash scripts/ci/test-daemon.sh       # TI-11 daemon/supervisor/CLI tests
bash scripts/ci/package-loop.sh      # TI-12 build + artifact smoke loop
bash scripts/ci/lint-workflows.sh    # TI-13 pinned actionlint (verified download)
bash scripts/ci/check-docs-links.sh  # TI-14 relative Markdown link check
bash scripts/ci/check-test-inventory.sh # TI-15 docs/05 parity with workflows
bash scripts/ci/release-guard.sh     # release tag/dry-run guard (env inputs)
bash scripts/ci/verify.sh            # aggregate all required checks, with summary
```

`lint-workflows.sh` verifies and caches the pinned actionlint v1.7.12 binary
under `$RUNNER_TOOL_CACHE` or `/tmp/opencode` on first use (requires
`curl`/`wget`, `tar`, `sha256sum`; shellcheck is optional and auto-used when
present). The other local checks use temp dirs/loopback fixtures and no live
network.

For packaging-only inspection of already built artifacts:

```sh
bash scripts/ci/generate-notices.sh  # regenerate legal/NOTICES.txt + SBOM.json
bash scripts/ci/build-release.sh --out dist
bash scripts/ci/package-loop.sh --out dist --skip-build
```

Generated outputs (`dist/`, `packaging/build/`, `rust/target/`, `web/dist/`,
`web/node_modules/`, caches) are gitignored and must not be committed.
Packaging tests are offline against committed sources/fixtures; do not add
checks that require live external network access.

## Commits and pull requests

- Keep each change focused and match existing commit style (for example
  `feat:`, `fix:`, `ci:`, `docs:` followed by an imperative summary).
- Do not change lockfiles accidentally; `cargo fmt` must not alter
  `rust/Cargo.lock`, and `pnpm install --frozen-lockfile` must not alter
  `web/pnpm-lock.yaml`. Intentional lockfile updates belong in reviewed
  commits with the matching manifest changes.
- Include tests and docs updates for behavior/contract changes, and record
  exact commands/results and deferred items honestly.
- Keep walking-skeleton versus deferred claims accurate: do not claim real
  VPX/VPinFE/Flatpak/hardware/legal validation that has not run.

## Secrets, keys, and content boundaries

- Never commit production feed signing private keys, repository secrets,
  tokens, `.key`/`.pem`/`.p12` files, or production seed material. Production
  Ed25519 signing keys stay offline outside the repository and are never passed
  to CI. Only clearly marked non-production test keys under
  `feed/fixtures/keys/` may be committed; CI/artifacts must never include them.
- Do not commit ROMs, community tables, backglasses, PUP packs, media dumps, or
  unlicensed third-party artwork/content. Only original or explicitly licensed
  ROM-free fixtures/themes may be added. Meta/manifest files under
  `legal/` are preliminary and not a substitute for the VG-6 legal audit.
- Do not add cloud/external CDN dependencies or network calls to core play, the
  web bundle, or required CI checks.

## Security reporting

Do not open a public issue with sensitive security details or private key
material. Report vulnerabilities privately to the maintainers (for example via
GitHub private vulnerability reporting / a repository security advisory once
enabled), including a minimal reproduction and affected version. Never attach
production signing keys or user data.

## License

Plin code and original assets are licensed under **GPL-3.0-or-later** (see
`LICENSE` and `NOTICE`). By contributing, you agree your contribution is
provided under the same license. Preserve third-party notices and license
obligations documented in `legal/license-inventory.json`, `legal/NOTICES.txt`,
and `legal/SBOM.json`.
