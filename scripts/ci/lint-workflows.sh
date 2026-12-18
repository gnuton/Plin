#!/usr/bin/env bash
set -euo pipefail

# Run pinned actionlint on .github/workflows/*.yml.
#
# actionlint v1.7.12 linux/amd64 is downloaded from its pinned GitHub release,
# verified against its pinned tarball and binary SHA-256 checksums, and cached
# outside the repository (or under $RUNNER_TOOL_CACHE / a custom cache via
# ACTIONLINT_CACHE_DIR). When shellcheck is available in PATH, actionlint runs
# its shellcheck integration automatically; otherwise actionlint still runs
# all built-in checks.
#
# Usage: lint-workflows.sh [--root <dir>]
#   --root <dir>  Lint <dir>/.github/workflows/*.yml (default: repo root).

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"

ACTIONLINT_VERSION="v1.7.12"
ACTIONLINT_TARBALL_URL="https://github.com/rhysd/actionlint/releases/download/v1.7.12/actionlint_1.7.12_linux_amd64.tar.gz"
ACTIONLINT_TARBALL_SHA256="8aca8db96f1b94770f1b0d72b6dddcb1ebb8123cb3712530b08cc387b349a3d8"
ACTIONLINT_BINARY_SHA256="c872d6db8c6bf83a8eaa704fc93999f027d55dffbc63b8a6abdccb47df5f4cd4"

usage() {
  cat <<'EOF'
usage: lint-workflows.sh [--root <dir>]

Runs pinned actionlint v1.7.12 on .github/workflows/*.yml. The binary is
cached outside the repository and verified by SHA-256 on every use.
EOF
}

ROOT="${REPO_ROOT}"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --root)
      [ "$#" -ge 2 ] || { echo "error: --root requires a directory" >&2; exit 2; }
      ROOT="$2"
      shift 2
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

die() {
  echo "error: $*" >&2
  exit 1
}

for cmd in sha256sum tar; do
  command -v "${cmd}" >/dev/null 2>&1 || die "${cmd} is required for lint-workflows.sh"
done

[ -d "${ROOT}" ] || die "root directory does not exist: ${ROOT}"
ROOT="$(cd -- "${ROOT}" && pwd)"

if [ -n "${ACTIONLINT_CACHE_DIR:-}" ]; then
  CACHE_DIR="${ACTIONLINT_CACHE_DIR}"
  mkdir -p "${CACHE_DIR}" || die "cannot create ACTIONLINT_CACHE_DIR: ${CACHE_DIR}"
elif [ -n "${RUNNER_TOOL_CACHE:-}" ] \
  && mkdir -p "${RUNNER_TOOL_CACHE}/plin-actionlint" 2>/dev/null \
  && [ -w "${RUNNER_TOOL_CACHE}/plin-actionlint" ]; then
  CACHE_DIR="${RUNNER_TOOL_CACHE}/plin-actionlint"
else
  CACHE_DIR="${TMPDIR:-/tmp}/opencode/plin-actionlint-cache"
  mkdir -p "${CACHE_DIR}" || die "cannot create actionlint cache directory: ${CACHE_DIR}"
fi
CACHE_DIR="${CACHE_DIR%/}"
BIN_DIR="${CACHE_DIR}/${ACTIONLINT_VERSION}"
ACTIONLINT="${BIN_DIR}/actionlint"

sha256_file() {
  sha256sum "$1" | awk '{print $1}'
}

verify_cached_binary() {
  local actual
  actual="$(sha256_file "${ACTIONLINT}")"
  if [ "${actual}" != "${ACTIONLINT_BINARY_SHA256}" ]; then
    die "cached actionlint ${ACTIONLINT_VERSION} binary SHA-256 mismatch at ${ACTIONLINT}: expected ${ACTIONLINT_BINARY_SHA256}, got ${actual}; remove the corrupted cache entry and retry"
  fi
}

if [ -e "${ACTIONLINT}" ]; then
  [ -f "${ACTIONLINT}" ] || die "actionlint cache path is not a regular file: ${ACTIONLINT}"
  [ -x "${ACTIONLINT}" ] || die "actionlint cache binary is not executable: ${ACTIONLINT}"
  verify_cached_binary
else
  downloader=""
  if command -v curl >/dev/null 2>&1; then
    downloader="curl"
  elif command -v wget >/dev/null 2>&1; then
    downloader="wget"
  else
    die "curl or wget is required to download actionlint ${ACTIONLINT_VERSION}"
  fi

  mkdir -p "${BIN_DIR}"
  TMP_DOWNLOAD="$(mktemp -d "${CACHE_DIR}/.actionlint-download.XXXXXX")"
  cleanup() {
    rm -rf "${TMP_DOWNLOAD}"
  }
  trap cleanup EXIT
  TARBALL="${TMP_DOWNLOAD}/actionlint.tar.gz"
  if [ "${downloader}" = "curl" ]; then
    curl -fsSL --retry 3 --connect-timeout 20 --max-time 120 \
      -o "${TARBALL}" "${ACTIONLINT_TARBALL_URL}" \
      || die "failed to download actionlint ${ACTIONLINT_VERSION} from ${ACTIONLINT_TARBALL_URL}"
  else
    wget -q -O "${TARBALL}" "${ACTIONLINT_TARBALL_URL}" \
      || die "failed to download actionlint ${ACTIONLINT_VERSION} from ${ACTIONLINT_TARBALL_URL}"
  fi

  actual_tarball="$(sha256_file "${TARBALL}")"
  if [ "${actual_tarball}" != "${ACTIONLINT_TARBALL_SHA256}" ]; then
    die "actionlint ${ACTIONLINT_VERSION} tarball SHA-256 mismatch: expected ${ACTIONLINT_TARBALL_SHA256}, got ${actual_tarball}; refusing to extract untrusted archive"
  fi

  tar -xzf "${TARBALL}" -C "${TMP_DOWNLOAD}" actionlint \
    || die "actionlint ${ACTIONLINT_VERSION} tarball is malformed (missing actionlint binary entry)"
  extracted="${TMP_DOWNLOAD}/actionlint"
  actual_binary="$(sha256_file "${extracted}")"
  if [ "${actual_binary}" != "${ACTIONLINT_BINARY_SHA256}" ]; then
    die "extracted actionlint ${ACTIONLINT_VERSION} binary SHA-256 mismatch: expected ${ACTIONLINT_BINARY_SHA256}, got ${actual_binary}; refusing to install"
  fi
  chmod 0755 "${extracted}"
  mv -f "${extracted}" "${ACTIONLINT}"
  cleanup
  trap - EXIT
fi

mapfile -t workflow_files < <(find "${ROOT}/.github/workflows" -maxdepth 1 -type f -name '*.yml' 2>/dev/null | LC_ALL=C sort)
if [ "${#workflow_files[@]}" -eq 0 ]; then
  die "no workflow files found under ${ROOT}/.github/workflows/*.yml"
fi

if command -v shellcheck >/dev/null 2>&1; then
  shellcheck_note="enabled ($(command -v shellcheck))"
else
  shellcheck_note="not installed; actionlint built-in checks only"
fi
echo "lint-workflows: using actionlint ${ACTIONLINT_VERSION} (shellcheck integration: ${shellcheck_note})"

cd "${ROOT}"
"${ACTIONLINT}" -no-color "${workflow_files[@]}"
echo "lint-workflows: PASS (${#workflow_files[@]} workflow file(s) checked)"
