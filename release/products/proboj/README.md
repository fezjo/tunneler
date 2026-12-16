# Tunneler Proboj

The game, the Proboj competition server, and the starter kit.

## TLDR

All commands a contestant normally needs:

```sh
# setup
tar -xzf tunneler-proboj-*.tar.gz
cd tunneler-proboj-*/

# Python bots need no build; edit proboj/bots/pynimal.py.
# The starter finds the bundled route/python extension.
# C++ bots are compiled with g++ automatically by scrim and the lobby.

# 20 scrims on consecutive seeds; p matches pynimal
./tunneler-scrim --matches 20 --bots proboj/bots --setup "p p" --no-record

# one competition match locally
./tunneler-proboj --spawn --turns 5000 --timeout-ms 100 \
  --player 'a=python3 proboj/bots/pynimal.py' \
  --player 'b=python3 proboj/bots/pynimal.py'

# under the official runner (after building ksp-proboj)
cp config.example.json config.json
cp games.example.json games.json
./ksp-proboj/runner -config config.json -games games.json

# game server and replay viewer
./tunneler-net
# open http://localhost:1989/?open=replays

# archive a Python bot for submission; use the required name/format
tar -czf mybot.tar.gz --exclude='__pycache__' -C proboj/bots pynimal.py lib
# or a C++ bot
tar -czf mybot.tar.gz -C proboj/bots cinimal.cpp lib/cpp

# full option lists
./tunneler-proboj --help
./tunneler-scrim --help
```

`--setup` tokens are entrant numbers or unique name prefixes. `p,p` is
pynimal against itself; add your bot file and use its prefix, e.g. `p,mybot`.
`--bots DIR` scans another folder.

## Updating

```sh
python3 update.py
```

It downloads the latest release for your platform, checks its checksum and
replaces the binaries, `web/dist`, `docs`, `route` and `proboj/bots/lib`. Your
`config.json`, `games.json`, bots and recordings stay as they are. Replaced files
are kept under `.backup/` until the next update wipes that directory; if you
edited `proboj/bots/lib`, copy your changes back from `.backup/proboj/bots/lib`.

## Recommended reading

1. This `README.md` — setup, running matches and submitting a bot.
2. `docs/rules/en.md` — game rules and scoring.
3. `docs/PROBOJ.md` — protocol, fog, the bot view and writing a bot.
4. `proboj/bots/README.md` — starter layout.
5. `proboj/bots/pynimal.py` or `proboj/bots/cinimal.cpp` — a complete starter.
6. `route/README.md` and `route/spec/README.md` — planner API and cost model.
7. `proboj/bots/lib/py/README.md` or `proboj/bots/lib/cpp/README.md`, then
   `proboj/bots/lib/py/botlib.py` or `proboj/bots/lib/cpp/botlib.hpp` — library
   API and the code you extend.

Contents:

- `tunneler-net` — the game server and browser client. Plays online matches and
  replays. Bots from `proboj/bots` can be added to a room.
- `tunneler-proboj` — the Proboj game server for the official runner.
- `tunneler-scrim` — local multi-match tool for A/B testing bots.
- `proboj/bots/` — the Python and C++ starters and `lib/` helpers.
- `route/` — the `tunneler_route` planner: Python wheel and C ABI library.
- `docs/` — the Proboj protocol and the public rules.

## Play the game

```sh
./tunneler-net
```

Open `http://localhost:1989/`. The lobby hosts or joins online rooms, including
`DIRECT` peer matches. The Proboj UI is enabled by default in this package; it
is stored with the normal settings and can be toggled in the options.

Environment variables are the same as the normal game server:

- `TUNNELER_ADDR`, `TUNNELER_WEB`, `TUNNELER_RECORDINGS`
- `TUNNELER_PUBLIC`, `TUNNELER_STUN`
- `TUNNELER_CONTENDERS` — defaults to `proboj/bots`
- `TUNNELER_PROFILE`

## Run a competition match

Under [`ksp-proboj`](https://github.com/trojsten/ksp-proboj), point the game's
`server` at `./tunneler-proboj`. See `config.example.json` and
`games.example.json`. The full protocol is in `docs/PROBOJ.md`.

For a local match without the Go runner:

```sh
./tunneler-proboj --spawn --turns 5000 --timeout-ms 100 \
  --player alpha=./proboj/bots/pynimal.py \
  --player bravo=./proboj/bots/pynimal.py
```

`./tunneler-proboj --help` lists every option.

## A/B test bots

`tunneler-scrim` runs a lineup over consecutive seeds and prints per-match
stats plus a mean table.

```sh
./tunneler-scrim --matches 20 --bots proboj/bots \
  --setup "p p" --no-record
```

`--setup` groups bots by team. Each token is an entrant number or a unique name
prefix; `p,p` is pynimal against itself. Prefixes survive adding bots to the
folder; numbers follow the printed entrant order. Use `--record-dir` to keep
recordings.

## Starter bots

`proboj/bots/pynimal.py` is the Python starter. It uses `lib/py/botlib.py` and the
route planner.

`proboj/bots/cinimal.cpp` is the C++ starter. It uses the header-only
`lib/cpp/botlib.hpp` and is compiled with `g++ -std=c++17 -O2`.

The Python starter finds the bundled extension in `route/python/`. The wheel in
`route/dist/` is for use outside the package or when you move the bot.

The wheel is stable-ABI (`abi3-py39`). Native packages include one for their
platform; a cross-built package may omit it. Build it with maturin from
`route/python` in the Tunneler repository when needed.

## Route planner

Python bots can use the `tunneler_route` wheel in `route/dist/`:

```sh
pip install route/dist/tunneler_route-*.whl
```

C++ bots load `libtunneler_route_capi` from `route/capi/`,
`route/target/release/` or `route/target/debug/`, or from the path in
`TUNNELER_ROUTE_LIB`.

The judge provides this planner after submission. Do not include `route/` in a
bot archive. A submitted C++ bot finds the judge's library through
`TUNNELER_ROUTE_LIB` or under `route/` in its working directory. You may modify
`lib/` and include it.

See `route/README.md` and `route/spec/README.md` for the API and the cost
model.

## Replays

The server writes `.tun` recordings to `recordings/`. Open the client, choose
REPLAYS, and import a file or folder from that directory. `?open=replays` opens that screen at boot.

## License

AGPL-3.0-or-later. See `LICENSE` and `NOTICE`.
