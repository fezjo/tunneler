#!/usr/bin/env python3
"""Measure the historical-discovery transfer through the Python bot stack.

Run from the repository root after building the route extension:

    python3 proboj/bench_history.py
"""
import argparse
import io
import sys
import time
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent / "bots"))
from lib.py.botlib import BaseBot
from lib.py.protocol import Protocol

WORLD_W = 768
WORLD_H = 384
INSET = 160
CHUNK = 512
PLAYER = "PLAYER 0 0 A 0 0 e 1000 1000 6 0 0 0 0 0"


def lines_for(cells, turn):
    by_type = {}
    for x, y, kind in cells:
        by_type.setdefault(kind, []).append((x, y))
    lines = [
        f"TURN {turn}",
        "ROUND 0",
        "WINS 0 0",
        "RESPAWNS 3 3",
        PLAYER,
    ]
    for kind, points in by_type.items():
        for start in range(0, len(points), CHUNK):
            chunk = points[start : start + CHUNK]
            lines.append(
                f"TERRAIN {kind} " + " ".join(f"{x}_{y}" for x, y in chunk)
            )
    return lines


def field():
    ox = WORLD_W - 1 - INSET
    oy = WORLD_H - 1 - INSET
    return [(x, y) for y in range(-oy, oy + 1) for x in range(-ox, ox + 1)]


def parse(bot, lines):
    text = "\n".join(lines) + "\n.\n"
    update = Protocol(io.StringIO(text), io.StringIO()).read_turn()
    bot._apply_turn(update)


def prepare(bot, points):
    bot._begin_turn()
    start = time.perf_counter()
    parse(bot, lines_for([(x, y, "D") for x, y in points], 1))
    bot._sync_planner()
    return (time.perf_counter() - start) * 1000.0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--cells", type=int, default=0)
    args = parser.parse_args()
    points = field()
    bot = BaseBot()
    build_ms = prepare(bot, points)

    changes = []
    for x, y in points:
        if (x + y) % 3 == 0:
            changes.append((x, y, "E"))
        elif (x + y) % 11 == 0:
            changes.append((x, y, "S"))
    if args.cells:
        changes = changes[: args.cells]
    block = lines_for(changes, 2)

    bot._begin_turn()
    start = time.perf_counter()
    with patch.object(bot, "_flush_terrain"):
        parse(bot, block)
    parse_ms = (time.perf_counter() - start) * 1000.0
    dig = list(bot._dig_cells)
    stone = list(bot._stone_cells)
    bot._dig_cells.clear()
    bot._stone_cells.clear()
    start = time.perf_counter()
    planner = bot.planner
    assert planner is not None
    if dig:
        planner.update_terrain_dig_keep_blocks(dig)
    dig_ms = (time.perf_counter() - start) * 1000.0
    start = time.perf_counter()
    if stone:
        planner.update_terrain_stone(stone)
    stone_ms = (time.perf_counter() - start) * 1000.0
    route_start = time.perf_counter()
    route = bot.route((200, 100))
    route_ms = (time.perf_counter() - route_start) * 1000.0

    print(f"known cells      {len(points)}")
    print(f"history cells    {len(changes)}")
    print(f"build            {build_ms:.1f} ms")
    print(f"history parse    {parse_ms:.1f} ms")
    print(f"dirt update      {dig_ms:.1f} ms ({len(dig)} cells)")
    print(f"stone update     {stone_ms:.1f} ms ({len(stone)} cells)")
    print(f"route            {route_ms:.1f} ms")
    print(f"route found      {route is not None}")


if __name__ == "__main__":
    main()
