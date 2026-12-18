#!/usr/bin/env bash
set -euo pipefail

# Check relative Markdown links in tracked documentation/README/CHANGELOG,
# feed, runtime, frontend, and packaging markdown files.
#
# Usage: check-docs-links.sh [--root <dir>]
#   --root <dir>  Check a fixture/repository root instead of the repo root.
#
# Code fences and inline code are ignored, as are http(s), mailto, other URI
# schemes, protocol-relative links, and anchor-only links. For links carrying
# a #fragment, the file part is resolved and checked; fragments are preserved
# for readability but not slug-validated.

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd -- "${SCRIPT_DIR}/../.." && pwd)"

usage() {
  cat <<'EOF'
usage: check-docs-links.sh [--root <dir>]

Checks relative Markdown links in docs/, feed/, runtime/, frontend/,
packaging/, README.md, CHANGELOG.md, and CONTRIBUTING.md. Fails with a
file:line and target list when a relative target is missing or escapes the
repository root.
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
  echo "error: python3 is required for check-docs-links.sh" >&2
  exit 1
fi

[ -d "${ROOT}" ] || { echo "error: root directory does not exist: ${ROOT}" >&2; exit 1; }

python3 - "${ROOT}" <<'PY'
import os
import pathlib
import re
import subprocess
import sys
import urllib.parse

root = pathlib.Path(sys.argv[1]).resolve()
if not root.is_dir():
    print(f"error: root is not a directory: {root}", file=sys.stderr)
    sys.exit(1)

ALLOWED_PREFIXES = ("docs/", "feed/", "runtime/", "frontend/", "packaging/")
ALLOWED_ROOT_FILES = {"README.md", "CHANGELOG.md", "CONTRIBUTING.md"}
EXCLUDED_DIRS = {
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "artifacts",
    "coverage",
    ".vite",
    ".svelte-kit",
    "__pycache__",
    ".venv",
    "venv",
}


def path_is_allowed(rel: str) -> bool:
    parts = pathlib.PurePosixPath(rel).parts
    if any(part in EXCLUDED_DIRS for part in parts):
        return False
    if rel in ALLOWED_ROOT_FILES:
        return True
    return rel.startswith(ALLOWED_PREFIXES)


def discover_markdown() -> list[str]:
    rels: list[str] = []
    try:
        proc = subprocess.run(
            ["git", "-C", str(root), "ls-files", "-z", "--", "*.md"],
            check=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
        candidates = [p for p in proc.stdout.decode("utf-8", "surrogateescape").split("\0") if p]
        rels = sorted({p for p in candidates if path_is_allowed(p)})
        return rels
    except (subprocess.CalledProcessError, FileNotFoundError, OSError):
        pass

    for dirpath, dirnames, filenames in os.walk(root):
        dirnames[:] = sorted(d for d in dirnames if d not in EXCLUDED_DIRS)
        for name in sorted(filenames):
            if not name.endswith(".md"):
                continue
            rel = pathlib.Path(dirpath, name).relative_to(root).as_posix()
            if path_is_allowed(rel):
                rels.append(rel)
    return sorted(set(rels))


CODE_FENCE_RE = re.compile(r"^\s{0,3}(`{3,}|~{3,})")
INLINE_LINK_RE = re.compile(
    r"!?\[[^\]\n]*\]\(\s*(?:<([^>\n]+)>|([^\s)\n]+))(?:\s+(?:\"[^\"]*\"|'[^']*'|\([^)]*\)))?\s*\)"
)
REFERENCE_LINK_RE = re.compile(
    r"^\s{0,3}\[[^\]\n]+\]:\s*(?:<([^>\n]+)>|([^\s\n]+))"
)
SCHEME_RE = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")


def strip_inline_code(line: str) -> str:
    out: list[str] = []
    i = 0
    n = len(line)
    while i < n:
        if line[i] != "`":
            out.append(line[i])
            i += 1
            continue
        j = i
        while j < n and line[j] == "`":
            j += 1
        run = j - i
        closing = line.find("`" * run, j)
        if closing == -1:
            out.append(line[i:j])
            i = j
            continue
        # Replace the whole code span with a space so adjacent syntax stays separated.
        out.append(" ")
        i = closing + run
    return "".join(out)


def iter_links(text: str):
    fence_char = None
    fence_len = 0
    for lineno, raw_line in enumerate(text.splitlines(), 1):
        fence_match = CODE_FENCE_RE.match(raw_line)
        if fence_match:
            run = fence_match.group(1)
            char = run[0]
            if fence_char is None:
                fence_char = char
                fence_len = len(run)
                continue
            if char == fence_char and len(run) >= fence_len and raw_line.strip() == char * len(run):
                fence_char = None
                fence_len = 0
                continue
        if fence_char is not None:
            continue
        line = strip_inline_code(raw_line)
        found: list[str] = []
        for match in INLINE_LINK_RE.finditer(line):
            target = match.group(1) or match.group(2)
            if target:
                found.append(target)
        ref_match = REFERENCE_LINK_RE.match(line)
        if ref_match:
            target = ref_match.group(1) or ref_match.group(2)
            if target:
                found.append(target)
        for target in found:
            yield lineno, target


files = discover_markdown()
if not files:
    print("check-docs-links: no Markdown files found to check", file=sys.stderr)
    sys.exit(1)

failures: list[tuple[str, int, str, str]] = []
checked = 0
anchors = 0

for rel in files:
    path = root / rel
    try:
        text = path.read_text(encoding="utf-8")
    except OSError as exc:
        failures.append((rel, 0, "<file>", f"cannot read: {exc}"))
        continue
    for lineno, target in iter_links(text):
        checked += 1
        if target.startswith("#"):
            anchors += 1
            continue
        if target.startswith("//") or SCHEME_RE.match(target):
            continue
        if target.startswith("<") and target.endswith(">"):
            target = target[1:-1]
        file_part, _, _fragment = target.partition("#")
        file_part, _, _query = file_part.partition("?")
        if not file_part:
            anchors += 1
            continue
        decoded = urllib.parse.unquote(file_part)
        if decoded.startswith("/"):
            candidate = (root / decoded.lstrip("/")).resolve()
        else:
            candidate = (path.parent / decoded).resolve()
        try:
            candidate.relative_to(root)
            inside_root = True
        except ValueError:
            inside_root = False
        if not inside_root:
            failures.append((rel, lineno, target, "target escapes repository root"))
            continue
        if not candidate.exists():
            failures.append((rel, lineno, target, f"missing: {candidate.relative_to(root)}"))

if failures:
    for rel, lineno, target, reason in failures:
        print(f"FAIL: {rel}:{lineno}: {target} ({reason})", file=sys.stderr)
    print(
        f"check-docs-links: FAILED ({len(failures)} broken link(s), {checked} links checked in {len(files)} files)",
        file=sys.stderr,
    )
    sys.exit(1)

print(
    f"check-docs-links: PASS ({checked} links checked in {len(files)} files; "
    f"{anchors} fragment-only links resolved as anchors)"
)
PY
