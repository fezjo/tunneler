# Bots and arena

## TLDR

```sh
# build
cargo build --release -p tunneler-agent
cargo build --release -p tunneler-net
cd route && cargo build --release
cp target/release/libtunneler_route.so python/tunneler_route.so
cd ..

# 20 scrims; p matches pynimal, c matches cinimal
./target/release/tunneler-scrim --matches 20 --bots proboj/bots \
  --setup "p c" --no-record

# one local competition match
./target/release/tunneler-proboj --spawn --turns 5000 --timeout-ms 100 \
  --player 'a=python3 proboj/bots/pynimal.py' \
  --player 'b=python3 proboj/bots/pynimal.py'

# under the official runner
./ksp-proboj/runner -config proboj/config.json -games proboj/games.json

# archive a Python bot for submission
tar -czf mybot.tar.gz --exclude='__pycache__' -C proboj/bots pynimal.py lib
# or a C++ bot
tar -czf mybot.tar.gz -C proboj/bots cinimal.cpp lib/cpp
```

The judge provides the route planner. Do not include `route/` in the archive.

`bots/` holds the Python and C++ starters, which route with the Rust planner
through the `tunneler_route` pyo3 extension, and the shared `lib/`.
`roster.json` maps each bot's stable id to its display name and file.

## Build

```sh
cargo build --release -p tunneler-agent
cd route && cargo build --release
cp target/release/libtunneler_route.so python/tunneler_route.so
```

## One match

```sh
./target/release/tunneler-scrim --turns 5000 --timeout-ms 100 --setup "p c"
```

`turns` is the turn cap and `timeout-ms` the base per-turn budget (100 ms by
default). Each match is recorded to `proboj/matches/`; open it in the browser
client's replay section with IMPORT FILE or IMPORT FOLDER.

Entrant numbers follow `proboj/bots/roster.json` order: the listed bots first,
then `goodboy`. `--setup` takes one word per team, with
commas joining bots on the same team, and accepts unique name prefixes, e.g.
`p c` for `pynimal` against `cinimal`; prefixes survive adding bots, while
numbers shift. `--bots` points `tunneler-scrim` at another folder; without a
roster there, the folder's `.py` and `.cpp` files are scanned in path order.

The Rust external goodboy front-end is built with
`cargo build --release -p tunneler-agent --bin tunneler-proboj-goodboy` and used
as a player command.

## Writing a bot

Subclass `BaseBot` from `bots/lib/py/botlib.py`, implement `decide`, and call
`self.act(move, fire)`. A bot is one file in `bots/` plus one `roster.json`
entry; `lib/` is shared and never scanned as an entrant.

The C++ starter is `bots/cinimal.cpp`; it includes the header-only
`bots/lib/cpp/botlib.hpp` and uses the Rust planner through `route/capi/`.
Scrim compiles C++ entrants with `g++ -std=c++17 -O2`.

The route planner is provided by the judge after submission. Do not put
`route/` in a bot archive. You may modify `lib/` or `lib/cpp/` and include it.

```json
{"id": "kmqazx", "name": "pynimal", "file": "pynimal.py"}
```

`id` is a 6-letter random string and never changes. To rename a bot, change its
`file` or `name`. To add a bot, append an entry. Ids and names must be unique.

Useful helpers: `route`, `window`, `route_valid`, `clear_goal`, `can_step`,
`is_digging`, `say`, `dbg_*`, plus `me`, `allies`, `living_enemies`,
`known_enemies`, `bullets`, `terrain`, `timing`.

`self.timing` records read, parse, sync, decide, reply and total turn time in
milliseconds. Each phase has `last` and `max8`; `max8` is the largest of the
last eight turns. `self.timing.report()` returns a table. Both bot libraries
add a `TIMING` line to every reply, and the debug overlay shows it.

## Files

| file | purpose |
| --- | --- |
| `bots/roster.json` | stable id, name and file for each bot |
| `bots/lib/py/protocol.py` | wire framing, tags and replies |
| `bots/lib/py/botlib.py` | bot state, planner grid, geometry, overlay |
| `bots/*.py` | the starter bots |
| `package_bot.py` | pack a bot and its local imports into a `.tar.gz` |
| `replay_filter.py` | keep only some bots' debug output in a recording |
