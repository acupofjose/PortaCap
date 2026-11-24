#!/usr/bin/env python3
"""Writes the list of open source libraries built into the PortaCap app.

The app shows this list under Help > Open Source Licenses. Run it again whenever
Cargo.lock changes; CI fails if the checked-in list is out of date.

Only libraries compiled into the macOS app binary are listed: normal dependencies of
`portacap-app`, followed through the lock file, for Apple Silicon. Build-time-only
tools (build scripts, procedural macros) and test-only crates are left out.

Usage: scripts/third_party_licenses.py [--check]
Output: crates/portacap-app/resources/third_party_licenses.tsv
        (name, version, license expression, repository URL; tab separated)
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "crates/portacap-app/resources/third_party_licenses.tsv"
APP_PACKAGE = "portacap-app"
TARGET = "aarch64-apple-darwin"


def load_metadata():
    command = [
        "cargo", "metadata", "--format-version", "1", "--locked",
        "--filter-platform", TARGET,
    ]
    output = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, text=True)
    return json.loads(output.stdout)


def shipped_package_ids(metadata):
    """Package ids reachable from the app through normal (not build or dev) dependencies."""
    nodes = {node["id"]: node for node in metadata["resolve"]["nodes"]}
    packages = {package["id"]: package for package in metadata["packages"]}
    start = next(p["id"] for p in metadata["packages"] if p["name"] == APP_PACKAGE)
    seen, stack = set(), [start]
    while stack:
        package_id = stack.pop()
        if package_id in seen:
            continue
        seen.add(package_id)
        for dependency in nodes[package_id]["deps"]:
            is_normal = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            target = packages[dependency["pkg"]]
            is_macro = any("proc-macro" in t["kind"] for t in target["targets"])
            if is_normal and not is_macro:
                stack.append(dependency["pkg"])
    return seen, packages


def render(metadata):
    ids, packages = shipped_package_ids(metadata)
    workspace = set(metadata["workspace_members"])
    rows = []
    for package_id in ids:
        if package_id in workspace:
            continue
        package = packages[package_id]
        license_text = package.get("license") or "see repository"
        repository = package.get("repository") or package.get("homepage") or ""
        fields = [package["name"], package["version"], license_text, repository]
        rows.append("\t".join(field.replace("\t", " ").strip() for field in fields))
    rows.sort(key=str.lower)
    return "\n".join(rows) + "\n"


def main():
    text = render(load_metadata())
    if "--check" in sys.argv:
        current = OUTPUT.read_text() if OUTPUT.exists() else ""
        if current != text:
            print(f"{OUTPUT.relative_to(ROOT)} is out of date; run scripts/third_party_licenses.py")
            return 1
        return 0
    OUTPUT.write_text(text)
    print(f"wrote {len(text.splitlines())} libraries to {OUTPUT.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
