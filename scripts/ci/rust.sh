#!/usr/bin/env bash
set -euo pipefail

# Thin wrapper preserving the original local/CI entry point. The individual
# checks are the source of truth: format-rust.sh (TI-01), lint-rust.sh
# (TI-02), and test-rust.sh (TI-03).
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"

bash "${SCRIPT_DIR}/format-rust.sh"
bash "${SCRIPT_DIR}/lint-rust.sh"
bash "${SCRIPT_DIR}/test-rust.sh"

echo "rust: format, lint, and tests passed"
