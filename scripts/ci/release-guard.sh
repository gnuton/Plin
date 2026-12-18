#!/usr/bin/env bash
set -euo pipefail

# Tag / workflow_dispatch guard for .github/workflows/release.yml.
#
# This script is deliberately input-driven so it can be tested without
# GitHub Actions. Inputs (all read from the environment, never interpolated
# into shell source):
#   EVENT_NAME  push | workflow_dispatch
#   REF_TYPE    branch | tag
#   REF_NAME    tag name or branch name
#   SHA         commit SHA being released (defaults to HEAD when unset)
#   DRY_RUN     true | false (workflow_dispatch only; defaults to true)
#   GITHUB_OUTPUT optional file for publish/version/tag/prerelease/is_tag
#
# The working directory is the checked-out repository when invoked from a
# workspace root that contains rust/Cargo.toml; otherwise fall back to the
# repository containing this script (so it also works from any cwd).

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
if [ -f "rust/Cargo.toml" ] && git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  REPO_ROOT="$(pwd)"
fi
cd "${REPO_ROOT}"

die() {
  echo "error: $*" >&2
  exit 1
}

if ! command -v python3 >/dev/null 2>&1; then
  die "python3 is required for release-guard.sh"
fi

if ! command -v git >/dev/null 2>&1; then
  die "git is required for release-guard.sh"
fi

[ -f "rust/Cargo.toml" ] || die "workspace manifest rust/Cargo.toml is missing from ${REPO_ROOT}"

VERSION="$(python3 - <<'PY'
import tomllib

with open("rust/Cargo.toml", "rb") as handle:
    data = tomllib.load(handle)
version = data.get("workspace", {}).get("package", {}).get("version")
if not isinstance(version, str) or not version.strip():
    raise SystemExit("rust/Cargo.toml is missing [workspace.package].version")
print(version.strip())
PY
)" || die "could not read [workspace.package].version from rust/Cargo.toml"

if ! [[ "${VERSION}" =~ ^[0-9A-Za-z][0-9A-Za-z.+~-]*$ ]]; then
  die "workspace version in rust/Cargo.toml is not a safe version string: ${VERSION}"
fi

EVENT_NAME="${EVENT_NAME:-}"
REF_TYPE="${REF_TYPE:-}"
REF_NAME="${REF_NAME:-}"
SHA_INPUT="${SHA:-}"
DRY_RUN_INPUT="${DRY_RUN:-}"

TAG_REGEX='^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$'

normalize_dry_run() {
  local raw="$1"
  local lowered
  lowered="$(printf '%s' "${raw}" | tr '[:upper:]' '[:lower:]')"
  case "${lowered}" in
    true) printf 'true' ;;
    false) printf 'false' ;;
    *)
      die "DRY_RUN must be 'true' or 'false' (got '${raw}')"
      ;;
  esac
}

validate_tag_and_ancestry() {
  local tag="$1"

  if ! [[ "${tag}" =~ ${TAG_REGEX} ]]; then
    die "invalid release tag '${tag}': expected vMAJOR.MINOR.PATCH with optional -prerelease (pattern: ${TAG_REGEX})"
  fi

  local tag_version="${tag#v}"
  if [ "${tag_version}" != "${VERSION}" ]; then
    die "tag version '${tag_version}' does not match workspace version '${VERSION}' in rust/Cargo.toml"
  fi

  local sha="${SHA_INPUT}"
  if [ -z "${sha}" ]; then
    sha="$(git rev-parse --verify HEAD 2>/dev/null)" \
      || die "SHA is not set and HEAD cannot be resolved in ${REPO_ROOT}"
  fi
  if ! [[ "${sha}" =~ ^[0-9a-fA-F]{7,64}$ ]]; then
    die "SHA must be a 7-64 character hexadecimal commit hash (got '${sha}')"
  fi
  git rev-parse --verify --quiet "${sha}^{commit}" >/dev/null 2>&1 \
    || die "release commit '${sha}' is not present in this checkout; check out full history (actions/checkout fetch-depth: 0)"
  if ! git rev-parse --verify --quiet "refs/remotes/origin/main^{commit}" >/dev/null 2>&1; then
    die "origin/main ref is missing; fetch it first with 'git fetch origin +refs/heads/main:refs/remotes/origin/main' so tag ancestry can be verified"
  fi
  if ! git merge-base --is-ancestor "${sha}" refs/remotes/origin/main; then
    die "release tag '${tag}' points to commit ${sha}, which is not reachable from origin/main"
  fi
}

PUBLISH="false"
TAG_OUTPUT=""
IS_TAG="false"
PRERELEASE="false"

case "${EVENT_NAME}" in
  push)
    if [ "${REF_TYPE}" != "tag" ]; then
      die "push release events must be tags (got ref_type='${REF_TYPE}', ref_name='${REF_NAME}')"
    fi
    validate_tag_and_ancestry "${REF_NAME}"
    TAG_OUTPUT="${REF_NAME}"
    IS_TAG="true"
    if [[ "${VERSION}" == *-* ]]; then
      PRERELEASE="true"
    fi
    PUBLISH="true"
    ;;
  workflow_dispatch)
    dry_run="$(normalize_dry_run "${DRY_RUN_INPUT:-true}")"
    case "${REF_TYPE}" in
      tag)
        validate_tag_and_ancestry "${REF_NAME}"
        TAG_OUTPUT="${REF_NAME}"
        IS_TAG="true"
        if [[ "${VERSION}" == *-* ]]; then
          PRERELEASE="true"
        fi
        if [ "${dry_run}" = "true" ]; then
          PUBLISH="false"
        else
          PUBLISH="true"
        fi
        ;;
      branch)
        if [ -z "${REF_NAME}" ]; then
          die "workflow_dispatch branch ref is missing REF_NAME"
        fi
        if [ "${dry_run}" != "true" ]; then
          die "workflow_dispatch with dry_run=false requires a valid v* tag ref; selected ref is branch '${REF_NAME}' (DRY_RUN defaults to true for branches)"
        fi
        # Branch dry-runs package artifacts only; no tag is required.
        TAG_OUTPUT=""
        IS_TAG="false"
        if [[ "${VERSION}" == *-* ]]; then
          PRERELEASE="true"
        fi
        PUBLISH="false"
        ;;
      *)
        die "unsupported REF_TYPE '${REF_TYPE}' for workflow_dispatch (expected 'branch' or 'tag')"
        ;;
    esac
    ;;
  *)
    die "EVENT_NAME must be 'push' or 'workflow_dispatch' (got '${EVENT_NAME}')"
    ;;
esac

emit_output() {
  local key="$1"
  local value="$2"
  if [ -n "${GITHUB_OUTPUT:-}" ]; then
    printf '%s=%s\n' "${key}" "${value}" >> "${GITHUB_OUTPUT}"
  fi
}

emit_output publish "${PUBLISH}"
emit_output version "${VERSION}"
emit_output tag "${TAG_OUTPUT}"
emit_output prerelease "${PRERELEASE}"
emit_output is_tag "${IS_TAG}"

cat <<EOF
release-guard: PASS
  event: ${EVENT_NAME}
  ref: ${REF_TYPE}:${REF_NAME}
  version: ${VERSION}
  tag: ${TAG_OUTPUT:-<none>}
  is_tag: ${IS_TAG}
  prerelease: ${PRERELEASE}
  publish: ${PUBLISH}
EOF
