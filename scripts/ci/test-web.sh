#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}/web"

if ! command -v node >/dev/null 2>&1; then
  echo "error: node is required (Node 22 is pinned in web/.node-version and root .nvmrc)" >&2
  exit 1
fi
node_major="$(node -p 'process.versions.node.split(".")[0]')"
if [ "${node_major}" != "22" ]; then
  echo "error: Node 22 is required (web/.node-version pins $(cat .node-version)); found $(node --version)" >&2
  exit 1
fi
if ! command -v pnpm >/dev/null 2>&1; then
  echo "error: pnpm is required (web/package.json pins packageManager)" >&2
  exit 1
fi
if [ ! -f pnpm-lock.yaml ]; then
  echo "error: web/pnpm-lock.yaml is missing; generate and commit the lockfile" >&2
  exit 1
fi

lockfile_hash_before="$(sha256sum pnpm-lock.yaml | awk '{print $1}')"

# TI-06 to TI-08: install with the committed lockfile, typecheck, component
# tests, and production build. No live network is used by the app or tests.
pnpm install --frozen-lockfile
pnpm run typecheck
pnpm run test
pnpm run build

lockfile_hash_after="$(sha256sum pnpm-lock.yaml | awk '{print $1}')"
if [ "${lockfile_hash_before}" != "${lockfile_hash_after}" ]; then
  echo "error: web/pnpm-lock.yaml changed during the web checks" >&2
  exit 1
fi
if command -v git >/dev/null 2>&1 && git -C "${REPO_ROOT}" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  git -C "${REPO_ROOT}" diff --exit-code -- web/pnpm-lock.yaml
fi

# Build-artifact sanity check: the daemon injects the session token into an
# exact placeholder in index.html, so the production bundle must keep it.
DIST="${REPO_ROOT}/web/dist"
INDEX="${DIST}/index.html"
if [ ! -f "${INDEX}" ]; then
  echo "error: production build did not produce ${INDEX}" >&2
  exit 1
fi
if ! grep -q '<meta name="plin-session" content="__PLIN_TOKEN__">' "${INDEX}"; then
  echo "error: ${INDEX} is missing the plind session placeholder meta tag" >&2
  exit 1
fi
if grep -Eq '<script[^>]*>[[:space:]]*[^<[:space:]]' "${INDEX}"; then
  echo "error: ${INDEX} contains an inline script (CSP forbids inline scripts)" >&2
  exit 1
fi
if grep -Eq '<style| style=' "${INDEX}"; then
  echo "error: ${INDEX} contains inline styles (CSP forbids inline styles)" >&2
  exit 1
fi
if find "${DIST}" -type l | grep -q .; then
  echo "error: built web artifacts must not contain symlinks" >&2
  exit 1
fi
if find "${DIST}" -type f -name '*.map' | grep -q .; then
  echo "error: built web artifacts must not contain source maps" >&2
  exit 1
fi
unexpected="$(find "${DIST}" -type f ! -name '*.html' ! -name '*.js' ! -name '*.css' ! -name '*.svg' ! -name '*.png' ! -name '*.ico' ! -name '*.woff2' -print)"
if [ -n "${unexpected}" ]; then
  echo "error: unexpected files in web/dist:" >&2
  echo "${unexpected}" >&2
  exit 1
fi
large="$(find "${DIST}" -type f -size +5M -print)"
if [ -n "${large}" ]; then
  echo "error: unexpectedly large files in web/dist:" >&2
  echo "${large}" >&2
  exit 1
fi
if grep -RIlE -- '-----BEGIN [A-Z ]*PRIVATE KEY-----' "${DIST}" | grep -q .; then
  echo "error: private key material found in web/dist" >&2
  exit 1
fi
# Every root-relative asset referenced by index.html must exist on disk.
while IFS= read -r ref; do
  [ -n "${ref}" ] || continue
  rel="${ref#/}"
  if [ ! -f "${DIST}/${rel}" ]; then
    echo "error: ${INDEX} references missing asset ${ref}" >&2
    exit 1
  fi
done < <(grep -oE '/(assets|favicon)[A-Za-z0-9._/-]*' "${INDEX}" | sort -u)

dist_size="$(du -sh "${DIST}" | awk '{print $1}')"
echo "web checks passed (typecheck, tests, production build; dist ${dist_size})"
