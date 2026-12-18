#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

if [ -d "${HOME}/.cargo/bin" ]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

usage() {
  cat <<'EOF'
usage: package-loop.sh [--out <dir>] [--skip-build]

Builds (unless --skip-build) and smoke-checks the walking-skeleton release
artifacts in <dir> (default: dist/ resolved from repo root):
  - portable tarball
  - Debian .deb
  - web-only archive
  - SHA256SUMS
  - release-manifest.json

The smoke loop is offline, uses temporary extraction roots and XDG dirs under
mktemp, requires no root privileges, and prints explicit PASS/FAIL results for
each artifact and check. Exits non-zero if any check fails.
EOF
}

OUT_ARG="dist"
SKIP_BUILD=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --out)
      [ "$#" -ge 2 ] || { echo "error: --out requires a directory" >&2; exit 2; }
      OUT_ARG="$2"
      shift 2
      ;;
    --skip-build)
      SKIP_BUILD=1
      shift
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

if [[ "${OUT_ARG}" != /* ]]; then
  OUT="${REPO_ROOT}/${OUT_ARG}"
else
  OUT="${OUT_ARG}"
fi
while [ "${OUT}" != "/" ] && [[ "${OUT}" == */ ]]; do
  OUT="${OUT%/}"
done
if [ -z "${OUT}" ]; then
  echo "error: --out directory must not be empty" >&2
  exit 2
fi

for cmd in python3 tar gzip sha256sum dpkg-deb stat find; do
  command -v "${cmd}" >/dev/null 2>&1 || { echo "error: ${cmd} is required for package-loop.sh" >&2; exit 1; }
done

VERSION="$(python3 - <<'PY'
import tomllib
with open("rust/Cargo.toml", "rb") as handle:
    data = tomllib.load(handle)
version = data.get("workspace", {}).get("package", {}).get("version")
if not isinstance(version, str) or not version:
    raise SystemExit("rust/Cargo.toml missing [workspace.package].version")
print(version)
PY
)"
DEBIAN_VERSION="$(python3 - "${VERSION}" <<'PY'
import sys
version = sys.argv[1].split("+", 1)[0]
if "-" in version:
    upstream, prerelease = version.split("-", 1)
    prerelease = prerelease.replace("-", ".")
    print(f"{upstream}~{prerelease}-1")
else:
    print(f"{version}-1")
PY
)"

# GitHub Releases normalizes '~' in asset names to '.', which would break
# downloaded SHA256SUMS verification. Use a GitHub-safe artifact filename while
# keeping the Debian control Version (with '~') unchanged.
DEB_FILENAME_VERSION="${DEBIAN_VERSION//\~/.}"
TARBALL_NAME="plin-${VERSION}-linux-x86_64.tar.gz"
DEB_NAME="plin_${DEB_FILENAME_VERSION}_amd64.deb"
WEB_NAME="plin-web-${VERSION}.tar.gz"

PASS_COUNT=0
FAIL_COUNT=0
CURRENT_LABEL="package-loop"

pass() {
  PASS_COUNT=$((PASS_COUNT + 1))
  printf 'PASS [%s] %s\n' "${CURRENT_LABEL}" "$*"
}

fail() {
  FAIL_COUNT=$((FAIL_COUNT + 1))
  printf 'FAIL [%s] %s\n' "${CURRENT_LABEL}" "$*" >&2
}

abort_failed() {
  echo "package-loop: FAILED (${PASS_COUNT} passed, ${FAIL_COUNT} failed)" >&2
  exit 1
}

section() {
  CURRENT_LABEL="$1"
  printf '\n== %s ==\n' "$1"
}

# Output directory contract: OUT must be a regular directory (or be missing in
# build mode) and contain no entries other than the five exact current-version
# artifact names. Never delete or ignore unrelated/stale files.
validate_out_entries() {
  local require_existing="$1"
  local entry name
  local -a unexpected=()
  if [ -L "${OUT}" ]; then
    fail "output path must not be a symlink: ${OUT}"
    return 1
  fi
  if [ ! -e "${OUT}" ]; then
    if [ "${require_existing}" = "1" ]; then
      fail "output directory does not exist: ${OUT}"
      return 1
    fi
    return 0
  fi
  if [ ! -d "${OUT}" ]; then
    fail "output path exists and is not a directory: ${OUT}"
    return 1
  fi
  while IFS= read -r -d '' entry; do
    name="$(basename -- "${entry}")"
    case "${name}" in
      "${TARBALL_NAME}"|"${DEB_NAME}"|"${WEB_NAME}"|"release-manifest.json"|"SHA256SUMS")
        if [ -L "${entry}" ] || [ ! -f "${entry}" ]; then
          fail "output directory ${OUT} contains a non-regular or symlink entry named '${name}': ${entry}"
          return 1
        fi
        ;;
      *)
        unexpected+=("${name}")
        ;;
    esac
  done < <(find "${OUT}" -mindepth 1 -maxdepth 1 -print0)
  if [ "${#unexpected[@]}" -gt 0 ]; then
    fail "output directory ${OUT} contains unexpected/stale entries: ${unexpected[*]}; expected only current-version artifacts (${TARBALL_NAME}, ${DEB_NAME}, ${WEB_NAME}, release-manifest.json, SHA256SUMS)"
    return 1
  fi
  return 0
}

if [ "${SKIP_BUILD}" -eq 0 ]; then
  validate_out_entries 0 || abort_failed
  bash "${SCRIPT_DIR}/build-release.sh" --out "${OUT}"
  validate_out_entries 1 || abort_failed
else
  validate_out_entries 1 || abort_failed
fi
pass "output directory contains only the five expected artifact names"
OUT="$(cd -- "${OUT}" && pwd)"

TMP_WORK="$(mktemp -d "${TMPDIR:-/tmp}/plin-package-loop.XXXXXX")"
cleanup() {
  rm -rf "${TMP_WORK}"
}
trap cleanup EXIT

TARBALL_PATH="${OUT}/${TARBALL_NAME}"
DEB_PATH="${OUT}/${DEB_NAME}"
WEB_PATH="${OUT}/${WEB_NAME}"
MANIFEST_PATH="${OUT}/release-manifest.json"
SUMS_PATH="${OUT}/SHA256SUMS"

# Validate extracted layout, file modes, web references, and allowlists.
verify_layout() {
  local root="$1"
  local mode="$2"
  python3 - "${root}" "${mode}" "${VERSION}" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
mode = sys.argv[2]
version = sys.argv[3]
issues = []

ALLOWED_WEB_SUFFIXES = {".html", ".js", ".css", ".svg", ".png", ".ico", ".woff2"}

if mode == "portable":
    web_root = root / "lib/plin/web"
    unit = root / "share/plin/systemd/plin.service"
    expected = {
        "bin/plin": "755",
        "bin/plind": "755",
        "bin/plin-feed-sign": "755",
        "lib/plin/web/index.html": "644",
        "lib/plin/web/favicon.svg": "644",
        "share/plin/systemd/plin.service": "644",
        "share/plin/docs/README.md": "644",
        "share/plin/docs/CHANGELOG.md": "644",
        "share/plin/docs/CONTRIBUTING.md": "644",
        "share/plin/docs/LICENSE": "644",
        "share/plin/docs/NOTICE": "644",
        "share/plin/legal/NOTICES.txt": "644",
        "share/plin/legal/SBOM.json": "644",
        "share/plin/legal/license-inventory.json": "644",
    }
    binaries = ["bin/plin", "bin/plind", "bin/plin-feed-sign"]
    allowed_dirs = {
        "", "bin", "lib", "lib/plin", "lib/plin/web", "lib/plin/web/assets",
        "share", "share/plin", "share/plin/systemd", "share/plin/docs", "share/plin/legal",
    }
    legal_dir = root / "share/plin/legal"
elif mode == "deb":
    web_root = root / "usr/lib/plin/web"
    unit = root / "usr/lib/systemd/user/plin.service"
    expected = {
        "usr/bin/plin": "755",
        "usr/bin/plind": "755",
        "usr/bin/plin-feed-sign": "755",
        "usr/lib/plin/web/index.html": "644",
        "usr/lib/plin/web/favicon.svg": "644",
        "usr/lib/systemd/user/plin.service": "644",
        "usr/share/doc/plin/README.md": "644",
        "usr/share/doc/plin/CHANGELOG.md": "644",
        "usr/share/doc/plin/CONTRIBUTING.md": "644",
        "usr/share/doc/plin/LICENSE": "644",
        "usr/share/doc/plin/NOTICE": "644",
        "usr/share/doc/plin/copyright": "644",
        "usr/share/doc/plin/NOTICES.txt": "644",
        "usr/share/doc/plin/SBOM.json": "644",
        "usr/share/doc/plin/license-inventory.json": "644",
    }
    binaries = ["usr/bin/plin", "usr/bin/plind", "usr/bin/plin-feed-sign"]
    allowed_dirs = {
        "", "usr", "usr/bin", "usr/lib", "usr/lib/plin", "usr/lib/plin/web",
        "usr/lib/plin/web/assets", "usr/lib/systemd", "usr/lib/systemd/user",
        "usr/share", "usr/share/doc", "usr/share/doc/plin",
    }
    legal_dir = root / "usr/share/doc/plin"
elif mode == "web":
    web_root = root
    unit = None
    expected = {
        "index.html": "644",
        "favicon.svg": "644",
    }
    binaries = []
    allowed_dirs = {"", "assets"}
    legal_dir = None
else:
    raise SystemExit(f"unknown verification mode: {mode}")

if not root.is_dir():
    print(f"root directory missing: {root}", file=sys.stderr)
    raise SystemExit(1)

for rel, wanted_mode in expected.items():
    path = root / rel
    if not path.is_file():
        issues.append(f"missing expected file: {rel}")
        continue
    actual_mode = oct(path.stat().st_mode & 0o777)[2:].zfill(3)
    if actual_mode != wanted_mode:
        issues.append(f"{rel}: mode {actual_mode} != expected {wanted_mode}")

for rel in binaries:
    path = root / rel
    if path.is_file():
        if not path.read_bytes().startswith(b"\x7fELF"):
            issues.append(f"{rel}: not an ELF binary")

# Every regular file must be an expected file or an allowed web asset.
for path in sorted(root.rglob("*")):
    if path.is_symlink():
        issues.append(f"symlink present: {path.relative_to(root)}")
        continue
    rel = path.relative_to(root).as_posix()
    if path.is_dir():
        if rel not in allowed_dirs:
            issues.append(f"unexpected directory: {rel}")
        continue
    if not path.is_file():
        issues.append(f"special file present: {rel}")
        continue
    if rel in expected:
        continue
    web_prefix = web_root.relative_to(root).as_posix()
    if web_prefix == ".":
        in_web = True
        web_rel = rel
    else:
        in_web = rel.startswith(web_prefix + "/")
        web_rel = rel[len(web_prefix) + 1:] if in_web else ""
    if in_web and (web_rel == "index.html" or web_rel == "favicon.svg" or
                   re.fullmatch(r"assets/[A-Za-z0-9._-]+", web_rel)):
        if path.suffix.lower() not in ALLOWED_WEB_SUFFIXES:
            issues.append(f"web asset has disallowed suffix: {rel}")
        if oct(path.stat().st_mode & 0o777)[2:].zfill(3) != "644":
            issues.append(f"web asset is not mode 0644: {rel}")
        continue
    issues.append(f"unexpected file outside allowlist: {rel}")

# Web bundle reference/placeholder checks.
index = web_root / "index.html"
if not index.is_file():
    issues.append("web index.html missing")
else:
    html = index.read_text(encoding="utf-8")
    if '<meta name="plin-session" content="__PLIN_TOKEN__">' not in html:
        issues.append("web index.html missing plind session placeholder")
    if re.search(r"<script[^>]*>\s*[^<\s]", html):
        issues.append("web index.html contains inline script")
    if re.search(r"<style| style=", html):
        issues.append("web index.html contains inline style")
    refs = re.findall(r'(?:src|href)\s*=\s*["\']([^"\']+)["\']', html)
    asset_refs = []
    for ref in refs:
        if re.match(r"^(?:https?:)?//", ref):
            issues.append(f"web index.html references external URL: {ref}")
            continue
        if ref.startswith("/"):
            rel_ref = ref.lstrip("/")
            target = web_root / rel_ref
            if not target.is_file():
                issues.append(f"web index.html references missing asset: {ref}")
            if rel_ref.startswith("assets/"):
                asset_refs.append(rel_ref)
        elif ref.startswith("./"):
            target = web_root / ref[2:]
            if not target.is_file():
                issues.append(f"web index.html references missing asset: {ref}")
    hashed_js = [ref for ref in asset_refs if re.search(r"-[A-Za-z0-9_-]+\.js$", ref)]
    hashed_css = [ref for ref in asset_refs if re.search(r"-[A-Za-z0-9_-]+\.css$", ref)]
    if not hashed_js:
        issues.append("web index.html does not reference a hashed JS asset")
    if not hashed_css:
        issues.append("web index.html does not reference a hashed CSS asset")
    if not (web_root / "favicon.svg").is_file():
        issues.append("web favicon.svg missing")

# No source maps inside the web tree.
for path in web_root.rglob("*"):
    if path.is_file() and (path.name.endswith(".map") or path.name.endswith(".sourcemap")):
        issues.append(f"source map present in web bundle: {path.relative_to(root)}")

# Unit file smoke for packaged layouts.
if unit is not None:
    if not unit.is_file():
        issues.append(f"missing packaged systemd unit: {unit.relative_to(root)}")
    else:
        text = unit.read_text(encoding="utf-8")
        for needle in ("[Unit]", "[Service]", "ExecStart=/usr/bin/plind", "Restart=on-failure", "WantedBy=default.target"):
            if needle not in text:
                issues.append(f"systemd unit missing expected content: {needle}")

# Legal artifact presence (JSON contents are checked separately).
if legal_dir is not None:
    for name in ("NOTICES.txt", "SBOM.json", "license-inventory.json"):
        if not (legal_dir / name).is_file():
            issues.append(f"missing legal file: {(legal_dir / name).relative_to(root)}")

if issues:
    for issue in issues:
        print(issue, file=sys.stderr)
    raise SystemExit(1)
print(f"layout ok ({mode}, {version})")
PY
}

# Reject forbidden files, secrets/private-key material, and fixture keys.
scan_forbidden() {
  local root="$1"
  python3 - "${root}" "${REPO_ROOT}" <<'PY'
import json
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
repo = pathlib.Path(sys.argv[2])
issues = []

FORBIDDEN_DIR_NAMES = {
    ".git", "node_modules", "target", "coverage", "__pycache__", ".cache",
    "staging", "fixtures", "keys", ".venv", "venv",
}
FORBIDDEN_SUFFIXES = {
    ".key", ".pem", ".p12", ".pfx", ".vpx", ".vpt", ".directb2s", ".rom",
    ".zip", ".tar", ".gz", ".tgz", ".bz2", ".xz", ".7z", ".rar", ".deb",
    ".rpm", ".appimage", ".flatpak", ".vpxz", ".map", ".sourcemap", ".env",
    ".log", ".tmp", ".temp", ".pyc", ".pyo", ".class", ".jar", ".dll",
    ".exe", ".bat", ".vbs", ".cmd", ".ps1", ".sh", ".py", ".pl", ".rb",
    ".priv", ".seed",
}
FORBIDDEN_NAMES = {"id_rsa", "id_ed25519", ".env"}

fixture_secrets = []
keys_dir = repo / "feed/fixtures/keys"
if keys_dir.is_dir():
    for key_path in sorted(keys_dir.glob("*.json")):
        try:
            data = json.loads(key_path.read_text(encoding="utf-8"))
        except Exception:
            continue
        if data.get("test_only") is True:
            for field in ("private_key", "seed"):
                value = data.get(field)
                if isinstance(value, str) and len(value) >= 16:
                    fixture_secrets.append(value.encode("ascii"))

all_secret_markers = fixture_secrets + [
    b"plin-feed-2026-01.key",
    b"test-feed-key-2026",
    b"test-key-2026",
]
pem_re = re.compile(rb"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----")
private_json_re = re.compile(rb'"(?:private_key|seed)"\s*:')
test_true_re = re.compile(rb'"test_only"\s*:\s*true')

def rel(path: pathlib.Path) -> str:
    return path.relative_to(root).as_posix()

for path in sorted(root.rglob("*")):
    if path.is_symlink():
        issues.append(f"symlink present: {rel(path)}")
        continue
    name = path.name
    lower_name = name.lower()
    if path.is_dir():
        if name in FORBIDDEN_DIR_NAMES:
            issues.append(f"forbidden directory: {rel(path)}")
        continue
    if not path.is_file():
        issues.append(f"special file: {rel(path)}")
        continue
    rel_path = rel(path)
    if name in FORBIDDEN_NAMES or lower_name.startswith(".env"):
        issues.append(f"forbidden filename: {rel_path}")
    suffix = path.suffix.lower()
    if suffix in FORBIDDEN_SUFFIXES:
        issues.append(f"forbidden extension {suffix}: {rel_path}")
    if re.match(r"(?i).*test-key-2026.*", name) or re.match(r"(?i).*\.key\.json$", name):
        issues.append(f"test/fixture key filename: {rel_path}")

    data = path.read_bytes()
    is_elf = data.startswith(b"\x7fELF")
    for marker in all_secret_markers:
        if marker and marker in data:
            issues.append(f"secret/private-key or test-key marker present: {rel_path}")
            break
    if pem_re.search(data):
        issues.append(f"PEM private-key marker present: {rel_path}")
    if not is_elf:
        if private_json_re.search(data):
            issues.append(f"private_key/seed JSON field present: {rel_path}")
        if test_true_re.search(data):
            issues.append(f"test_only=true key marker present: {rel_path}")

if issues:
    for issue in issues:
        print(issue, file=sys.stderr)
    raise SystemExit(1)
print("no forbidden files or secret markers")
PY
}

# Reject external CDN URLs and asset references in web files.
check_web_urls() {
  local web_root="$1"
  python3 - "${web_root}" <<'PY'
import pathlib
import re
import sys

web_root = pathlib.Path(sys.argv[1])
issues = []
cdn_re = re.compile(
    r"(?i)https?://(?:[a-z0-9-]+\.)*(?:cdn\.[a-z0-9.-]+|unpkg\.com|cdn\.jsdelivr\.net|"
    r"cdnjs\.cloudflare\.com|fonts\.googleapis\.com|fonts\.gstatic\.com|"
    r"ajax\.googleapis\.com|googleapis\.com|gstatic\.com|cloudflare\.com)"
)
html_css_external_re = re.compile(
    r"(?i)(?:(?:src|href)\s*=\s*[\"']\s*(?:https?:)?//|"
    r"url\(\s*[\"']?\s*(?:https?:)?//|@import\s+(?:url\()?\s*[\"']?\s*(?:https?:)?//)"
)
for path in sorted(web_root.rglob("*")):
    if not path.is_file():
        continue
    rel = path.relative_to(web_root).as_posix()
    if path.suffix.lower() not in {".html", ".css", ".js", ".svg"}:
        continue
    text = path.read_text(encoding="utf-8", errors="ignore")
    if cdn_re.search(text):
        issues.append(f"external CDN URL referenced in {rel}")
    if path.suffix.lower() in {".html", ".css"} and html_css_external_re.search(text):
        issues.append(f"external asset reference in {rel}")
if issues:
    for issue in issues:
        print(issue, file=sys.stderr)
    raise SystemExit(1)
print("no external CDN/asset URLs")
PY
}

# Validate packaged systemd unit, notices, SBOM, and license inventory.
check_legal() {
  local unit_file="$1"
  local legal_dir="$2"
  local copyright_file="${3:-}"
  python3 - "${unit_file}" "${legal_dir}" "${copyright_file}" <<'PY'
import json
import pathlib
import sys

unit_file = pathlib.Path(sys.argv[1])
legal_dir = pathlib.Path(sys.argv[2])
copyright_file = sys.argv[3]
issues = []

if not unit_file.is_file():
    issues.append(f"missing systemd unit: {unit_file}")
else:
    unit = unit_file.read_text(encoding="utf-8")
    for needle in (
        "[Unit]",
        "[Service]",
        "ExecStart=/usr/bin/plind",
        "Restart=on-failure",
        "WantedBy=default.target",
    ):
        if needle not in unit:
            issues.append(f"unit missing {needle!r}")
    if "flatpak-spawn" in unit or "--host" in unit:
        issues.append("unit contains unexpected host escape")

notices_path = legal_dir / "NOTICES.txt"
sbom_path = legal_dir / "SBOM.json"
inventory_path = legal_dir / "license-inventory.json"

if not notices_path.is_file():
    issues.append("NOTICES.txt missing")
else:
    notices = notices_path.read_text(encoding="utf-8")
    for needle in (
        "GPL-3.0-or-later",
        "NOT A COMPLETED LEGAL AUDIT",
        "VG-6",
        "base64",
        "svelte",
        "VPinFE",
    ):
        if needle not in notices:
            issues.append(f"NOTICES.txt missing expected content: {needle}")

if not sbom_path.is_file():
    issues.append("SBOM.json missing")
else:
    try:
        sbom = json.loads(sbom_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        issues.append(f"SBOM.json is not valid JSON: {exc}")
        sbom = None
    if isinstance(sbom, dict):
        if sbom.get("bomFormat") != "CycloneDX":
            issues.append("SBOM bomFormat is not CycloneDX")
        if not isinstance(sbom.get("specVersion"), str):
            issues.append("SBOM specVersion missing")
        if not isinstance(sbom.get("version"), int):
            issues.append("SBOM version missing/not integer")
        metadata = sbom.get("metadata")
        if not isinstance(metadata, dict):
            issues.append("SBOM metadata missing")
        else:
            component = metadata.get("component")
            if not isinstance(component, dict):
                issues.append("SBOM metadata.component missing")
            else:
                if not component.get("name") or not component.get("version"):
                    issues.append("SBOM metadata.component missing name/version")
                if not component.get("licenses"):
                    issues.append("SBOM metadata.component missing license")
            properties = metadata.get("properties")
            if not isinstance(properties, list):
                issues.append("SBOM metadata.properties missing")
            else:
                prop_map = {
                    p.get("name"): p.get("value")
                    for p in properties
                    if isinstance(p, dict)
                }
                if prop_map.get("plin:inventory-status") != "walking-skeleton-pending-VG-6-legal-audit":
                    issues.append("SBOM missing walking-skeleton pending VG-6 inventory status")
                note = str(prop_map.get("plin:note", ""))
                if "not a completed legal audit" not in note.lower():
                    issues.append("SBOM note does not state it is not a completed legal audit")
        components = sbom.get("components")
        if not isinstance(components, list) or not components:
            issues.append("SBOM components list missing/empty")
        else:
            found_base64 = False
            found_svelte = False
            found_workspace_license = False
            unknown_count = 0
            for component in components:
                if not isinstance(component, dict):
                    issues.append("SBOM contains non-object component")
                    continue
                if not component.get("name") or not component.get("version"):
                    issues.append("SBOM component missing name/version")
                licenses = component.get("licenses")
                if not isinstance(licenses, list) or not licenses:
                    issues.append(f"SBOM component missing licenses: {component.get('name')}")
                    continue
                expressions = []
                for entry in licenses:
                    if isinstance(entry, dict):
                        if isinstance(entry.get("expression"), str):
                            expressions.append(entry["expression"])
                        elif isinstance(entry.get("license"), dict) and entry["license"].get("id"):
                            expressions.append(entry["license"]["id"])
                if not expressions or any(not expr.strip() for expr in expressions):
                    issues.append(f"SBOM component has empty license expression: {component.get('name')}")
                if "NOASSERTION" in expressions:
                    unknown_count += 1
                name = component.get("name")
                props = {}
                for prop in component.get("properties", []):
                    if isinstance(prop, dict):
                        props[prop.get("name")] = prop.get("value")
                if name == "base64":
                    found_base64 = True
                    props_text = props
                    if not component.get("hashes"):
                        issues.append("SBOM base64 component missing checksum hash")
                    if "plin:source" not in props_text:
                        issues.append("SBOM base64 component missing source property")
                if name == "svelte" and component.get("version") == "5.61.1":
                    found_svelte = True
                if name == "plin-core" and "GPL-3.0-or-later" in expressions:
                    found_workspace_license = True
            if not found_base64:
                issues.append("SBOM missing base64 component with checksum/source")
            if not found_svelte:
                issues.append("SBOM missing direct web package svelte")
            if not found_workspace_license:
                issues.append("SBOM missing GPL-3.0-or-later workspace component plin-core")
            if unknown_count == 0:
                issues.append("SBOM has no NOASSERTION transitive components (unexpected)")

if not inventory_path.is_file():
    issues.append("license-inventory.json missing")
else:
    try:
        inventory = json.loads(inventory_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        issues.append(f"license-inventory.json is not valid JSON: {exc}")
        inventory = None
    if isinstance(inventory, dict):
        if inventory.get("schema") != "plin-license-inventory-v1":
            issues.append("license inventory schema unexpected")
        if inventory.get("status") != "walking-skeleton-pending-VG-6-legal-audit":
            issues.append("license inventory status unexpected")
        product = inventory.get("product")
        if not isinstance(product, dict) or product.get("license") != "GPL-3.0-or-later":
            issues.append("license inventory product license unexpected")
        audit = inventory.get("audit")
        if not isinstance(audit, dict) or audit.get("status") != "not-completed":
            issues.append("license inventory audit status must be not-completed")

if copyright_file:
    path = pathlib.Path(copyright_file)
    if not path.is_file():
        issues.append("Debian copyright file missing")
    else:
        text = path.read_text(encoding="utf-8")
        for needle in ("Format:", "Source: https://github.com/gnuton/Plin", "GPL-3.0-or-later"):
            if needle not in text:
                issues.append(f"Debian copyright missing {needle!r}")

if issues:
    for issue in issues:
        print(issue, file=sys.stderr)
    raise SystemExit(1)
print("unit/notices/SBOM/license inventory ok")
PY
}

# Validate release-manifest.json hashes/sizes against actual artifact files.
check_manifest() {
  python3 - "${MANIFEST_PATH}" "${OUT}" "${VERSION}" "${DEBIAN_VERSION}" \
    "${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" <<'PY'
import hashlib
import json
import pathlib
import sys

manifest_path = pathlib.Path(sys.argv[1])
out = pathlib.Path(sys.argv[2])
version, debian_version, tarball_name, deb_name, web_name = sys.argv[3:8]
issues = []
if not manifest_path.is_file():
    print("release-manifest.json missing", file=sys.stderr)
    raise SystemExit(1)
try:
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
except json.JSONDecodeError as exc:
    print(f"release-manifest.json invalid JSON: {exc}", file=sys.stderr)
    raise SystemExit(1)
if manifest.get("schema") != "plin-release-manifest-v1":
    issues.append("manifest schema unexpected")
if manifest.get("product") != "plin":
    issues.append("manifest product unexpected")
if manifest.get("version") != version:
    issues.append("manifest version mismatch")
if manifest.get("debian_version") != debian_version:
    issues.append("manifest debian_version mismatch")
if manifest.get("architecture") != "amd64":
    issues.append("manifest architecture mismatch")
if manifest.get("checksums_file") != "SHA256SUMS":
    issues.append("manifest checksums_file mismatch")
if not isinstance(manifest.get("source_date_epoch"), int):
    issues.append("manifest source_date_epoch missing/not integer")
commit = manifest.get("commit")
if commit is not None and not isinstance(commit, str):
    issues.append("manifest commit must be string or null")
files = manifest.get("files")
if not isinstance(files, list):
    issues.append("manifest files list missing")
    files = []
seen_names = []
for entry in files:
    if not isinstance(entry, dict):
        issues.append("manifest files entry not object")
        continue
    name = entry.get("name")
    if not isinstance(name, str):
        issues.append("manifest files entry missing name")
        continue
    seen_names.append(name)
    path = out / name
    if not path.is_file():
        issues.append(f"manifest references missing output file: {name}")
        continue
    data = path.read_bytes()
    if entry.get("size") != len(data):
        issues.append(f"manifest size mismatch for {name}")
    if entry.get("sha256") != hashlib.sha256(data).hexdigest():
        issues.append(f"manifest sha256 mismatch for {name}")
expected_names = sorted([tarball_name, deb_name, web_name])
if sorted(seen_names) != expected_names:
    issues.append("manifest files do not match expected artifacts")
legal = manifest.get("legal")
if not isinstance(legal, dict):
    issues.append("manifest legal block missing")
elif legal.get("status") != "walking-skeleton-pending-VG-6-legal-audit":
    issues.append("manifest legal status unexpected")
if issues:
    for issue in issues:
        print(issue, file=sys.stderr)
    raise SystemExit(1)
print("manifest hashes/sizes ok")
PY
}

run_binary_smoke() {
  local prefix="$1"
  local plin="$2"
  local plind="$3"
  local signer="$4"
  local envroot="$TMP_WORK/smoke-${prefix}"
  mkdir -p "${envroot}/config" "${envroot}/data" "${envroot}/state" "${envroot}/run"
  chmod 0700 "${envroot}/run"
  export XDG_CONFIG_HOME="${envroot}/config"
  export XDG_DATA_HOME="${envroot}/data"
  export XDG_STATE_HOME="${envroot}/state"
  export XDG_RUNTIME_DIR="${envroot}/run"

  local out
  if out="$("${plin}" --version 2>&1)" && [ "${out}" = "plin ${VERSION}" ]; then
    pass "extracted plin --version -> ${out}"
  else
    fail "extracted plin --version failed: ${out:-no output}"
  fi
  if out="$("${plind}" --version 2>&1)" && [ "${out}" = "plind ${VERSION}" ]; then
    pass "extracted plind --version -> ${out}"
  else
    fail "extracted plind --version failed: ${out:-no output}"
  fi
  if out="$("${plind}" --help 2>&1)" && printf '%s\n' "${out}" | grep -q 'Plin loopback daemon'; then
    pass "extracted plind --help works"
  else
    fail "extracted plind --help failed"
  fi
  if out="$("${plin}" validate-config "${REPO_ROOT}/config/examples/cabinet.toml" 2>&1)" \
    && printf '%s\n' "${out}" | grep -q 'Valid schema-1 configuration'; then
    pass "extracted plin validates config/examples/cabinet.toml"
  else
    fail "extracted plin validate-config failed: ${out:-no output}"
  fi
  if [ -x "${signer}" ]; then
    local rc=0
    out="$("${signer}" 2>&1)" || rc=$?
    if [ "${rc}" -ne 0 ] && printf '%s\n' "${out}" | grep -q '^usage: plin-feed-sign'; then
      pass "extracted plin-feed-sign prints usage without an embedded key"
    else
      fail "extracted plin-feed-sign usage check failed (rc=${rc})"
    fi
  else
    fail "extracted plin-feed-sign missing or not executable"
  fi
  unset XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_RUNTIME_DIR
}

section "tarball: ${TARBALL_NAME}"
if [ ! -f "${TARBALL_PATH}" ]; then
  fail "artifact missing: ${TARBALL_PATH}"
else
  pass "artifact present"
  TAR_ROOT="${TMP_WORK}/tarball-root"
  mkdir -p "${TAR_ROOT}"
  if tar -xzf "${TARBALL_PATH}" -C "${TAR_ROOT}" >/dev/null 2>&1; then
    pass "extracts cleanly"
    extracted=1
  else
    fail "tar extraction failed"
    extracted=0
  fi
  if tar -tzf "${TARBALL_PATH}" | grep -Eq '(^/|(^|/)\.\.(/|$))'; then
    fail "archive contains absolute or traversal path"
  else
    pass "archive paths are relative without traversal"
  fi
  if [ "${extracted}" -eq 1 ]; then
    if out="$(verify_layout "${TAR_ROOT}" portable "${VERSION}" 2>&1)"; then
      pass "expected files, modes, web placeholder/assets, systemd unit"
    else
      fail "layout check: ${out}"
    fi
    run_binary_smoke "tarball" \
      "${TAR_ROOT}/bin/plin" \
      "${TAR_ROOT}/bin/plind" \
      "${TAR_ROOT}/bin/plin-feed-sign"
    if out="$(check_legal "${TAR_ROOT}/share/plin/systemd/plin.service" "${TAR_ROOT}/share/plin/legal" 2>&1)"; then
      pass "notices/SBOM JSON parse and legal status"
    else
      fail "legal check: ${out}"
    fi
    if out="$(check_web_urls "${TAR_ROOT}/lib/plin/web" 2>&1)"; then
      pass "web bundle has no external CDN URLs"
    else
      fail "web URL check: ${out}"
    fi
    if out="$(scan_forbidden "${TAR_ROOT}" 2>&1)"; then
      pass "forbidden files/secret markers scan clean"
    else
      fail "forbidden files/secret scan: ${out}"
    fi
  fi
fi

section "deb: ${DEB_NAME}"
if [ ! -f "${DEB_PATH}" ]; then
  fail "artifact missing: ${DEB_PATH}"
else
  pass "artifact present"
  if dpkg-deb --info "${DEB_PATH}" >/dev/null 2>&1; then
    pass "dpkg-deb --info succeeds"
  else
    fail "dpkg-deb --info failed"
  fi
  if dpkg-deb -c "${DEB_PATH}" >/dev/null 2>&1; then
    pass "dpkg-deb -c succeeds"
  else
    fail "dpkg-deb -c failed"
  fi

  package="$(dpkg-deb -f "${DEB_PATH}" Package 2>/dev/null || true)"
  deb_version="$(dpkg-deb -f "${DEB_PATH}" Version 2>/dev/null || true)"
  arch="$(dpkg-deb -f "${DEB_PATH}" Architecture 2>/dev/null || true)"
  section_field="$(dpkg-deb -f "${DEB_PATH}" Section 2>/dev/null || true)"
  priority="$(dpkg-deb -f "${DEB_PATH}" Priority 2>/dev/null || true)"
  maintainer="$(dpkg-deb -f "${DEB_PATH}" Maintainer 2>/dev/null || true)"
  homepage="$(dpkg-deb -f "${DEB_PATH}" Homepage 2>/dev/null || true)"
  depends="$(dpkg-deb -f "${DEB_PATH}" Depends 2>/dev/null || true)"
  description="$(dpkg-deb -f "${DEB_PATH}" Description 2>/dev/null || true)"
  control_issues=()
  [ "${package}" = "plin" ] || control_issues+=("Package=${package}")
  [ "${deb_version}" = "${DEBIAN_VERSION}" ] || control_issues+=("Version=${deb_version} expected ${DEBIAN_VERSION}")
  [ "${arch}" = "amd64" ] || control_issues+=("Architecture=${arch}")
  case "${section_field}" in
    games|otherosfs) : ;;
    *) control_issues+=("Section=${section_field}") ;;
  esac
  [ "${priority}" = "optional" ] || control_issues+=("Priority=${priority}")
  [ -n "${maintainer}" ] || control_issues+=("Maintainer missing")
  [ "${homepage}" = "https://github.com/gnuton/Plin" ] || control_issues+=("Homepage=${homepage}")
  printf '%s' "${depends}" | grep -q 'libc6' || control_issues+=("Depends missing libc6: ${depends}")
  printf '%s' "${depends}" | grep -q 'libgcc-s1' || control_issues+=("Depends missing libgcc-s1: ${depends}")
  [ -n "${description}" ] || control_issues+=("Description missing")
  if [ "${#control_issues[@]}" -eq 0 ]; then
    pass "control fields (version ${DEBIAN_VERSION}, arch amd64, depends libc6/libgcc-s1)"
  else
    fail "control fields: ${control_issues[*]}"
  fi

  DEB_ROOT="${TMP_WORK}/deb-root"
  mkdir -p "${DEB_ROOT}"
  if dpkg-deb -x "${DEB_PATH}" "${DEB_ROOT}" >/dev/null 2>&1; then
    pass "extracts into temporary prefix"
    extracted_deb=1
  else
    fail "dpkg-deb -x failed"
    extracted_deb=0
  fi
  if [ "${extracted_deb}" -eq 1 ]; then
    if out="$(verify_layout "${DEB_ROOT}" deb "${VERSION}" 2>&1)"; then
      pass "expected files, modes, web placeholder/assets, unit, docs/legal"
    else
      fail "layout check: ${out}"
    fi
    run_binary_smoke "deb" \
      "${DEB_ROOT}/usr/bin/plin" \
      "${DEB_ROOT}/usr/bin/plind" \
      "${DEB_ROOT}/usr/bin/plin-feed-sign"
    if out="$(check_legal "${DEB_ROOT}/usr/lib/systemd/user/plin.service" \
      "${DEB_ROOT}/usr/share/doc/plin" \
      "${DEB_ROOT}/usr/share/doc/plin/copyright" 2>&1)"; then
      pass "notices/SBOM JSON parse, unit, copyright and legal status"
    else
      fail "legal check: ${out}"
    fi
    if out="$(check_web_urls "${DEB_ROOT}/usr/lib/plin/web" 2>&1)"; then
      pass "web bundle has no external CDN URLs"
    else
      fail "web URL check: ${out}"
    fi
    if out="$(scan_forbidden "${DEB_ROOT}" 2>&1)"; then
      pass "forbidden files/secret markers scan clean"
    else
      fail "forbidden files/secret scan: ${out}"
    fi
  fi
fi

section "web bundle: ${WEB_NAME}"
if [ ! -f "${WEB_PATH}" ]; then
  fail "artifact missing: ${WEB_PATH}"
else
  pass "artifact present"
  WEB_ROOT="${TMP_WORK}/web-root"
  mkdir -p "${WEB_ROOT}"
  if tar -xzf "${WEB_PATH}" -C "${WEB_ROOT}" >/dev/null 2>&1; then
    pass "extracts cleanly"
    extracted_web=1
  else
    fail "tar extraction failed"
    extracted_web=0
  fi
  if tar -tzf "${WEB_PATH}" | grep -Eq '(^/|(^|/)\.\.(/|$))'; then
    fail "archive contains absolute or traversal path"
  else
    pass "archive paths are relative without traversal"
  fi
  if [ "${extracted_web}" -eq 1 ]; then
    if out="$(verify_layout "${WEB_ROOT}" web "${VERSION}" 2>&1)"; then
      pass "index placeholder, hashed assets referenced, allowlisted web files"
    else
      fail "layout check: ${out}"
    fi
    if out="$(check_web_urls "${WEB_ROOT}" 2>&1)"; then
      pass "no external CDN URLs"
    else
      fail "web URL check: ${out}"
    fi
    if out="$(scan_forbidden "${WEB_ROOT}" 2>&1)"; then
      pass "forbidden files/secret markers scan clean (no source maps/secrets)"
    else
      fail "forbidden files/secret scan: ${out}"
    fi
  fi
fi

section "checksums: SHA256SUMS"
if [ ! -f "${SUMS_PATH}" ]; then
  fail "SHA256SUMS missing"
else
  pass "SHA256SUMS present"
  if out="$(python3 - "${SUMS_PATH}" "${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" 2>&1 <<'PY'
import pathlib
import re
import sys

sums_path = pathlib.Path(sys.argv[1])
expected = {sys.argv[2], sys.argv[3], sys.argv[4], "release-manifest.json"}
issues = []
try:
    text = sums_path.read_text(encoding="utf-8")
except UnicodeDecodeError as exc:
    print(f"SHA256SUMS is not valid UTF-8: {exc}")
    raise SystemExit(1)
if not text.endswith("\n") or text == "":
    issues.append("file must be non-empty and end with a newline")
lines = text.split("\n")
if lines and lines[-1] == "":
    lines.pop()
line_re = re.compile(r"^([0-9a-f]{64})  (\S+)$")
seen = {}
for number, line in enumerate(lines, 1):
    match = line_re.fullmatch(line)
    if match is None:
        issues.append(f"line {number} is not '<64 lowercase hex>  <artifact>': {line!r}")
        continue
    digest, name = match.groups()
    if name in seen:
        issues.append(f"duplicate entry for {name}")
    else:
        seen[name] = digest
    if name not in expected:
        issues.append(f"unexpected entry: {name}")
missing = sorted(expected - set(seen))
if missing:
    issues.append("missing entries: " + ", ".join(missing))
if len(lines) != len(expected):
    issues.append(f"expected exactly {len(expected)} lines, found {len(lines)}")
if issues:
    for issue in issues:
        print(issue)
    raise SystemExit(1)
print("exact expected artifact lines present (no missing/extra/duplicate entries)")
PY
)"; then
    pass "SHA256SUMS contains exactly the expected artifact lines (${out})"
  else
    fail "SHA256SUMS format/coverage invalid: ${out}"
  fi
  if out="$(cd "${OUT}" && sha256sum -c --strict SHA256SUMS 2>&1)"; then
    pass "sha256sum -c --strict passes"
  else
    fail "sha256sum -c failed: ${out}"
  fi
fi

section "manifest: release-manifest.json"
if out="$(check_manifest 2>&1)"; then
  pass "schema, version, hashes and sizes match actual artifacts"
else
  fail "release manifest check: ${out}"
fi

echo
if [ "${FAIL_COUNT}" -ne 0 ]; then
  echo "package-loop: FAILED (${PASS_COUNT} passed, ${FAIL_COUNT} failed)" >&2
  exit 1
fi
echo "package-loop: PASS (${PASS_COUNT} passed, 0 failed) for ${OUT}"
