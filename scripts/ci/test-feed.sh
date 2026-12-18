#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

# rustup installs cargo/rustc into $HOME/.cargo/bin; make the script work in
# shells that have not sourced the rustup environment file.
if [ -d "${HOME}/.cargo/bin" ]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

if [ ! -f "rust/Cargo.lock" ]; then
  echo "error: rust/Cargo.lock is missing; generate and commit the lockfile" >&2
  exit 1
fi

# TI-10: Open Tables feed security fixtures use committed test-only keys,
# injected transports, and a local loopback fixture server with no live
# external network access.
cargo test --manifest-path rust/Cargo.toml --locked -p plin-open-tables
cargo test --manifest-path rust/Cargo.toml --locked -p plin-cli
