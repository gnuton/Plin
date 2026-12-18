#!/usr/bin/env bash
set -euo pipefail

# Local aggregate of the required CI checks. Runs every check in sequence,
# prints a PASS/FAIL summary with elapsed seconds, and exits non-zero if any
# check failed. Works from any current directory.

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

CHECKS=(
  "inventory|scripts/ci/check-test-inventory.sh"
  "docs|scripts/ci/check-docs-links.sh"
  "workflow-lint|scripts/ci/lint-workflows.sh"
  "format-rust|scripts/ci/format-rust.sh"
  "lint-rust|scripts/ci/lint-rust.sh"
  "test-rust|scripts/ci/test-rust.sh"
  "web|scripts/ci/test-web.sh"
  "scripts|scripts/ci/test-scripts.sh"
  "feed|scripts/ci/test-feed.sh"
  "daemon|scripts/ci/test-daemon.sh"
  "packaging|scripts/ci/package-loop.sh"
)

usage() {
  cat <<'EOF'
usage: verify.sh [--list]

Runs the required local CI checks in sequence:
  inventory, docs, workflow-lint, format-rust, lint-rust, test-rust, web,
  scripts, feed, daemon, packaging.
Use --list to print the check list without running it.
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --list)
      printf '%-14s %s\n' "CHECK" "LOCAL SCRIPT"
      for entry in "${CHECKS[@]}"; do
        printf '%-14s %s\n' "${entry%%|*}" "${entry#*|}"
      done
      exit 0
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ -d "${HOME}/.cargo/bin" ]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

total_start=${SECONDS}
failed=0
declare -a results=()

for entry in "${CHECKS[@]}"; do
  name="${entry%%|*}"
  script="${entry#*|}"
  echo
  echo "==> [${name}] bash ${script}"
  start=${SECONDS}
  if bash "${script}"; then
    status="PASS"
  else
    status="FAIL"
    failed=1
  fi
  elapsed=$((SECONDS - start))
  results+=("${status} $(printf '%-14s' "${name}") ${elapsed}s  ${script}")
done

total_elapsed=$((SECONDS - total_start))
echo
echo "== verify.sh summary =="
for line in "${results[@]}"; do
  echo "${line}"
done
echo "total: ${total_elapsed}s"
if [ "${failed}" -ne 0 ]; then
  echo "verify.sh: FAILED" >&2
  exit 1
fi
echo "verify.sh: PASS (all ${#CHECKS[@]} checks passed)"
