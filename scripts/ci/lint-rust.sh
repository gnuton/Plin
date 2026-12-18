#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

if [ -d "${HOME}/.cargo/bin" ]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

if [ ! -f "rust/Cargo.lock" ]; then
  echo "error: rust/Cargo.lock is missing; generate and commit the lockfile" >&2
  exit 1
fi

# TI-02: locked workspace clippy with warnings denied.
cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
echo "lint-rust: ok"
