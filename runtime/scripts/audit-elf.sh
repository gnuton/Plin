#!/usr/bin/env bash
# Audit ELF dynamic symbol version requirements against glibc/GLIBCXX floors.
#
# This is the walking-skeleton scaffold for the VG-1 runtime portability gate.
# It checks symbol versions reported by `objdump -T` (falling back to
# `readelf --dyn-syms --wide`) and fails clearly if an ELF requires a newer
# GLIBC or GLIBCXX version than allowed. No VPX binary is built or audited by
# CI in this slice.
set -euo pipefail

usage() {
  cat <<'EOF'
usage: audit-elf.sh [--max-glibc VERSION] [--max-glibcxx VERSION] <elf>...

Checks each ELF's required GLIBC_* and GLIBCXX_* symbol versions and fails if
any exceeds the configured maximums. Defaults: glibc 2.35, GLIBCXX 3.4.30.
Environment defaults: PLIN_MAX_GLIBC, PLIN_MAX_GLIBCXX.
EOF
}

MAX_GLIBC="${PLIN_MAX_GLIBC:-2.35}"
MAX_GLIBCXX="${PLIN_MAX_GLIBCXX:-3.4.30}"
ELFS=()

while [ "$#" -gt 0 ]; do
  case "$1" in
    --max-glibc)
      [ "$#" -ge 2 ] || { echo "error: --max-glibc requires a value" >&2; exit 2; }
      MAX_GLIBC="$2"
      shift 2
      ;;
    --max-glibcxx)
      [ "$#" -ge 2 ] || { echo "error: --max-glibcxx requires a value" >&2; exit 2; }
      MAX_GLIBCXX="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      while [ "$#" -gt 0 ]; do ELFS+=("$1"); shift; done
      ;;
    -*)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      ELFS+=("$1")
      shift
      ;;
  esac
done

if [ "${#ELFS[@]}" -eq 0 ]; then
  echo "error: no ELF files provided" >&2
  usage >&2
  exit 2
fi

version_gt() {
  # Returns 0 if $1 > $2 using GNU version sort (numeric component-wise).
  local candidate="$1" limit="$2"
  [ "${candidate}" != "${limit}" ] || return 1
  [ "$(printf '%s\n%s\n' "${limit}" "${candidate}" | sort -V | tail -n 1)" = "${candidate}" ]
}

command -v sort >/dev/null 2>&1 || { echo "error: sort is required" >&2; exit 1; }
command -v awk >/dev/null 2>&1 || { echo "error: awk is required" >&2; exit 1; }

for version in "${MAX_GLIBC}" "${MAX_GLIBCXX}"; do
  if ! [[ "${version}" =~ ^[0-9]+(\.[0-9]+)+$ ]]; then
    echo "error: invalid version '${version}' (expected numeric dot-separated components)" >&2
    exit 2
  fi
done

failures=0
for elf in "${ELFS[@]}"; do
  if [ ! -f "${elf}" ] || [ ! -r "${elf}" ]; then
    echo "error: not a readable file: ${elf}" >&2
    failures=$((failures + 1))
    continue
  fi
  magic="$(LC_ALL=C head -c 4 -- "${elf}" 2>/dev/null || true)"
  if [ "${magic}" != $'\x7fELF' ]; then
    echo "error: ${elf}: not an ELF file" >&2
    failures=$((failures + 1))
    continue
  fi

  if command -v objdump >/dev/null 2>&1; then
    symbol_output="$(objdump -T -- "${elf}")"
  elif command -v readelf >/dev/null 2>&1; then
    symbol_output="$(readelf --dyn-syms --wide -- "${elf}")"
  else
    echo "error: objdump or readelf is required to audit ${elf}" >&2
    exit 1
  fi

  max_glibc_found="$(printf '%s\n' "${symbol_output}" \
    | grep -oE 'GLIBC_[0-9]+(\.[0-9]+)+' \
    | sed 's/^GLIBC_//' \
    | sort -Vu \
    | tail -n 1 || true)"
  max_glibcxx_found="$(printf '%s\n' "${symbol_output}" \
    | grep -oE 'GLIBCXX_[0-9]+(\.[0-9]+)+' \
    | sed 's/^GLIBCXX_//' \
    | sort -Vu \
    | tail -n 1 || true)"

  file_failed=0
  if [ -n "${max_glibc_found}" ] && version_gt "${max_glibc_found}" "${MAX_GLIBC}"; then
    echo "FAIL: ${elf}: requires GLIBC_${max_glibc_found}, exceeds allowed max ${MAX_GLIBC}" >&2
    file_failed=1
  fi
  if [ -n "${max_glibcxx_found}" ] && version_gt "${max_glibcxx_found}" "${MAX_GLIBCXX}"; then
    echo "FAIL: ${elf}: requires GLIBCXX_${max_glibcxx_found}, exceeds allowed max ${MAX_GLIBCXX}" >&2
    file_failed=1
  fi

  if [ "${file_failed}" -ne 0 ]; then
    failures=$((failures + 1))
    continue
  fi

  echo "PASS: ${elf}: max GLIBC_${max_glibc_found:-none} (max ${MAX_GLIBC}), max GLIBCXX_${max_glibcxx_found:-none} (max ${MAX_GLIBCXX})"
done

if [ "${failures}" -ne 0 ]; then
  echo "audit-elf: ${failures} file(s) failed the glibc/GLIBCXX floor check" >&2
  exit 1
fi

echo "audit-elf: all ${#ELFS[@]} file(s) passed"
