#!/usr/bin/env python3
"""Generate deterministic offline Plin NOTICES.txt and SBOM.json.

The generator reads only committed inputs (legal/license-inventory.json,
rust/Cargo.toml, rust/Cargo.lock, web/package.json, web/pnpm-lock.yaml) and
uses the Python standard library. It does not access the network and does not
invent license claims: unknown or transitive components are marked NOASSERTION.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import json
import os
from pathlib import Path
import re
import shutil
import sys
import tomllib
from typing import Any

INVENTORY_SCHEMA = "plin-license-inventory-v1"
SBOM_SPEC_VERSION = "1.5"
NOASSERTION = "NOASSERTION"

NOTICE_NOTE = (
    "This is a preliminary walking-skeleton inventory generated offline from "
    "committed lockfiles and legal/license-inventory.json. It is not a "
    "completed legal audit; final counsel review, file-level license audit, "
    "and bundled-component verification remain pending VG-6/AC-10. Transitive "
    "Rust/npm dependencies and deferred upstream components are marked "
    "NOASSERTION / see upstream where no license assertion is recorded."
)


def fail(message: str) -> None:
    raise SystemExit(f"generate-notices: error: {message}")


def load_toml(path: Path) -> dict[str, Any]:
    try:
        with path.open("rb") as handle:
            return tomllib.load(handle)
    except FileNotFoundError:
        fail(f"missing required input: {path}")
    except tomllib.TOMLDecodeError as exc:
        fail(f"invalid TOML in {path}: {exc}")
    return {}


def load_json(path: Path) -> dict[str, Any]:
    try:
        with path.open(encoding="utf-8") as handle:
            data = json.load(handle)
    except FileNotFoundError:
        fail(f"missing required input: {path}")
    except json.JSONDecodeError as exc:
        fail(f"invalid JSON in {path}: {exc}")
    if not isinstance(data, dict):
        fail(f"{path} must contain a JSON object")
    return data


def parse_pnpm_importer_versions(lock_text: str) -> dict[str, dict[str, str]]:
    """Extract direct dependency resolved versions from the '.' importer."""
    versions: dict[str, dict[str, str]] = {
        "dependencies": {},
        "devDependencies": {},
    }
    in_importers = False
    in_dot = False
    current_section: str | None = None
    current_name: str | None = None
    for raw_line in lock_text.splitlines():
        line = raw_line.rstrip()
        if not in_importers:
            if line == "importers:":
                in_importers = True
            continue
        if line and not line.startswith(" "):
            break
        if line == "  .:":
            in_dot = True
            continue
        if not in_dot:
            continue
        if line.startswith("  ") and not line.startswith("    ") and line.strip():
            break
        match_section = re.fullmatch(r"    (dependencies|devDependencies):", line)
        if match_section:
            current_section = match_section.group(1)
            current_name = None
            continue
        if current_section is None:
            continue
        match_name = re.fullmatch(r"      '?([^':]+)'?:", line)
        if match_name:
            current_name = match_name.group(1)
            continue
        match_version = re.fullmatch(r"        version:\s*(.+?)\s*", line)
        if match_version and current_name is not None:
            raw_version = match_version.group(1).strip().strip("'\"")
            resolved = raw_version.split("(", 1)[0]
            versions[current_section][current_name] = resolved
            current_name = None
    return versions


def license_object(license_expression: str) -> list[dict[str, str]]:
    expression = license_expression.strip()
    if not expression:
        expression = NOASSERTION
    return [{"expression": expression}]


def build_components(
    repo_root: Path,
    workspace_license: str,
    workspace_repository: str,
    inventory: dict[str, Any],
) -> tuple[list[dict[str, Any]], list[dict[str, Any]], list[dict[str, Any]]]:
    direct = inventory.get("direct_dependencies")
    if not isinstance(direct, list):
        fail("legal/license-inventory.json missing direct_dependencies list")

    rust_direct: dict[tuple[str, str], dict[str, Any]] = {}
    npm_direct: dict[tuple[str, str], dict[str, Any]] = {}
    for entry in direct:
        if not isinstance(entry, dict):
            fail("direct_dependencies entries must be objects")
        ecosystem = entry.get("ecosystem")
        name = entry.get("name")
        version = entry.get("version")
        if not all(isinstance(value, str) and value for value in (ecosystem, name, version)):
            fail(f"invalid direct dependency entry: {entry!r}")
        key = (name, version)
        if ecosystem == "rust":
            if key in rust_direct:
                fail(f"duplicate Rust direct dependency in inventory: {name} {version}")
            rust_direct[key] = entry
        elif ecosystem == "npm":
            if key in npm_direct:
                fail(f"duplicate npm direct dependency in inventory: {name} {version}")
            npm_direct[key] = entry
        else:
            fail(f"unsupported ecosystem in inventory: {ecosystem}")

    lock = load_toml(repo_root / "rust/Cargo.lock")
    packages = lock.get("package")
    if not isinstance(packages, list) or not packages:
        fail("rust/Cargo.lock has no packages")

    components: list[dict[str, Any]] = []
    seen_rust_refs: set[str] = set()
    rust_direct_seen: set[tuple[str, str]] = set()
    for package in sorted(packages, key=lambda item: (str(item.get("name")), str(item.get("version")))):
        if not isinstance(package, dict):
            fail("invalid package entry in rust/Cargo.lock")
        name = package.get("name")
        version = package.get("version")
        if not isinstance(name, str) or not isinstance(version, str):
            fail("rust/Cargo.lock package missing name/version")
        ref = f"rust:{name}@{version}"
        if ref in seen_rust_refs:
            fail(f"duplicate rust/Cargo.lock package identity: {ref}")
        seen_rust_refs.add(ref)
        source = package.get("source")
        checksum = package.get("checksum")
        is_local = not source
        properties: list[dict[str, str]] = [
            {"name": "plin:ecosystem", "value": "rust"},
            {"name": "plin:lockfile", "value": "rust/Cargo.lock"},
        ]
        if is_local:
            component_license = workspace_license
            component_type = "application" if name in {"plin-cli", "plind"} else "library"
            properties.append({"name": "plin:dependency-scope", "value": "workspace"})
            properties.append({"name": "plin:source", "value": workspace_repository})
        else:
            entry = rust_direct.get((name, version))
            if entry is not None:
                rust_direct_seen.add((name, version))
                component_license = str(
                    entry.get("license_normalized") or entry.get("license") or NOASSERTION
                )
                properties.append({"name": "plin:dependency-scope", "value": "direct"})
                if isinstance(entry.get("license_source"), str):
                    properties.append(
                        {"name": "plin:license-source", "value": entry["license_source"]}
                    )
                if isinstance(entry.get("license"), str) and entry.get("license_normalized"):
                    properties.append(
                        {"name": "plin:declared-license", "value": entry["license"]}
                    )
            else:
                component_license = NOASSERTION
                properties.append({"name": "plin:dependency-scope", "value": "transitive"})
                properties.append(
                    {
                        "name": "plin:license-status",
                        "value": "NOASSERTION: see upstream crate metadata and notices pending VG-6",
                    }
                )
            component_type = "library"
            if isinstance(source, str):
                properties.append({"name": "plin:source", "value": source})
            if isinstance(checksum, str):
                properties.append({"name": "plin:checksum-sha256", "value": checksum})

        component: dict[str, Any] = {
            "type": component_type,
            "bom-ref": ref,
            "name": name,
            "version": version,
            "licenses": license_object(component_license),
            "properties": properties,
        }
        if isinstance(checksum, str):
            component["hashes"] = [{"alg": "SHA-256", "content": checksum}]
        components.append(component)

    missing_rust_direct = sorted(set(rust_direct) - rust_direct_seen)
    if missing_rust_direct:
        formatted = ", ".join(f"{name}@{version}" for name, version in missing_rust_direct)
        fail(f"inventory Rust direct dependencies not found in rust/Cargo.lock: {formatted}")

    web_package = load_json(repo_root / "web/package.json")
    web_versions = parse_pnpm_importer_versions(
        (repo_root / "web/pnpm-lock.yaml").read_text(encoding="utf-8")
    )
    npm_components: list[dict[str, Any]] = []
    npm_direct_seen: set[tuple[str, str]] = set()
    direct_npm_entries: list[dict[str, Any]] = []
    for scope in ("dependencies", "devDependencies"):
        declared = web_package.get(scope, {})
        if not isinstance(declared, dict):
            fail(f"web/package.json {scope} must be an object")
        for name, specifier in declared.items():
            if not isinstance(name, str) or not isinstance(specifier, str):
                fail(f"invalid web/package.json entry in {scope}")
            resolved = web_versions.get(scope, {}).get(name)
            if resolved is None:
                fail(f"web/pnpm-lock.yaml importer '.': missing resolved version for {name}")
            if resolved != specifier:
                fail(
                    f"web/package.json/web/pnpm-lock.yaml mismatch for {name}: "
                    f"package.json={specifier!r}, lockfile={resolved!r}"
                )
            entry = npm_direct.get((name, resolved))
            if entry is None:
                component_license = NOASSERTION
            else:
                npm_direct_seen.add((name, resolved))
                component_license = str(
                    entry.get("license_normalized") or entry.get("license") or NOASSERTION
                )
            properties = [
                {"name": "plin:ecosystem", "value": "npm"},
                {"name": "plin:dependency-scope", "value": scope},
                {"name": "plin:lockfile", "value": "web/pnpm-lock.yaml"},
                {"name": "plin:declared-in", "value": "web/package.json"},
            ]
            if entry is None:
                properties.append(
                    {
                        "name": "plin:license-status",
                        "value": "NOASSERTION: see upstream package metadata and notices pending VG-6",
                    }
                )
            else:
                if isinstance(entry.get("license_source"), str):
                    properties.append(
                        {"name": "plin:license-source", "value": entry["license_source"]}
                    )
            npm_components.append(
                {
                    "type": "library",
                    "bom-ref": f"npm:{name}@{resolved}",
                    "name": name,
                    "version": resolved,
                    "licenses": license_object(component_license),
                    "properties": properties,
                }
            )
            direct_npm_entries.append(
                {
                    "name": name,
                    "version": resolved,
                    "license": component_license,
                    "scope": scope,
                }
            )
    missing_npm_direct = sorted(set(npm_direct) - npm_direct_seen)
    if missing_npm_direct:
        formatted = ", ".join(f"{name}@{version}" for name, version in missing_npm_direct)
        fail(f"inventory npm direct dependencies not found in web/package.json/lockfile: {formatted}")

    npm_components.sort(key=lambda item: (str(item["name"]), str(item["version"])))
    return components, npm_components, direct_npm_entries


def render_notices(
    inventory: dict[str, Any],
    product: dict[str, Any],
    workspace_version: str,
    workspace_license: str,
    workspace_repository: str,
    rust_direct: list[dict[str, Any]],
    npm_direct: list[dict[str, Any]],
    deferred: list[dict[str, Any]],
    rust_total: int,
) -> str:
    lines: list[str] = []
    lines.extend(
        [
            "Plin NOTICES",
            "============",
            "",
            f"Plin {workspace_version}",
            product.get("copyright", "Copyright (C) 2026 Plin contributors"),
            f"License: {workspace_license}",
            f"Source: {workspace_repository}",
            f"License text: {product.get('license_file', 'LICENSE')}; general notice: {product.get('notice_file', 'NOTICE')}",
            "",
            "WALKING-SKELETON COMPLIANCE ARTIFACT — NOT A COMPLETED LEGAL AUDIT",
            "-----------------------------------------------------------------",
            str(inventory.get("note", "")),
            "",
            "This NOTICES.txt, the companion SBOM.json, and legal/license-inventory.json",
            "were generated offline with no network access from committed inputs:",
            "legal/license-inventory.json, rust/Cargo.toml, rust/Cargo.lock,",
            "web/package.json, and web/pnpm-lock.yaml. No license claims were invented.",
            "Transitive dependencies are listed in SBOM.json and marked NOASSERTION",
            "unless a direct dependency entry above records a declared license; their",
            "complete license texts and notices remain pending VG-6/AC-10.",
            "",
            "Plin",
            "----",
            f"Name: plin",
            f"Version: {workspace_version}",
            f"License: {workspace_license}",
            f"Source: {workspace_repository}",
            "",
            "Direct Rust dependencies (declared in rust/Cargo.toml, resolved in rust/Cargo.lock)",
            "-------------------------------------------------------------------------------",
        ]
    )
    for entry in sorted(rust_direct, key=lambda item: (str(item["name"]), str(item["version"]))):
        license_value = entry.get("license_normalized") or entry.get("license") or NOASSERTION
        lines.append(f"- {entry['name']} {entry['version']} — {license_value}")
    lines.append("")
    lines.append("Direct web dependencies (declared in web/package.json, resolved in web/pnpm-lock.yaml)")
    lines.append("----------------------------------------------------------------------------------")
    for entry in sorted(npm_direct, key=lambda item: (str(item["name"]), str(item["version"]))):
        lines.append(
            f"- {entry['name']} {entry['version']} — {entry['license']} ({entry['scope']})"
        )
    lines.extend(
        [
            "",
            "Transitive dependencies",
            "------------------------",
            f"Rust packages in rust/Cargo.lock: {rust_total} total; direct entries are listed",
            "above and all packages are enumerated in SBOM.json with their lockfile",
            "checksum/source metadata. Packages without an inventory license assertion are",
            "marked NOASSERTION; consult upstream crate metadata and license files.",
            "Web transitive packages in web/pnpm-lock.yaml are not individually listed here;",
            "see the lockfile and upstream package metadata, and complete the inventory at VG-6.",
            "",
            "Deferred / not-yet-bundled components (pending VG-6 legal audit)",
            "---------------------------------------------------------------",
        ]
    )
    for entry in deferred:
        if not isinstance(entry, dict):
            continue
        name = entry.get("name", "unknown")
        status = entry.get("status", "status not recorded")
        license_value = entry.get("license", NOASSERTION)
        source = entry.get("source", "source not recorded")
        detail = entry.get("license_note") or entry.get("license_source")
        line = f"- {name}: {status}; License: {license_value}; Source: {source}"
        if detail:
            line += f". Note: {detail}"
        lines.append(line)
    lines.extend(
        [
            "",
            "\"Plin\" is a working codename pending trademark and namespace clearance.",
            "Plin does not claim endorsement by or affiliation with Valve, Visual Pinball,",
            "VPinFE, or other upstream projects.",
            "",
        ]
    )
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=Path(__file__).resolve().parents[2],
        help="Repository root (default: resolved from this script)",
    )
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=None,
        help="Output directory for NOTICES.txt, SBOM.json, and license-inventory.json (default: <repo>/legal)",
    )
    parser.add_argument(
        "--commit",
        default=None,
        help="Optional git commit recorded in SBOM metadata (deterministic when supplied)",
    )
    parser.add_argument(
        "--source-date-epoch",
        default=os.environ.get("SOURCE_DATE_EPOCH"),
        help="Optional SOURCE_DATE_EPOCH integer recorded as deterministic timestamp metadata",
    )
    args = parser.parse_args()

    repo_root = args.repo_root.resolve()
    out_dir = (repo_root / "legal") if args.out_dir is None else args.out_dir
    if not out_dir.is_absolute():
        out_dir = repo_root / out_dir
    out_dir = out_dir.resolve()

    inventory_path = repo_root / "legal/license-inventory.json"
    inventory = load_json(inventory_path)
    if inventory.get("schema") != INVENTORY_SCHEMA:
        fail(
            f"unsupported inventory schema {inventory.get('schema')!r}; expected {INVENTORY_SCHEMA!r}"
        )
    if inventory.get("status") != "walking-skeleton-pending-VG-6-legal-audit":
        fail("inventory status must remain walking-skeleton-pending-VG-6-legal-audit")

    product = inventory.get("product")
    if not isinstance(product, dict):
        fail("inventory missing product object")
    audit = inventory.get("audit")
    if not isinstance(audit, dict):
        fail("inventory missing audit object")
    deferred = inventory.get("deferred_components", [])
    if not isinstance(deferred, list):
        fail("inventory deferred_components must be a list")

    workspace = load_toml(repo_root / "rust/Cargo.toml")
    workspace_package = workspace.get("workspace", {}).get("package", {})
    if not isinstance(workspace_package, dict):
        fail("rust/Cargo.toml missing [workspace.package]")
    workspace_version = workspace_package.get("version")
    workspace_license = workspace_package.get("license")
    workspace_repository = workspace_package.get("repository")
    for key, value in (
        ("version", workspace_version),
        ("license", workspace_license),
        ("repository", workspace_repository),
    ):
        if not isinstance(value, str) or not value:
            fail(f"rust/Cargo.toml [workspace.package].{key} is missing")
    if product.get("version") != workspace_version:
        fail(
            "legal/license-inventory.json product.version does not match "
            f"rust/Cargo.toml workspace version ({product.get('version')!r} != {workspace_version!r})"
        )
    if product.get("license") != workspace_license:
        fail(
            "legal/license-inventory.json product.license does not match "
            f"rust/Cargo.toml workspace license ({product.get('license')!r} != {workspace_license!r})"
        )

    source_date_epoch: int | None = None
    if args.source_date_epoch is not None:
        try:
            source_date_epoch = int(args.source_date_epoch)
        except ValueError:
            fail(f"SOURCE_DATE_EPOCH must be an integer, got {args.source_date_epoch!r}")
        if source_date_epoch < 0:
            fail("SOURCE_DATE_EPOCH must be non-negative")

    components, npm_components, npm_direct = build_components(
        repo_root, workspace_license, workspace_repository, inventory
    )
    all_components = components + npm_components
    rust_direct = [
        entry
        for entry in inventory.get("direct_dependencies", [])
        if entry.get("ecosystem") == "rust"
    ]

    metadata_properties = [
        {"name": "plin:inventory-schema", "value": inventory["schema"]},
        {"name": "plin:inventory-status", "value": inventory["status"]},
        {"name": "plin:legal-audit-status", "value": "not-completed-pending-VG-6-AC-10"},
        {"name": "plin:note", "value": NOTICE_NOTE},
        {"name": "plin:transitive-license-status", "value": "NOASSERTION-unless-recorded-as-direct"},
    ]
    metadata: dict[str, Any] = {
        "tools": [
            {
                "vendor": "Plin",
                "name": "plin-generate-notices",
                "version": workspace_version,
            }
        ],
        "component": {
            "type": "application",
            "bom-ref": "plin",
            "name": "plin",
            "version": workspace_version,
            "licenses": license_object(workspace_license),
            "externalReferences": [
                {"type": "vcs", "url": workspace_repository},
                {"type": "license", "url": f"{workspace_repository}/blob/main/LICENSE"},
            ],
            "properties": [
                {"name": "plin:display-name", "value": "Plin"},
                {"name": "plin:copyright", "value": product.get("copyright", "")},
            ],
        },
    }
    if args.commit:
        metadata["properties"] = metadata_properties + [
            {"name": "plin:commit", "value": args.commit}
        ]
    else:
        metadata["properties"] = metadata_properties
    if source_date_epoch is not None:
        metadata["properties"].append(
            {"name": "plin:source-date-epoch", "value": str(source_date_epoch)}
        )
        metadata["timestamp"] = _dt.datetime.fromtimestamp(
            source_date_epoch, tz=_dt.timezone.utc
        ).strftime("%Y-%m-%dT%H:%M:%SZ")

    sbom: dict[str, Any] = {
        "bomFormat": "CycloneDX",
        "specVersion": SBOM_SPEC_VERSION,
        "version": 1,
        "metadata": metadata,
        "components": all_components,
    }

    notices_text = render_notices(
        inventory=inventory,
        product=product,
        workspace_version=workspace_version,
        workspace_license=workspace_license,
        workspace_repository=workspace_repository,
        rust_direct=rust_direct,
        npm_direct=npm_direct,
        deferred=deferred,
        rust_total=len(components),
    )

    sbom_json = json.dumps(sbom, indent=2, ensure_ascii=False) + "\n"
    # Validate before writing; the shell wrapper also runs python3 -m json.tool.
    json.loads(sbom_json)

    out_dir.mkdir(parents=True, exist_ok=True)
    (out_dir / "SBOM.json").write_text(sbom_json, encoding="utf-8", newline="\n")
    (out_dir / "NOTICES.txt").write_text(notices_text, encoding="utf-8", newline="\n")
    source_inventory = inventory_path.resolve()
    target_inventory = (out_dir / "license-inventory.json").resolve()
    if source_inventory != target_inventory:
        shutil.copyfile(source_inventory, target_inventory)
        target_inventory.chmod(0o644)

    print(
        f"generated-notices: {out_dir / 'NOTICES.txt'} and {out_dir / 'SBOM.json'} "
        f"(version {workspace_version}, {len(all_components)} components, "
        f"status {inventory['status']})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
