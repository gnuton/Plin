#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"
cd "${REPO_ROOT}"

if ! command -v python3 >/dev/null 2>&1; then
  echo "error: python3 is required to generate NOTICES.txt and SBOM.json" >&2
  exit 1
fi

OUT_DIR="${REPO_ROOT}/legal"
ARGS=()
while [ "$#" -gt 0 ]; do
  case "$1" in
    --out-dir)
      [ "$#" -ge 2 ] || { echo "error: --out-dir requires a value" >&2; exit 2; }
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      ARGS+=("$1")
      shift
      ;;
  esac
done

if [[ "${OUT_DIR}" != /* ]]; then
  OUT_DIR="${REPO_ROOT}/${OUT_DIR}"
fi

python3 "${SCRIPT_DIR}/generate_notices.py" \
  --repo-root "${REPO_ROOT}" \
  --out-dir "${OUT_DIR}" \
  "${ARGS[@]}"

python3 -m json.tool "${OUT_DIR}/SBOM.json" >/dev/null
python3 -m json.tool "${OUT_DIR}/license-inventory.json" >/dev/null

echo "generate-notices: valid JSON in ${OUT_DIR}"
