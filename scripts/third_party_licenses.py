#!/usr/bin/env python3
"""Writes the list of open source libraries built into the PortaCap app.

The app shows this list under Help > Open Source Licenses. Run it again whenever
Cargo.lock changes; CI fails if the checked-in list is out of date.

One list per system the app is built for, because each binary contains different
libraries (AVFoundation bindings on macOS, the `windows` crates on Windows, GPUI's UIKit
platform on iPadOS). Only
libraries compiled into the app binary are listed: normal dependencies of
`portacap-app`, followed through the lock file for that system's target. Build-time-only
tools (build scripts, procedural macros) and test-only crates are left out.

Usage: scripts/third_party_licenses.py [--check]
Output: crates/portacap-app/resources/third_party_licenses-<system>.tsv
        (name, version, license expression, repository URL; tab separated)
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RESOURCES = ROOT / "crates/portacap-app/resources"
APP_PACKAGE = "portacap-app"
# System name (used in the file name) and the Rust target its release is built for.
TARGETS = {
    "macos": "aarch64-apple-darwin",
    "windows": "x86_64-pc-windows-msvc",
    "ios": "aarch64-apple-ios",
}


def load_metadata(target):
    command = [
        "cargo", "metadata", "--format-version", "1", "--locked",
        "--filter-platform", target,
    ]
    # Cargo writes UTF-8; Python on Windows would otherwise read it in the local code page and
    # fail on the first character outside it.
    output = subprocess.run(command, cwd=ROOT, check=True, capture_output=True, encoding="utf-8")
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
    is_check = "--check" in sys.argv
    is_out_of_date = False
    for system, target in TARGETS.items():
        output = RESOURCES / f"third_party_licenses-{system}.tsv"
        text = render(load_metadata(target))
        # Text mode reads CRLF as LF, so a Windows checkout with core.autocrlf compares equal.
        current = output.read_text(encoding="utf-8") if output.exists() else ""
        name = output.relative_to(ROOT).as_posix()
        if is_check:
            if current != text:
                print(f"{name} is out of date; run scripts/third_party_licenses.py")
                is_out_of_date = True
            continue
        if current == text:
            print(f"{name} is already current ({len(text.splitlines())} libraries)")
            continue
        output.write_text(text, encoding="utf-8", newline="\n")
        print(f"wrote {len(text.splitlines())} libraries to {name}")
    return 1 if is_out_of_date else 0


if __name__ == "__main__":
    sys.exit(main())
