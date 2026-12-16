#!/usr/bin/env python3
"""Package a bot and the local modules it uses as a tar.gz archive."""

import argparse
import ast
import re
import tarfile
from pathlib import Path

INCLUDE = re.compile(r'^\s*#\s*include\s*"([^"]+)"', re.MULTILINE)


def keep(info):
    if "__pycache__" in Path(info.name).parts:
        return None
    return info if info.isfile() or info.isdir() else None


def python_imports(path):
    try:
        tree = ast.parse(path.read_text())
    except SyntaxError as err:
        raise SystemExit(f"{path}: {err}") from err
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            for alias in node.names:
                yield alias.name
        elif isinstance(node, ast.ImportFrom) and node.module and not node.level:
            yield node.module
            for alias in node.names:
                if alias.name != "*":
                    yield f"{node.module}.{alias.name}"


def collect(bot, extra=()):
    root = bot.parent
    files = {}

    def add(path):
        try:
            rel = path.resolve().relative_to(root.resolve())
        except ValueError:
            return
        if path.resolve() == bot.resolve():
            return
        if rel.parts and rel.parts[0] != "lib":
            files[rel.as_posix()] = path

    pending = [bot]
    while pending:
        path = pending.pop()
        if path.suffix == ".py":
            for module in python_imports(path):
                parts = module.split(".")
                for index in range(1, len(parts)):
                    init = root.joinpath(*parts[:index]) / "__init__.py"
                    if init.is_file() and init not in files.values():
                        add(init)
                        pending.append(init)
                base = root.joinpath(*parts)
                for candidate in (base.with_suffix(".py"), base / "__init__.py"):
                    if candidate.is_file() and candidate not in files.values():
                        add(candidate)
                        pending.append(candidate)
        elif path.suffix in (".cpp", ".hpp", ".h"):
            for name in INCLUDE.findall(path.read_text()):
                candidate = path.parent / name
                if candidate.is_file() and candidate not in files.values():
                    add(candidate)
                    pending.append(candidate)
    for item in extra:
        path = Path(item)
        if path.is_dir():
            for candidate in path.rglob("*"):
                if candidate.is_file():
                    files[candidate.relative_to(path.parent).as_posix()] = candidate
        elif path.is_file():
            files[path.name] = path
    return files


def package(bot, out=None, extra=()):
    bot = Path(bot)
    if bot.suffix not in (".py", ".cpp"):
        raise SystemExit(f"expected a .py or .cpp bot, got {bot}")
    out = Path(out) if out else bot.with_suffix(".tar.gz")
    files = collect(bot, extra)
    library = bot.parent / "lib"
    with tarfile.open(out, "w:gz") as archive:
        archive.add(bot, arcname=f"bot{bot.suffix}", filter=keep)
        for name, path in sorted(files.items()):
            archive.add(path, arcname=name, filter=keep)
        if library.is_dir():
            archive.add(library, arcname="lib", filter=keep)
    return out


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bot", help="path to a .py or .cpp bot")
    parser.add_argument("--out", help="output file, default <bot>.tar.gz")
    parser.add_argument(
        "--include",
        action="append",
        default=[],
        help="extra file or directory to put in the archive (repeatable)",
    )
    args = parser.parse_args()
    path = package(args.bot, args.out, args.include)
    print(path)


if __name__ == "__main__":
    main()
