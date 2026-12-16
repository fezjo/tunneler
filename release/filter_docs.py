#!/usr/bin/env python3
"""Filter docs in place for one of three outputs: internal, play or proboj.

Markers select a subset of outputs:
  <!-- doc:internal --> ... <!-- /doc -->
  <!-- doc:play --> ... <!-- /doc -->
  <!-- doc:proboj --> ... <!-- /doc -->
  <!-- doc:play,proboj --> ... <!-- /doc -->
  <!-- doc:internal,play --> ... <!-- /doc -->

Unmarked text belongs to all three outputs. Markers nest: an inner block is
also limited by its parent. The marker lines are removed.
"""
import re
import sys
from pathlib import Path

OPEN = re.compile(r"^<!--\s*doc:([a-z,\s]+)\s*-->$")
CLOSE = re.compile(r"^<!--\s*/doc\s*-->$")
KNOWN = {"internal", "play", "proboj"}


def parse_targets(spec: str) -> set[str]:
    targets = {part for part in re.split(r"[,\s]+", spec.strip()) if part}
    if not targets:
        raise SystemExit("empty doc target")
    unknown = targets - KNOWN
    if unknown:
        raise SystemExit(f"unknown doc target: {', '.join(sorted(unknown))}")
    return targets


def filter_file(path: Path, target: str) -> None:
    out = []
    stack: list[bool] = []
    include = True
    for line in path.read_text().splitlines(keepends=True):
        text = line.strip()
        opened = OPEN.fullmatch(text)
        if opened:
            stack.append(include)
            include = include and target in parse_targets(opened.group(1))
            continue
        if CLOSE.fullmatch(text):
            if not stack:
                raise SystemExit(f"{path}: unmatched close marker")
            include = stack.pop()
            continue
        if include:
            out.append(line)
    if stack:
        raise SystemExit(f"{path}: unclosed marker")
    path.write_text("".join(out))


def main() -> None:
    target = sys.argv[1]
    if target not in KNOWN:
        raise SystemExit("target must be internal, play or proboj")
    for name in sys.argv[2:]:
        filter_file(Path(name), target)


if __name__ == "__main__":
    main()
