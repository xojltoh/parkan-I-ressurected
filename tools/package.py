#!/usr/bin/env python3
"""Packs the built programs for this system, as the launcher expects them.

The launcher only knows the names below, see `starter/src/install.rs` and
`release.rs`; old launchers have to understand new packages.
"""

import platform
import plistlib
import re
import shutil
import subprocess
import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PROGRAMS = ("parkan", "parkan-viewer", "parkan-launcher", "parkan-data")
SYSTEM = {"Darwin": "macos", "Windows": "windows", "Linux": "linux"}[platform.system()]
MACHINE = {"arm64": "aarch64", "AMD64": "x86_64"}.get(platform.machine(), platform.machine())


def version():
    text = (ROOT / "Cargo.toml").read_text("utf-8")
    return re.search(r'^version = "([0-9.]+)"$', text, re.M)[1]


def bundle(folder):
    """The application for macOS; returns where the programs go."""
    contents = folder / "Parkan.app/Contents"
    programs = contents / "MacOS"
    programs.mkdir(parents=True)
    info = {
        "CFBundleExecutable": "parkan",
        "CFBundleIdentifier": "io.github.xojltoh.parkan",
        "CFBundleName": "Parkan",
        "CFBundleDisplayName": "Parkan",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version(),
        "CFBundleVersion": version(),
        "LSApplicationCategoryType": "public.app-category.games",
        "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    return programs


def sign(app):
    # Without an owner, but Apple's processors run nothing unsigned.
    for program in PROGRAMS[1:]:
        subprocess.check_call(["codesign", "-f", "-s", "-", app / "Contents/MacOS" / program])
    subprocess.check_call(["codesign", "-f", "-s", "-", app])
    subprocess.check_call(["codesign", "--verify", "--strict", "--deep", app])


def main():
    target = ROOT / "target/release"
    work = ROOT / "target/package"
    shutil.rmtree(work, ignore_errors=True)
    files = work / "files"
    is_mac = SYSTEM == "macos"
    texts = files if is_mac else files / "Parkan"
    programs = bundle(files) if is_mac else texts
    texts.mkdir(parents=True, exist_ok=True)
    end = ".exe" if SYSTEM == "windows" else ""
    for program in PROGRAMS:
        shutil.copy2(target / (program + end), programs)
    shutil.copy(ROOT / "LICENSE", texts)
    shutil.copy(ROOT / "README.md", texts)
    subprocess.check_call([sys.executable, ROOT / "tools/licenses.py", texts / "LICENSES-OTHERS.txt"])
    if is_mac:
        sign(files / "Parkan.app")
    package = work / f"parkan-{SYSTEM}-{MACHINE}.zip"
    with zipfile.ZipFile(package, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as archive:
        for path in sorted(files.rglob("*")):
            if path.is_file():
                archive.write(path, path.relative_to(files).as_posix())
    # What was packed is what was meant.
    program = programs / ("parkan" + end)
    answer = subprocess.check_output([program, "--version"], text=True).strip()
    if answer != version():
        sys.exit(f"the program says {answer!r}, not {version()}")
    print(package)


if __name__ == "__main__":
    main()
