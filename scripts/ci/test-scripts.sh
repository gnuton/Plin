#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

if [ -d "${HOME}/.cargo/bin" ]; then
  export PATH="${HOME}/.cargo/bin:${PATH}"
fi

TMP_ROOT="$(mktemp -d "${TMPDIR:-/tmp}/plin-test-scripts.XXXXXX")"
cleanup() {
  rm -rf "${TMP_ROOT}"
}
trap cleanup EXIT

die() {
  echo "error: $*" >&2
  exit 1
}

require_cmd() {
  command -v "$1" >/dev/null 2>&1 || die "$1 is required for test-scripts.sh"
}

require_cmd python3
require_cmd cargo
require_cmd git
require_cmd sha256sum

# TI-09: shell syntax checks for every tracked or executable scripts/**/*.sh,
# excluding build/cache output directories.
declare -A seen=()
shell_scripts=()
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  while IFS= read -r rel; do
    [ -n "${rel}" ] || continue
    if [ -z "${seen[${rel}]+x}" ]; then
      seen["${rel}"]=1
      shell_scripts+=("${rel}")
    fi
  done < <(git ls-files 'scripts/*.sh' 'scripts/*/*.sh' 'scripts/*/*/*.sh' 'scripts/*/*/*/*.sh' 2>/dev/null | sort)
fi
while IFS= read -r -d '' abs; do
  rel="${abs#"${REPO_ROOT}/"}"
  if [ -z "${seen[${rel}]+x}" ]; then
    seen["${rel}"]=1
    shell_scripts+=("${rel}")
  fi
done < <(
  find "${REPO_ROOT}/scripts" -type f -name '*.sh' -perm -u+x \
    -not -path '*/node_modules/*' -not -path '*/target/*' -not -path '*/dist/*' \
    -not -path '*/build/*' -not -path '*/.git/*' -print0 2>/dev/null
)

if [ "${#shell_scripts[@]}" -eq 0 ]; then
  die "no shell scripts found under scripts/"
fi
printf '%s\n' "${shell_scripts[@]}" | LC_ALL=C sort -u > "${TMP_ROOT}/shell-scripts.txt"
while IFS= read -r rel; do
  bash -n "${rel}"
  echo "PASS: bash -n ${rel}"
done < "${TMP_ROOT}/shell-scripts.txt"

# Required local CI scripts and the runtime ELF audit helper must exist and be
# executable so CI invocations cannot silently skip a check.
required_scripts=(
  scripts/ci/format-rust.sh
  scripts/ci/lint-rust.sh
  scripts/ci/test-rust.sh
  scripts/ci/rust.sh
  scripts/ci/test-scripts.sh
  scripts/ci/test-web.sh
  scripts/ci/test-feed.sh
  scripts/ci/test-daemon.sh
  scripts/ci/generate-notices.sh
  scripts/ci/build-release.sh
  scripts/ci/package-loop.sh
  runtime/scripts/audit-elf.sh
)
for rel in "${required_scripts[@]}"; do
  [ -f "${rel}" ] || die "required script missing: ${rel}"
  [ -x "${rel}" ] || die "required script is not executable: ${rel}"
  echo "PASS: required executable present: ${rel}"
done
while IFS= read -r abs; do
  rel="${abs#"${REPO_ROOT}/"}"
  [ -x "${abs}" ] || die "script under scripts/ci is not executable: ${rel}"
done < <(find "${REPO_ROOT}/scripts/ci" -maxdepth 1 -type f -name '*.sh' -print)

# Runtime ELF/GLIBC audit logic test using a stub objdump in a temp PATH. This
# exercises the version parsing/comparison without needing a real VPX binary.
stub_bin="${TMP_ROOT}/stub-bin"
audit_root="${TMP_ROOT}/audit"
mkdir -p "${stub_bin}" "${audit_root}"
cat > "${stub_bin}/objdump" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
elf="${@: -1}"
case "$(basename -- "${elf}")" in
  good.elf)
    printf '%s\n' \
      '0000000000000000 g    DF .text 0000000000000020 GLIBC_2.34 memcpy' \
      '0000000000000000 g    DF .text 0000000000000030 GLIBC_2.35 log10f' \
      '0000000000000000 g    DF .text 0000000000000040 GLIBCXX_3.4.30 _ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_PKc'
    ;;
  old.elf)
    printf '%s\n' \
      '0000000000000000 g    DF .text 0000000000000020 GLIBC_2.17 memcpy' \
      '0000000000000000 g    DF .text 0000000000000040 GLIBCXX_3.4.21 _ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_PKc'
    ;;
  bad-glibc.elf)
    printf '%s\n' \
      '0000000000000000 g    DF .text 0000000000000030 GLIBC_2.39 log10f' \
      '0000000000000000 g    DF .text 0000000000000040 GLIBCXX_3.4.30 _ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_PKc'
    ;;
  bad-glibcxx.elf)
    printf '%s\n' \
      '0000000000000000 g    DF .text 0000000000000030 GLIBC_2.35 log10f' \
      '0000000000000000 g    DF .text 0000000000000040 GLIBCXX_3.4.32 _ZStlsISt11char_traitsIcEERSt13basic_ostreamIcT_ES5_PKc'
    ;;
  *)
    echo "stub objdump: unexpected file ${elf}" >&2
    exit 1
    ;;
esac
EOF
chmod 0755 "${stub_bin}/objdump"

printf '\177ELF' > "${audit_root}/good.elf"
printf '\177ELF' > "${audit_root}/old.elf"
printf '\177ELF' > "${audit_root}/bad-glibc.elf"
printf '\177ELF' > "${audit_root}/bad-glibcxx.elf"

if ! PATH="${stub_bin}:${PATH}" bash runtime/scripts/audit-elf.sh "${audit_root}/good.elf" >/dev/null; then
  die "audit-elf.sh rejected a binary within the GLIBC 2.35/GLIBCXX 3.4.30 floor"
fi
echo "PASS: audit-elf.sh accepts GLIBC 2.35 / GLIBCXX 3.4.30"
if ! PATH="${stub_bin}:${PATH}" bash runtime/scripts/audit-elf.sh "${audit_root}/old.elf" >/dev/null; then
  die "audit-elf.sh rejected an older-glibc binary"
fi
echo "PASS: audit-elf.sh accepts older GLIBC/GLIBCXX versions"

if PATH="${stub_bin}:${PATH}" bash runtime/scripts/audit-elf.sh "${audit_root}/bad-glibc.elf" >"${TMP_ROOT}/audit-bad-glibc.out" 2>&1; then
  die "audit-elf.sh accepted GLIBC 2.39"
fi
grep -q 'GLIBC_2.39' "${TMP_ROOT}/audit-bad-glibc.out" || die "audit-elf.sh failure did not mention GLIBC_2.39"
grep -q '2\.35' "${TMP_ROOT}/audit-bad-glibc.out" || die "audit-elf.sh failure did not mention the configured 2.35 limit"
echo "PASS: audit-elf.sh rejects GLIBC_2.39 with a clear limit message"

if PATH="${stub_bin}:${PATH}" bash runtime/scripts/audit-elf.sh "${audit_root}/bad-glibcxx.elf" >"${TMP_ROOT}/audit-bad-glibcxx.out" 2>&1; then
  die "audit-elf.sh accepted GLIBCXX_3.4.32"
fi
grep -q 'GLIBCXX_3.4.32' "${TMP_ROOT}/audit-bad-glibcxx.out" || die "audit-elf.sh failure did not mention GLIBCXX_3.4.32"
echo "PASS: audit-elf.sh rejects GLIBCXX_3.4.32"

if PATH="${stub_bin}:${PATH}" bash runtime/scripts/audit-elf.sh --max-glibc 2.31 "${audit_root}/good.elf" >"${TMP_ROOT}/audit-configurable.out" 2>&1; then
  die "audit-elf.sh ignored --max-glibc 2.31"
fi
grep -q '2\.31' "${TMP_ROOT}/audit-configurable.out" || die "audit-elf.sh did not report configured --max-glibc 2.31"
echo "PASS: audit-elf.sh honors configurable --max-glibc"

# Python helper/contract syntax and deterministic offline legal generation.
python3 - <<'PY'
from pathlib import Path
for rel in (
    "scripts/ci/generate_notices.py",
    "frontend/plin-bridge/plin_bridge_contract.py",
):
    source = Path(rel).read_text(encoding="utf-8")
    compile(source, rel, "exec")
print("PASS: Python helper/contract sources compile")
PY

legal_a="${TMP_ROOT}/legal-a"
legal_b="${TMP_ROOT}/legal-b"
env -u SOURCE_DATE_EPOCH bash scripts/ci/generate-notices.sh --out-dir "${legal_a}" >/dev/null
env -u SOURCE_DATE_EPOCH bash scripts/ci/generate-notices.sh --out-dir "${legal_b}" >/dev/null
for name in NOTICES.txt SBOM.json license-inventory.json; do
  cmp -s "${legal_a}/${name}" "${legal_b}/${name}" \
    || die "generate-notices.sh is not deterministic for ${name}"
  cmp -s "${legal_a}/${name}" "legal/${name}" \
    || die "committed legal/${name} does not match generated output; rerun scripts/ci/generate-notices.sh"
done
echo "PASS: generate-notices.sh deterministic and matches committed legal/ artifacts"

# CLI smoke tests with freshly built debug binaries, temp XDG state, and no
# live network or root privileges.
cargo build --manifest-path rust/Cargo.toml --locked --bins
PLIN="${REPO_ROOT}/rust/target/debug/plin"
PLIND="${REPO_ROOT}/rust/target/debug/plind"
[ -x "${PLIN}" ] || die "debug plin binary missing"
[ -x "${PLIND}" ] || die "debug plind binary missing"

VERSION="$(python3 -c 'import tomllib; print(tomllib.load(open("rust/Cargo.toml", "rb"))["workspace"]["package"]["version"])')"

XDG_ROOT="${TMP_ROOT}/xdg"
mkdir -p "${XDG_ROOT}/config" "${XDG_ROOT}/data" "${XDG_ROOT}/state" "${XDG_ROOT}/run" "${XDG_ROOT}/home"
chmod 0700 "${XDG_ROOT}/run"
export XDG_CONFIG_HOME="${XDG_ROOT}/config"
export XDG_DATA_HOME="${XDG_ROOT}/data"
export XDG_STATE_HOME="${XDG_ROOT}/state"
export XDG_RUNTIME_DIR="${XDG_ROOT}/run"
export NO_COLOR=1

plin_version="$("${PLIN}" --version)"
[ "${plin_version}" = "plin ${VERSION}" ] || die "unexpected plin --version output: ${plin_version}"
echo "PASS: plin --version -> ${plin_version}"

plind_version="$("${PLIND}" --version)"
[ "${plind_version}" = "plind ${VERSION}" ] || die "unexpected plind --version output: ${plind_version}"
echo "PASS: plind --version -> ${plind_version}"

validate_out="$("${PLIN}" validate-config config/examples/cabinet.toml)"
printf '%s\n' "${validate_out}" | grep -q 'Valid schema-1 configuration' \
  || die "validate-config did not report a valid example config: ${validate_out}"
echo "PASS: plin validate-config config/examples/cabinet.toml"

"${PLIN}" detect --json > "${TMP_ROOT}/detect.json"
python3 - "${TMP_ROOT}/detect.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    data = json.load(handle)
if not isinstance(data, dict) or not data:
    raise SystemExit("detect --json did not return a non-empty JSON object")
if not isinstance(data.get("plin_version"), str):
    raise SystemExit("detect --json missing plin_version")
PY
echo "PASS: plin detect --json is parseable JSON"

FEED_DATA_DIR="${TMP_ROOT}/feed-data"
"${PLIN}" feed status --data-dir "${FEED_DATA_DIR}" --json > "${TMP_ROOT}/feed-status.json"
python3 - "${TMP_ROOT}/feed-status.json" "${FEED_DATA_DIR}" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    data = json.load(handle)
if data.get("enabled") is not False:
    raise SystemExit("feed status should be disabled by default")
if data.get("automation_enabled") is not False:
    raise SystemExit("feed automation should be disabled by default")
if data.get("policy_accepted") is not False:
    raise SystemExit("feed policy should not be accepted by default")
if data.get("installed") != []:
    raise SystemExit("feed should have no installed entries by default")
if data.get("data_dir") != sys.argv[2]:
    raise SystemExit("feed status reported unexpected data_dir")
PY
echo "PASS: plin feed status --data-dir reports disabled by default"

# Offline fixture validation smoke (read-only, test-only keys, no network).
"${PLIN}" feed validate feed/fixtures/valid-feed.json --keys-dir feed/fixtures/keys --json \
  > "${TMP_ROOT}/feed-validate.json"
python3 - "${TMP_ROOT}/feed-validate.json" <<'PY'
import json
import sys
with open(sys.argv[1], encoding="utf-8") as handle:
    data = json.load(handle)
if data.get("valid") is not True:
    raise SystemExit("fixture feed validation did not report valid=true")
PY
echo "PASS: plin feed validate fixture feed with test-only keys"

echo "test-scripts: all script tests and CLI smoke tests passed"
