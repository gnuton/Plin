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
usage: build-release.sh [--out <dir>]

Builds the walking-skeleton release artifacts from the current checkout:
  - cargo release binaries (plin, plind, plin-feed-sign)
  - production web bundle (locked pnpm install + build)
  - offline NOTICES.txt / SBOM.json / license-inventory.json
  - portable tarball, Debian .deb, web-only archive
  - release-manifest.json and SHA256SUMS

Default output directory: dist/ (relative paths are resolved from repo root;
dist/ is gitignored). Real VPX runtime, VPinFE/Chromium, Flatpak, and AppImage
artifacts are deferred to VG-1/VG-3/VG-4 and are not built here.
EOF
}

OUT_ARG="dist"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --out)
      [ "$#" -ge 2 ] || { echo "error: --out requires a directory" >&2; exit 2; }
      OUT_ARG="$2"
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

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || die "$1 is required for build-release.sh"
}

if [[ "${OUT_ARG}" != /* ]]; then
  OUT="${REPO_ROOT}/${OUT_ARG}"
else
  OUT="${OUT_ARG}"
fi
while [ "${OUT}" != "/" ] && [[ "${OUT}" == */ ]]; do
  OUT="${OUT%/}"
done
[ -n "${OUT}" ] || die "--out directory must not be empty"

require_cmd python3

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
if ! [[ "${VERSION}" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?$ ]]; then
  die "workspace version is not semver-like: ${VERSION}"
fi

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

if ! [[ "${DEBIAN_VERSION}" =~ ^[0-9A-Za-z.+~-]+$ ]]; then
  die "derived Debian version is invalid: ${DEBIAN_VERSION}"
fi

# GitHub Releases normalizes '~' in asset names to '.', which would break
# downloaded SHA256SUMS verification. Use a GitHub-safe artifact filename while
# keeping the Debian control Version (with '~') unchanged.
DEB_FILENAME_VERSION="${DEBIAN_VERSION//\~/.}"
TARBALL_NAME="plin-${VERSION}-linux-x86_64.tar.gz"
DEB_NAME="plin_${DEB_FILENAME_VERSION}_amd64.deb"
WEB_NAME="plin-web-${VERSION}.tar.gz"

# Output-directory contract:
# - OUT may be missing or an existing regular directory.
# - A file or symlink at OUT is rejected.
# - An existing OUT may contain only the exact five current-version artifact
#   names below (regular files). Any other entry is an error and is preserved;
#   unrelated files are never deleted.
# - New artifacts are staged separately and swapped in only after the whole
#   build succeeds.
validate_out_dir() {
  local dir="$1" entry name
  local -a unexpected=()
  if [ -L "${dir}" ]; then
    die "output path must not be a symlink: ${dir}; pass a regular directory path or remove the symlink manually"
  fi
  if [ -e "${dir}" ] && [ ! -d "${dir}" ]; then
    die "output path exists and is not a directory: ${dir}; choose an empty directory or remove the file manually"
  fi
  if [ -d "${dir}" ]; then
    while IFS= read -r -d '' entry; do
      name="$(basename -- "${entry}")"
      case "${name}" in
        "${TARBALL_NAME}"|"${DEB_NAME}"|"${WEB_NAME}"|"release-manifest.json"|"SHA256SUMS")
          if [ -L "${entry}" ] || [ ! -f "${entry}" ]; then
            die "output directory ${dir} contains a non-regular or symlink entry named '${name}': ${entry}; remove it manually"
          fi
          ;;
        *)
          unexpected+=("${name}")
          ;;
      esac
    done < <(find "${dir}" -mindepth 1 -maxdepth 1 -print0)
    if [ "${#unexpected[@]}" -gt 0 ]; then
      die "output directory ${dir} contains unexpected/stale entries: ${unexpected[*]}. Expected only current-version artifacts (${TARBALL_NAME}, ${DEB_NAME}, ${WEB_NAME}, release-manifest.json, SHA256SUMS); move/remove them manually or choose another --out directory"
    fi
  fi
}

validate_out_dir "${OUT}"

OUT_PARENT="$(dirname -- "${OUT}")"
OUT_BASE="$(basename -- "${OUT}")"
mkdir -p "${OUT_PARENT}"
OUT_PARENT="$(cd -- "${OUT_PARENT}" && pwd)"
OUT="${OUT_PARENT}/${OUT_BASE}"
validate_out_dir "${OUT}"

for cmd in cargo node pnpm tar gzip sha256sum dpkg-deb install find sort objdump readelf; do
  case "${cmd}" in
    objdump|readelf)
      if ! command -v objdump >/dev/null 2>&1 && ! command -v readelf >/dev/null 2>&1; then
        die "objdump or readelf is required to compute Debian libc dependency"
      fi
      ;;
    *)
      require_cmd "${cmd}"
      ;;
  esac
done

for required_file in rust/Cargo.toml rust/Cargo.lock web/package.json web/pnpm-lock.yaml \
  packaging/systemd/plin.service README.md CHANGELOG.md CONTRIBUTING.md LICENSE NOTICE \
  legal/license-inventory.json; do
  [ -f "${required_file}" ] || die "required input missing: ${required_file}"
done

if [ -n "${SOURCE_DATE_EPOCH:-}" ]; then
  EPOCH="${SOURCE_DATE_EPOCH}"
else
  EPOCH="$(git -C "${REPO_ROOT}" log -1 --format=%ct 2>/dev/null || echo 0)"
fi
if ! [[ "${EPOCH}" =~ ^[0-9]+$ ]]; then
  die "SOURCE_DATE_EPOCH / derived epoch must be a non-negative integer: ${EPOCH}"
fi
export SOURCE_DATE_EPOCH="${EPOCH}"
COMMIT="$(git -C "${REPO_ROOT}" rev-parse HEAD 2>/dev/null || true)"
umask 022

echo "build-release: version ${VERSION} (Debian ${DEBIAN_VERSION}, epoch ${EPOCH})"

node_major="$(node -p 'process.versions.node.split(".")[0]')"
if [ "${node_major}" != "22" ]; then
  die "Node 22 is required (web/.node-version); found $(node --version)"
fi

# 1) Release binaries (pinned lockfile and toolchain).
cargo build --manifest-path rust/Cargo.toml --locked --release --bins
BIN_DIR="${REPO_ROOT}/rust/target/release"
for bin in plin plind plin-feed-sign; do
  [ -x "${BIN_DIR}/${bin}" ] || die "release binary missing after cargo build: ${bin}"
done

# 2) Production web bundle matching release flow step 3.
web_lock_before="$(sha256sum web/pnpm-lock.yaml | awk '{print $1}')"
(
  cd "${REPO_ROOT}/web"
  pnpm install --frozen-lockfile
  pnpm run build
)
web_lock_after="$(sha256sum web/pnpm-lock.yaml | awk '{print $1}')"
if [ "${web_lock_before}" != "${web_lock_after}" ]; then
  die "web/pnpm-lock.yaml changed during the locked install/build"
fi
[ -f "${REPO_ROOT}/web/dist/index.html" ] || die "web production build did not produce web/dist/index.html"
if grep -q '<meta name="plin-session" content="__PLIN_TOKEN__">' "${REPO_ROOT}/web/dist/index.html"; then
  :
else
  die "web/dist/index.html is missing the plind session placeholder meta tag"
fi
if find "${REPO_ROOT}/web/dist" -type l | grep -q .; then
  die "web/dist must not contain symlinks"
fi
if find "${REPO_ROOT}/web/dist" -type f -name '*.map' | grep -q .; then
  die "web/dist must not contain source maps"
fi

# 3) Offline compliance artifacts from committed inventory and lockfiles.
# Keep this deterministic and independent of an externally set SOURCE_DATE_EPOCH
# so the generated legal/ files match what is committed.
env -u SOURCE_DATE_EPOCH bash "${SCRIPT_DIR}/generate-notices.sh"
for legal_file in NOTICES.txt SBOM.json license-inventory.json; do
  [ -f "${REPO_ROOT}/legal/${legal_file}" ] || die "missing generated legal artifact: legal/${legal_file}"
done

TMP_WORK=""
STAGE_OUT=""
BACKUP_OUT=""
cleanup() {
  [ -z "${TMP_WORK}" ] || rm -rf "${TMP_WORK}"
  [ -z "${STAGE_OUT}" ] || rm -rf "${STAGE_OUT}"
  [ -z "${BACKUP_OUT}" ] || rm -rf "${BACKUP_OUT}"
}
trap cleanup EXIT

TMP_WORK="$(mktemp -d "${TMPDIR:-/tmp}/plin-build-release.XXXXXX")"
STAGE_OUT="$(mktemp -d "${OUT_PARENT}/.plin-release-new.XXXXXX")"

STAGE_PORTABLE="${TMP_WORK}/portable"
STAGE_DEB="${TMP_WORK}/deb"
STAGE_WEB="${TMP_WORK}/web"
mkdir -p "${STAGE_PORTABLE}" "${STAGE_DEB}" "${STAGE_WEB}"

install_web_tree() {
  local dest="$1"
  mkdir -p "${dest}"
  cp -a "${REPO_ROOT}/web/dist/." "${dest}/"
  find "${dest}" -type d -exec chmod 0755 {} +
  find "${dest}" -type f -exec chmod 0644 {} +
}

touch_epoch() {
  local dir="$1"
  find "${dir}" -exec touch -h -d "@${EPOCH}" {} +
}

make_tar_gz() {
  local dest="$1"
  local root="$2"
  shift 2
  local tmp_tar="${TMP_WORK}/archive.tar"
  rm -f "${tmp_tar}"
  LC_ALL=C tar --sort=name --format=gnu --mtime="@${EPOCH}" \
    --owner=0 --group=0 --numeric-owner -C "${root}" -cf "${tmp_tar}" "$@"
  gzip -9n -c "${tmp_tar}" > "${dest}"
}

# Portable tarball staging root.
install -d -m 0755 \
  "${STAGE_PORTABLE}/bin" \
  "${STAGE_PORTABLE}/lib/plin/web" \
  "${STAGE_PORTABLE}/share/plin/systemd" \
  "${STAGE_PORTABLE}/share/plin/docs" \
  "${STAGE_PORTABLE}/share/plin/legal"
install -m 0755 "${BIN_DIR}/plin" "${STAGE_PORTABLE}/bin/plin"
install -m 0755 "${BIN_DIR}/plind" "${STAGE_PORTABLE}/bin/plind"
install -m 0755 "${BIN_DIR}/plin-feed-sign" "${STAGE_PORTABLE}/bin/plin-feed-sign"
install_web_tree "${STAGE_PORTABLE}/lib/plin/web"
install -m 0644 "${REPO_ROOT}/packaging/systemd/plin.service" \
  "${STAGE_PORTABLE}/share/plin/systemd/plin.service"
for doc in README.md CHANGELOG.md CONTRIBUTING.md LICENSE NOTICE; do
  install -m 0644 "${REPO_ROOT}/${doc}" "${STAGE_PORTABLE}/share/plin/docs/${doc}"
done
for legal_file in NOTICES.txt SBOM.json license-inventory.json; do
  install -m 0644 "${REPO_ROOT}/legal/${legal_file}" \
    "${STAGE_PORTABLE}/share/plin/legal/${legal_file}"
done

# Web-only archive staging root (top-level bundle files).
install_web_tree "${STAGE_WEB}"

# Debian package staging root.
install -d -m 0755 \
  "${STAGE_DEB}/DEBIAN" \
  "${STAGE_DEB}/usr/bin" \
  "${STAGE_DEB}/usr/lib/plin/web" \
  "${STAGE_DEB}/usr/lib/systemd/user" \
  "${STAGE_DEB}/usr/share/doc/plin"
install -m 0755 "${BIN_DIR}/plin" "${STAGE_DEB}/usr/bin/plin"
install -m 0755 "${BIN_DIR}/plind" "${STAGE_DEB}/usr/bin/plind"
install -m 0755 "${BIN_DIR}/plin-feed-sign" "${STAGE_DEB}/usr/bin/plin-feed-sign"
install_web_tree "${STAGE_DEB}/usr/lib/plin/web"
install -m 0644 "${REPO_ROOT}/packaging/systemd/plin.service" \
  "${STAGE_DEB}/usr/lib/systemd/user/plin.service"
for doc in README.md CHANGELOG.md CONTRIBUTING.md LICENSE NOTICE; do
  install -m 0644 "${REPO_ROOT}/${doc}" "${STAGE_DEB}/usr/share/doc/plin/${doc}"
done
for legal_file in NOTICES.txt SBOM.json license-inventory.json; do
  install -m 0644 "${REPO_ROOT}/legal/${legal_file}" \
    "${STAGE_DEB}/usr/share/doc/plin/${legal_file}"
done

cat > "${STAGE_DEB}/usr/share/doc/plin/copyright" <<'EOF'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Plin
Upstream-Contact: Plin contributors
Source: https://github.com/gnuton/Plin
Comment: Walking-skeleton package; see NOTICES.txt and SBOM.json in this
 directory, which are preliminary offline compliance artifacts pending the
 VG-6 legal audit and are not a completed legal audit.

Files: *
Copyright: 2026 Plin contributors
License: GPL-3.0-or-later
 This program is free software: you can redistribute it and/or modify it under
 the terms of the GNU General Public License as published by the Free Software
 Foundation, either version 3 of the License, or (at your option) any later
 version.
 .
 On Debian systems, the complete text of the GNU General Public License
 version 3 can be found in /usr/share/common-licenses/GPL-3, and the repository
 LICENSE file is installed at /usr/share/doc/plin/LICENSE.
EOF
chmod 0644 "${STAGE_DEB}/usr/share/doc/plin/copyright"

# Determine the highest GLIBC symbol version required by the shipped binaries
# for a truthful Debian libc6 dependency.
binary_max_glibc() {
  local binary="$1"
  local symbols=""
  if command -v objdump >/dev/null 2>&1; then
    symbols="$(objdump -T -- "${binary}")"
  elif command -v readelf >/dev/null 2>&1; then
    symbols="$(readelf --dyn-syms --wide -- "${binary}")"
  else
    return 0
  fi
  printf '%s\n' "${symbols}" \
    | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' \
    | sed 's/^GLIBC_//' \
    | sort -Vu \
    | tail -n 1 || true
}
MAX_GLIBC=""
for bin in plin plind plin-feed-sign; do
  candidate="$(binary_max_glibc "${BIN_DIR}/${bin}")"
  [ -n "${candidate}" ] || continue
  if [ -z "${MAX_GLIBC}" ] || [ "$(printf '%s\n%s\n' "${MAX_GLIBC}" "${candidate}" | sort -V | tail -n 1)" = "${candidate}" ]; then
    MAX_GLIBC="${candidate}"
  fi
done
if [ -z "${MAX_GLIBC}" ]; then
  MAX_GLIBC="2.35"
  echo "warning: could not read binary GLIBC versions; using libc6 floor 2.35 in control" >&2
fi
INSTALLED_SIZE="$(du -sk "${STAGE_DEB}/usr" | awk '{print $1}')"

cat > "${STAGE_DEB}/DEBIAN/control" <<EOF
Package: plin
Version: ${DEBIAN_VERSION}
Architecture: amd64
Maintainer: Plin contributors <maintainers@plin.invalid>
Installed-Size: ${INSTALLED_SIZE}
Depends: libc6 (>= ${MAX_GLIBC}), libgcc-s1
Section: games
Priority: optional
Homepage: https://github.com/gnuton/Plin
Description: Linux virtual pinball bundle (walking skeleton)
 Plin is a Linux virtual pinball bundle for Steam Deck, desktop Linux,
 and home pinball cabinets. This walking-skeleton package ships the plin
 CLI, plind loopback daemon, local control web UI, and offline feed
 signing helper. The native VPX runtime, VPinFE frontend, Flatpak, and
 AppImage channels are not built in this walking-skeleton slice.
EOF
chmod 0644 "${STAGE_DEB}/DEBIAN/control"

touch_epoch "${STAGE_PORTABLE}"
touch_epoch "${STAGE_WEB}"
touch_epoch "${STAGE_DEB}"

TARBALL_PATH="${STAGE_OUT}/${TARBALL_NAME}"
DEB_PATH="${STAGE_OUT}/${DEB_NAME}"
WEB_PATH="${STAGE_OUT}/${WEB_NAME}"
MANIFEST_PATH="${STAGE_OUT}/release-manifest.json"
SUMS_PATH="${STAGE_OUT}/SHA256SUMS"

make_tar_gz "${TARBALL_PATH}" "${STAGE_PORTABLE}" bin lib share

mapfile -t web_entries < <(cd "${STAGE_WEB}" && find . -mindepth 1 -maxdepth 1 -printf '%P\n' | LC_ALL=C sort)
if [ "${#web_entries[@]}" -eq 0 ]; then
  die "web staging root is empty"
fi
make_tar_gz "${WEB_PATH}" "${STAGE_WEB}" "${web_entries[@]}"

dpkg-deb --build --root-owner-group "${STAGE_DEB}" "${DEB_PATH}" >/dev/null
chmod 0644 "${TARBALL_PATH}" "${DEB_PATH}" "${WEB_PATH}"

python3 - "${STAGE_OUT}" "${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" \
  "${VERSION}" "${DEBIAN_VERSION}" "${COMMIT}" "${EPOCH}" "${MAX_GLIBC}" <<'PY'
import hashlib
import json
import pathlib
import sys

(
    out_dir,
    tarball_name,
    deb_name,
    web_name,
    version,
    debian_version,
    commit,
    epoch,
    max_glibc,
) = sys.argv[1:10]
out = pathlib.Path(out_dir)
files = []
for name in sorted((tarball_name, deb_name, web_name)):
    path = out / name
    data = path.read_bytes()
    files.append(
        {
            "name": name,
            "size": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
        }
    )
manifest = {
    "schema": "plin-release-manifest-v1",
    "product": "plin",
    "version": version,
    "debian_version": debian_version,
    "architecture": "amd64",
    "commit": commit if commit else None,
    "source_date_epoch": int(epoch),
    "deb_depends_libc6": f">= {max_glibc}",
    "files": files,
    "checksums_file": "SHA256SUMS",
    "legal": {
        "status": "walking-skeleton-pending-VG-6-legal-audit",
        "notices": "NOTICES.txt",
        "sbom": "SBOM.json",
        "license_inventory": "license-inventory.json",
        "paths": {
            "portable_tarball": "share/plin/legal/",
            "debian": "usr/share/doc/plin/",
        },
    },
    "note": (
        "Walking-skeleton release artifacts. Real VPX runtime, VPinFE/Chromium, "
        "Flatpak, and AppImage builds are deferred to VG-1/VG-3/VG-4; offline "
        "legal artifacts are preliminary and pending VG-6."
    ),
}
(out / "release-manifest.json").write_text(
    json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
    encoding="utf-8",
    newline="\n",
)
PY
chmod 0644 "${MANIFEST_PATH}"

(
  cd "${STAGE_OUT}"
  sha256sum "${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" "release-manifest.json" \
    | LC_ALL=C sort -k2 > SHA256SUMS
)
chmod 0644 "${SUMS_PATH}"

# Publish the staged five-file set only after every artifact and checksum was
# produced successfully. Existing current-version artifacts are moved aside
# first and restored if publishing fails, so failures do not leave a mixed
# old/new or partial set in OUT.
publish_staged_artifacts() {
  local -a names=("${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" "release-manifest.json" "SHA256SUMS")
  local -a moved_old=() moved_new=()
  local name

  validate_out_dir "${OUT}"

  if [ ! -d "${OUT}" ]; then
    mkdir -p "${OUT}"
    for name in "${names[@]}"; do
      if ! mv "${STAGE_OUT}/${name}" "${OUT}/${name}"; then
        for moved in "${moved_new[@]}"; do
          rm -f "${OUT}/${moved}"
        done
        rmdir "${OUT}" 2>/dev/null || true
        die "failed to publish artifacts into ${OUT}"
      fi
      moved_new+=("${name}")
    done
  else
    BACKUP_OUT="$(mktemp -d "${OUT_PARENT}/.plin-release-old.XXXXXX")"
    for name in "${names[@]}"; do
      if [ -e "${OUT}/${name}" ]; then
        if ! mv "${OUT}/${name}" "${BACKUP_OUT}/${name}"; then
          for moved in "${moved_old[@]}"; do
            mv "${BACKUP_OUT}/${moved}" "${OUT}/${moved}"
          done
          die "failed to move existing artifacts aside in ${OUT}; previous artifacts restored"
        fi
        moved_old+=("${name}")
      fi
    done
    for name in "${names[@]}"; do
      if ! mv "${STAGE_OUT}/${name}" "${OUT}/${name}"; then
        for moved in "${moved_new[@]}"; do
          rm -f "${OUT}/${moved}"
        done
        for moved in "${moved_old[@]}"; do
          mv "${BACKUP_OUT}/${moved}" "${OUT}/${moved}"
        done
        die "failed to install new artifacts into ${OUT}; previous artifacts restored"
      fi
      moved_new+=("${name}")
    done
    rm -rf "${BACKUP_OUT}"
    BACKUP_OUT=""
  fi

  rm -rf "${STAGE_OUT}"
  STAGE_OUT=""
}

publish_staged_artifacts

echo "build-release: artifacts in ${OUT}"
for artifact in "${TARBALL_NAME}" "${DEB_NAME}" "${WEB_NAME}" "release-manifest.json" "SHA256SUMS"; do
  size="$(stat -c '%s' "${OUT}/${artifact}")"
  echo "  ${artifact} (${size} bytes)"
done
