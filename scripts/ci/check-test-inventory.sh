#!/usr/bin/env bash
set -euo pipefail

# Verify docs/05 test inventory TI-01..TI-15 matches the local executable
# scripts and the GitHub Actions workflows:
#   - every TI local source script exists, is executable, and is invoked by
#     the named ci.yml job;
#   - every TI row names a real ci.yml job that invokes its script;
#   - every direct scripts/ci/*.sh invocation in ci.yml and release.yml is
#     registered as a TI source script or in docs/05 "Supporting scripts";
#   - supporting scripts exist and are executable;
#   - required TI jobs are not marked continue-on-error.
#
# Usage: check-test-inventory.sh [--root <dir>]
#   --root <dir>  Check a fixture/repository root instead of the repo root.

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"

usage() {
  cat <<'EOF'
usage: check-test-inventory.sh [--root <dir>]

Checks docs/05 CI/test inventory parity with .github/workflows/ci.yml and
release.yml. Exits non-zero when a TI script is missing, not executable, not
invoked by its documented job, or when a workflow invokes an unregistered
scripts/ci/*.sh script.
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

if ! command -v python3 >/dev/null 2>&1; then
  echo "error: python3 is required for check-test-inventory.sh" >&2
  exit 1
fi

[ -d "${ROOT}" ] || { echo "error: root directory does not exist: ${ROOT}" >&2; exit 1; }

python3 - "${ROOT}" <<'PY'
import os
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1]).resolve()
docs_path = root / "docs/05-ci-cd-and-verification.md"
ci_path = root / ".github/workflows/ci.yml"
release_path = root / ".github/workflows/release.yml"

errors: list[str] = []


def fail(message: str) -> None:
    errors.append(message)


for required in (docs_path, ci_path, release_path):
    if not required.is_file():
        fail(f"required input missing: {required.relative_to(root)}")

if errors:
    for message in errors:
        print(f"FAIL: {message}", file=sys.stderr)
    sys.exit(1)

HEADING_RE = re.compile(r"^(#{1,6})\s+(.*)$")


def split_table_row(line: str) -> list[str]:
    stripped = line.strip()
    if stripped.startswith("|"):
        stripped = stripped[1:]
    if stripped.endswith("|"):
        stripped = stripped[:-1]
    return [cell.strip() for cell in stripped.split("|")]


docs_lines = docs_path.read_text(encoding="utf-8").splitlines()

# --- Parse test inventory rows ------------------------------------------------
inventory_rows: list[dict[str, object]] = []
seen_ids: set[str] = set()
in_inventory = False
inventory_level = 0
for line in docs_lines:
    heading = HEADING_RE.match(line)
    if heading:
        level = len(heading.group(1))
        title = heading.group(2).strip().lower()
        if in_inventory and level <= inventory_level:
            in_inventory = False
        if not in_inventory and "test inventory" in title and level == 2:
            in_inventory = True
            inventory_level = level
            continue
    if not in_inventory or not line.strip().startswith("|"):
        continue
    cells = split_table_row(line)
    if len(cells) < 5:
        continue
    if not re.fullmatch(r"TI-\d{2}", cells[0]):
        continue
    ti_id = cells[0]
    if ti_id in seen_ids:
        fail(f"duplicate test inventory row {ti_id}")
    seen_ids.add(ti_id)
    scripts = re.findall(r"`(scripts/ci/[A-Za-z0-9_.-]+\.sh)`", cells[2])
    job_cell = cells[3].strip().strip("`").strip()
    if not scripts:
        fail(f"{ti_id}: local source of truth column has no scripts/ci/*.sh script: {cells[2]!r}")
    if not re.fullmatch(r"[A-Za-z0-9_-]+", job_cell):
        fail(f"{ti_id}: workflow job cell is not a single job id: {cells[3]!r}")
    required_cell = cells[4].strip().lower()
    if required_cell != "yes":
        fail(f"{ti_id}: required check must be marked 'Yes' in Required on PR/push column (got {cells[4]!r})")
    inventory_rows.append({"id": ti_id, "scripts": scripts, "job": job_cell, "required": required_cell})

expected_ids = [f"TI-{n:02d}" for n in range(1, 16)]
for ti_id in expected_ids:
    if ti_id not in seen_ids:
        fail(f"test inventory is missing required row {ti_id}")
if not inventory_rows:
    fail("no TI-01..TI-15 rows found in docs/05-ci-cd-and-verification.md")

# --- Parse Supporting scripts registration ------------------------------------
supporting_scripts: set[str] = set()
in_supporting = False
supporting_level = 0
for line in docs_lines:
    heading = HEADING_RE.match(line)
    if heading:
        level = len(heading.group(1))
        title = heading.group(2).strip().lower()
        if in_supporting and level <= supporting_level:
            in_supporting = False
        if not in_supporting and "supporting scripts" in title:
            in_supporting = True
            supporting_level = level
            continue
    if not in_supporting:
        continue
    if line.strip().startswith("|"):
        cells = split_table_row(line)
        if not cells:
            continue
        scripts = re.findall(r"`(scripts/ci/[A-Za-z0-9_.-]+\.sh)`", cells[0])
        for script in scripts:
            supporting_scripts.add(script)

required_supporting = {
    "scripts/ci/build-release.sh",
    "scripts/ci/release-guard.sh",
    "scripts/ci/generate-notices.sh",
    "scripts/ci/rust.sh",
}
if not supporting_scripts:
    fail("docs/05 is missing a 'Supporting scripts' registration table")
for script in sorted(required_supporting - supporting_scripts):
    fail(f"docs/05 Supporting scripts registration is missing required helper {script}")


# --- Parse workflow jobs and script invocations -------------------------------
def parse_workflow(path: pathlib.Path, label: str) -> dict[str, dict[str, object]]:
    lines = path.read_text(encoding="utf-8").splitlines()
    jobs: dict[str, dict[str, object]] = {}
    in_jobs = False
    current_job: str | None = None
    jobs_indent = 0
    for line in lines:
        stripped = line.strip()
        if not in_jobs:
            if re.match(r"^jobs:\s*(?:#.*)?$", line):
                in_jobs = True
                jobs_indent = len(line) - len(line.lstrip(" "))
            continue
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(line.lstrip(" "))
        if indent <= jobs_indent and not stripped.startswith("-"):
            # Reached another top-level key after jobs:.
            in_jobs = False
            current_job = None
            continue
        job_match = re.match(r"^\s{2}([A-Za-z0-9_-]+):\s*(?:#.*)?$", line)
        if job_match and indent == 2:
            current_job = job_match.group(1)
            if current_job in jobs:
                fail(f"{label}: duplicate job definition '{current_job}'")
            jobs[current_job] = {"scripts": set(), "continue_error": False}
            continue
        if current_job is None:
            continue
        # Ignore YAML comment lines; shell comment lines inside run blocks also
        # start with # after indentation and must not register invocations.
        if stripped.startswith("#"):
            continue
        if re.search(r"^\s*-?\s*continue-on-error:\s*true\b", line, re.IGNORECASE):
            jobs[current_job]["continue_error"] = True
        for script in re.findall(r"scripts/ci/[A-Za-z0-9_.-]+\.sh", line):
            jobs[current_job]["scripts"].add(script)
    if not jobs:
        fail(f"{label}: no jobs found in {path.relative_to(root)}")
    return jobs


ci_jobs = parse_workflow(ci_path, "ci.yml")
release_jobs = parse_workflow(release_path, "release.yml")

# --- Validate scripts exist and are executable --------------------------------
ti_scripts: set[str] = set()
for row in inventory_rows:
    for script in row["scripts"]:
        ti_scripts.add(script)
        script_path = root / script
        if not script_path.is_file():
            fail(f"{row['id']}: local script is missing: {script}")
        elif not os.access(script_path, os.X_OK):
            fail(f"{row['id']}: local script is not executable: {script}")

for script in sorted(supporting_scripts):
    script_path = root / script
    if not script_path.is_file():
        fail(f"supporting script is missing: {script}")
    elif not os.access(script_path, os.X_OK):
        fail(f"supporting script is not executable: {script}")

registered_scripts = ti_scripts | supporting_scripts

# --- Validate TI row -> CI job -> script invocation ---------------------------
for row in inventory_rows:
    ti_id = row["id"]
    job = row["job"]
    if job not in ci_jobs:
        fail(f"{ti_id}: workflow job '{job}' does not exist in ci.yml")
        continue
    job_info = ci_jobs[job]
    if job_info["continue_error"]:
        fail(f"{ti_id}: required job '{job}' is marked continue-on-error")
    invoked = job_info["scripts"]
    for script in row["scripts"]:
        if script not in invoked:
            found_in = sorted(
                name for name, info in ci_jobs.items() if script in info["scripts"]
            )
            where = f"found instead in job(s): {', '.join(found_in)}" if found_in else "not invoked by any ci.yml job"
            fail(f"{ti_id}: script {script} is not invoked by CI job '{job}' ({where})")

# --- Validate every workflow script invocation is registered ------------------
for label, jobs in (("ci.yml", ci_jobs), ("release.yml", release_jobs)):
    for job_name, info in sorted(jobs.items()):
        for script in sorted(info["scripts"]):
            if script not in registered_scripts:
                fail(
                    f"{label} job '{job_name}' invokes unregistered script {script} "
                    "(register it as a TI source script or in docs/05 Supporting scripts)"
                )

if errors:
    for message in errors:
        print(f"FAIL: {message}", file=sys.stderr)
    print(f"check-test-inventory: FAILED ({len(errors)} error(s))", file=sys.stderr)
    sys.exit(1)

print(
    f"check-test-inventory: PASS ({len(inventory_rows)} TI rows, "
    f"{len(ti_scripts)} TI scripts, {len(supporting_scripts)} supporting scripts, "
    f"{len(ci_jobs)} CI jobs)"
)
PY
