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
  # Returns 0 if numeric dot-separated version $1 > $2. Compare each numeric
  # component explicitly so 2.9 < 2.35 < 2.100 and 3.4.9 < 3.4.30 < 3.4.100.
  local candidate="$1" limit="$2"
  local -a candidate_parts=() limit_parts=()
  local old_ifs="${IFS}"
  local IFS='.'
  read -r -a candidate_parts <<< "${candidate}"
  read -r -a limit_parts <<< "${limit}"
  IFS="${old_ifs}"
  local count="${#candidate_parts[@]}"
  if [ "${#limit_parts[@]}" -gt "${count}" ]; then
    count="${#limit_parts[@]}"
  fi
  local i cv lv
  for ((i = 0; i < count; i++)); do
    cv="${candidate_parts[i]:-0}"
    lv="${limit_parts[i]:-0}"
    if (( 10#${cv} > 10#${lv} )); then
      return 0
    fi
    if (( 10#${cv} < 10#${lv} )); then
      return 1
    fi
  done
  return 1
}

extract_max_version() {
  # Extract all version tokens for a prefix from tool output and return the
  # numerically greatest one (empty when none). grep exit 1 (no match) is
  # allowed; grep errors and all tool/read failures are reported as failures
  # rather than masked as "none".
  local prefix="$1" output="$2"
  local matches rc line version max=""
  if matches="$(grep -oE "${prefix}_[0-9]+(\.[0-9]+)+" <<< "${output}")"; then
    rc=0
  else
    rc=$?
  fi
  if [ "${rc}" -eq 1 ]; then
    return 0
  fi
  if [ "${rc}" -ne 0 ]; then
    echo "error: grep failed while extracting ${prefix} symbol versions (exit ${rc})" >&2
    return 1
  fi
  while IFS= read -r line; do
    [ -n "${line}" ] || continue
    version="${line#"${prefix}_"}"
    if [ -z "${max}" ] || version_gt "${version}" "${max}"; then
      max="${version}"
    fi
  done <<< "${matches}"
  printf '%s' "${max}"
}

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
  if ! magic="$(LC_ALL=C head -c 4 -- "${elf}" 2>/dev/null)"; then
    echo "error: failed to read ELF header from ${elf}" >&2
    failures=$((failures + 1))
    continue
  fi
  if [ "${magic}" != $'\x7fELF' ]; then
    echo "error: ${elf}: not an ELF file" >&2
    failures=$((failures + 1))
    continue
  fi

  if command -v objdump >/dev/null 2>&1; then
    if ! symbol_output="$(objdump -T -- "${elf}")"; then
      echo "error: objdump failed while reading symbol versions from ${elf}" >&2
      failures=$((failures + 1))
      continue
    fi
  elif command -v readelf >/dev/null 2>&1; then
    if ! symbol_output="$(readelf --dyn-syms --wide -- "${elf}")"; then
      echo "error: readelf failed while reading symbol versions from ${elf}" >&2
      failures=$((failures + 1))
      continue
    fi
  else
    echo "error: objdump or readelf is required to audit ${elf}" >&2
    exit 1
  fi

  if ! max_glibc_found="$(extract_max_version GLIBC "${symbol_output}")"; then
    failures=$((failures + 1))
    continue
  fi
  if ! max_glibcxx_found="$(extract_max_version GLIBCXX "${symbol_output}")"; then
    failures=$((failures + 1))
    continue
  fi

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
