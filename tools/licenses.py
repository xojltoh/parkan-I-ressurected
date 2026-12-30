#!/usr/bin/env python3
"""Writes the licenses of everything that is linked into the programs."""

import json
import subprocess
import sys
from pathlib import Path

WORDS = ("license", "licence", "copying", "copyright", "notice", "unlicense", "ofl", "ufl")


def texts(package):
    """The license files of a package, also of what it carries, such as fonts."""
    folder = Path(package["manifest_path"]).parent
    for path in sorted(folder.rglob("*")):
        if path.is_file() and path.suffix != ".rs" and path.name.lower().startswith(WORDS):
            yield path.relative_to(folder), path.read_text("utf-8", "replace").strip()


def main():
    host = next(
        line.split()[1]
        for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
        if line.startswith("host:")
    )
    command = ["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", host]
    data = json.loads(subprocess.check_output(command))
    own = set(data["workspace_members"])
    used, left = set(), list(own)
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    while left:
        name = left.pop()
        if name not in used:
            used.add(name)
            # Not what is only for tests.
            kinds = lambda dep: {kind["kind"] for kind in dep["dep_kinds"]}
            left += [dep["pkg"] for dep in nodes[name]["deps"] if kinds(dep) != {"dev"}]
    packages = [p for p in data["packages"] if p["id"] in used - own]
    parts, missing = [], []
    for package in sorted(packages, key=lambda package: (package["name"], package["version"])):
        title = f"{package['name']} {package['version']}: {package['license'] or 'see below'}"
        found = [f"[{path.as_posix()}]\n\n{text}" for path, text in texts(package)]
        if not found:
            missing.append(title)
        source = package["repository"] or f"https://crates.io/crates/{package['name']}"
        parts.append("\n\n".join([f"{'=' * 78}\n{title}\n{source}", *found]))
    if missing:
        print("only named, without a text of their own:", *missing, sep="\n  ", file=sys.stderr)
    Path(sys.argv[1]).write_text("\n\n".join(parts) + "\n", "utf-8", newline="\n")


if __name__ == "__main__":
    main()
