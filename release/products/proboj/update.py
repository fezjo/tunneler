#!/usr/bin/env python3
"""Update this install to the latest release. Your config, games, bots and
recordings are not touched; replaced files are kept under `.backup/`, which the
next update clears."""

import hashlib
import json
import os
import platform
import re
import shutil
import sys
import tarfile
import tempfile
import urllib.request

UPDATE_URL = "@UPDATE_URL@"
ROOT = os.path.dirname(os.path.abspath(__file__))
BACKUP_DIR = ".backup"
MANAGED = [
    "tunneler-net",
    "tunneler-proboj",
    "tunneler-scrim",
    "tunneler-net.exe",
    "tunneler-proboj.exe",
    "tunneler-scrim.exe",
    "web/dist",
    "docs",
    "route",
    "proboj/bots/lib",
    "update.py",
    "README.md",
    "LICENSE",
    "NOTICE",
    "config.example.json",
    "games.example.json",
    "VERSION",
]


def parse(version):
    return [int(part) for part in re.findall(r"\d+", version)]


def host_platform():
    system = {"linux": "linux", "darwin": "macos", "win32": "windows"}[sys.platform]
    arch = {"amd64": "x86_64", "arm64": "aarch64"}.get(
        platform.machine().lower(), platform.machine().lower()
    )
    return f"{system}-{arch}"


def fetch(url, path=None):
    with urllib.request.urlopen(url, timeout=60) as response:
        if path is None:
            return response.read()
        with open(path, "wb") as out:
            shutil.copyfileobj(response, out)


def remove(path):
    if os.path.isdir(path):
        shutil.rmtree(path)
    elif os.path.exists(path):
        os.remove(path)


def remove_old():
    for item in MANAGED:
        remove(os.path.join(ROOT, item) + ".old")


def install(staged, items):
    items = [item for item in items if os.path.exists(os.path.join(staged, item))]
    backup_root = os.path.join(ROOT, BACKUP_DIR)
    remove(backup_root)
    moved, placed = [], []
    try:
        for item in items:
            target = os.path.join(ROOT, item)
            if os.path.exists(target):
                backup = os.path.join(backup_root, item)
                os.makedirs(os.path.dirname(backup), exist_ok=True)
                os.rename(target, backup)
                moved.append((target, backup))
        for item in items:
            target = os.path.join(ROOT, item)
            os.makedirs(os.path.dirname(target), exist_ok=True)
            placed.append(target)
            shutil.move(os.path.join(staged, item), target)
    except OSError:
        for target in placed:
            remove(target)
        for target, backup in reversed(moved):
            os.rename(backup, target)
        remove(backup_root)
        raise


def main():
    remove_old()
    with open(os.path.join(ROOT, "VERSION")) as file:
        current = file.read().strip()
    latest = json.loads(fetch(UPDATE_URL))
    if parse(latest["version"]) <= parse(current):
        print(f"Already up to date ({current}).")
        return
    name = f"tunneler-proboj-{latest['version']}-{host_platform()}"
    archive = name + ".tar.gz"
    if archive not in latest["sha256"]:
        sys.exit(f"No {archive} in this release.")
    if not hasattr(tarfile, "data_filter"):
        sys.exit("Python 3.12 or newer is needed to unpack safely.")
    expected = latest["sha256"][archive]
    with tempfile.TemporaryDirectory() as tmp:
        path = os.path.join(tmp, archive)
        print(f"Downloading {archive}")
        fetch(UPDATE_URL.rsplit("/", 1)[0] + "/" + archive, path)
        with open(path, "rb") as file:
            if hashlib.sha256(file.read()).hexdigest() != expected:
                sys.exit("Checksum mismatch; nothing was changed.")
        with tarfile.open(path) as tar:
            tar.extractall(tmp, filter="data")
        staged = os.path.join(tmp, name)
        install(staged, MANAGED)
    print(f"Updated {current} -> {latest['version']}")


if __name__ == "__main__":
    main()
