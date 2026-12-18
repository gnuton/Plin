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

lockfile_hash_before="$(sha256sum rust/Cargo.lock | awk '{print $1}')"

cargo fmt --manifest-path rust/Cargo.toml --all -- --check

# cargo fmt does not accept --locked; verify it did not change the lockfile.
git diff --exit-code -- rust/Cargo.lock
lockfile_hash_after="$(sha256sum rust/Cargo.lock | awk '{print $1}')"
if [ "${lockfile_hash_before}" != "${lockfile_hash_after}" ]; then
  echo "error: rust/Cargo.lock changed during the formatting check" >&2
  exit 1
fi

cargo clippy --manifest-path rust/Cargo.toml --workspace --all-targets --locked -- -D warnings
cargo test --manifest-path rust/Cargo.toml --workspace --all-targets --locked
