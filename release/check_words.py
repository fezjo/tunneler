#!/usr/bin/env python3
"""Fail when a staged Proboj package contains a banned word."""
import sys
from pathlib import Path

TEXT = {".md", ".txt", ".py", ".hpp", ".cpp", ".json", ".service"}


def main() -> int:
    root = Path(sys.argv[1])
    words = [
        line.strip()
        for line in Path(sys.argv[2]).read_text().splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]
    hits = []
    for path in sorted(root.rglob("*")):
        if not path.is_file() or path.suffix not in TEXT:
            continue
        for number, line in enumerate(
            path.read_text(errors="replace").splitlines(), 1
        ):
            low = line.lower()
            for word in words:
                if word.lower() in low:
                    hits.append(f"{path.relative_to(root)}:{number}: {word}")
    if hits:
        print("\n".join(hits))
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
