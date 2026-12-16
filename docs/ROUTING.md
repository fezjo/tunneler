# Route planning

This document covers the route planner, how the game's bots use it, and its
measurements.

The planner is the standalone `route/rust` crate. `route/python` is a pyo3
binding to that crate and `route/capi` is a C ABI for native bots. The cost
model, algorithm, invariants and API are specified in `route/spec/README.md`.

## Test maps

`route/tests/fixtures/human/` holds 13 maps taken from recorded human matches
with at least four humans and no bot seats: 1024x512, except `bbcacac7` at
1280x768. Each is the last keyframe of a round, so the terrain carries the mess
of all earlier rounds. `manifest.tsv` lists each game, round, tick and the base
endpoints. Maps start at base 0 and end at base 1.

`route/tests/fixtures/` also holds small synthetic maps with golden results; see
`route/tests/README.md`.

## Cost model

Constants from the Rust core:

| action | time | energy |
|---|---:|---:|
| free movement through empty tunnel | 4 ticks | 40 |
| normal dig | 12 ticks | 100 |
| fast dig (fire while digging) | 4 ticks | 340 |

Turning has no planner cost. A turn while moving is free. If the tank cannot
rotate in place, the simulator takes the requested move or dig directly; that
cost is already the movement edge. The from-rest turn grace is not modelled.

Fast digging uses the free-movement speed. The shot costs 600 energy every
8 ticks; a fast-dig step is 4 ticks, so the amortized shot cost is 300 per
pixel plus 40 for movement. Normal digging is 12 ticks and 100 energy per
pixel.

The simulation matches these numbers: 5 energy per idle tick, 20 per move or
dig action, 600 per shot every 8 ticks, 6 shots in flight. A 600-tick fast-dig
run measured 50,980 energy over 149 px, 342.15 per pixel; the steady-state rate
is 340. Short dirt segments cost more per pixel because shots are quantised
(about 640 for 1 px, 440 for 3 px); the planner charges 340 everywhere.

The planner searches cells. A path's cost is the sum of its movement and dig
edges; a direction change adds nothing. `Planner::path_cost` is the exact sum
of the path edges, in whole turns (rounded up) and normalized `0..1000` energy.

The search scalar is:

```
cost = ticks * 1000 + price * energy
```

`price` is an integer exchange rate. `price = 0` is the minimum-time route and
a large price such as 1000 is the minimum-energy route. It is a tool for
comparing two specific routes, not a guarantee of energy left for a fight or a
retreat:

- A small price makes the search time-biased and can cut through dirt instead
  of using a predug tunnel.
- A large price saves energy but can choose a long detour.

The fast/normal choice is made per edge. For one dirt pixel the threshold is
`8 ticks / 240 energy = 0.0333`, price 34. Below it the search fast-digs every
dirt edge; above it, normal-dig everywhere. A single price therefore gives
all-or-nothing fast digging.

## Algorithm

### Fine graph

The map is a pixel grid with terrain:

- empty tunnel: passable, cheap;
- dirt: passable, normal or fast digging;
- rock, border, base walls: solid;
- water: solid for the tank;
- lava: passable but avoided; cells near it are masked out.

For each cell and direction the planner precomputes whether the tank sprite
would hit solid terrain and whether it touches dirt. A `clear` mask (no solid
within the tank's reach) and a `near_lava` mask are built with summed-area
tables. Unknown cells from a bot's view are dirt.

### Portal graph

The map is divided into 64x64 blocks. Each block exposes boundary portals every
3 pixels. Inside each block, one cell-only Dijkstra per source portal computes
the cost to the block's other portals. The abstract A\* walks portal nodes with:

- intra-block edges: cell-only portal-to-portal distance;
- inter-block edges: the fine step across the shared boundary.

The result is stitched into a fine path.

The heuristic is `min_step * Chebyshev(portal, goal)`, where `min_step` is the
cheapest possible fine edge. Every edge costs at least that, so the heuristic is
admissible and consistent; at `weight=1` the search returns the graph optimum.
A larger weight expands fewer portals and may return a costlier route; the
Python and C++ bot libraries default to weight 4.

### Block rows

Cached block data is one cell-only portal row per source portal, built on
demand. The exact window and `path_cost` use the same cell edges. A block where
every cell has the same per-direction edge cost and no intra-block edge is
blocked is solved analytically: the cheapest path is either all straight steps
or as many diagonals as fit. Stones, base walls and tunnels keep the Dijkstra.

Rows are cached for `max_prices` price levels (default 2). A bot that
alternates more price levels rebuilds cold block rows on every switch and loses
the warm-route speed; raise the cap with the constructor or `set_max_prices(n)`.

### Home field

A `HomeField` is a base-rooted portal Dijkstra that stores a distance and
successor per portal. A query runs a fine cell search from the tank to the
portals of its block, picks the portal minimizing `local + field`, and stitches
the local path to the successor chain. A same-block query also considers the
direct in-block path and keeps it only if it is no costlier than the portal
route. Digging only lowers true costs, so a stale field overestimates the path
home, never underestimates it.

### Exact window

`Planner::window` runs an exact fine A\* in a square of the given radius
(96 px for the bots) around the tank. The window is multi-goal: it takes every
long-route cell inside the square, drops cells closer than the minimum goal
distance (1 px unless `Follow::set_min_goal_distance` changes it), and for each
candidate adds the remaining long-route cost along the route, without the
caller's costs. A\* minimizes `cost from the tank + remaining route
cost`, so it can choose a cell before or after danger instead of being pinned to
a fixed lookahead. The long route is a guide, not a path to follow faithfully;
the fine search finds the true path inside the window. The walk is therefore
usually slightly cheaper than the portal route.

The window ends on the route cell with the lowest total, so with no costs it
ends on the goal whenever the goal is inside the square. Extra costs count only
on the walked part, so a window never pays them to reach a cell it could stop
before: when a costly area covers the goal, the window ends at its edge.

`window_costs` takes a sparse list of `CellCost` values from the caller:
`Blocked` cells are impassable (the start cell is always allowed) and `Extra`
adds a saturating cost for entering a cell. `window_to_costs` plans to one
explicit goal with the same overlay.

`Follow` is the reusable template: it holds the long route and the exact
window, re-plans the window on a caller-chosen cadence, advances its cursors by
index as cells are reached, and returns the path to follow. The window reuses
its blocked and extra buffers between replans.

### Terrain updates

- `update_terrain_dig(cells)` turns dirt into empty. It patches the
  per-direction edge tables for every destination cell whose sprite box contains
  a dug cell and drops the affected block rows. The portal list does not change
  because dirt is passable.
- `update_terrain_dig_keep_blocks(cells)` applies the same patch but keeps
  cached rows. A stale row can only overestimate and no route becomes
  impassable; the exact window corrects locally.
- `update_terrain_stone(cells)` turns unknown or dirt cells into rock. It
  patches the masks, the edge tables and the block caches. A stone on a portal
  rebuilds the portal list and invalidates every `HomeField`.
- `route_valid(path)` checks each consecutive pair against the current masks. A
  stone on the route makes it false and the bot routes again; a stone off the
  route leaves it valid.

Only dirt and stone have incremental updates. A remap, cheat paint or restore
that changes water, base walls or lava needs a fresh `Planner`.

## How the game uses it

The in-process bot is goodboy (`crates/tunneler-goodboy/src/lib.rs`). It picks
a goal cell where a facing fits and starts with `Planner::route`. If that route
fails and the goal is inside the window radius, it uses the exact
`window_to_costs` search. A goal that still fails leaves the long route at the
start cell for `step_out` to make progress until the next decision.

It applies the simulation's dug-cell log with `update_terrain_dig_keep_blocks`,
so digging never drops cached portal rows and a replan does not scan the map.
A non-dig terrain revision rebuilds the planner from the current world.

### Attack price

Goodboy picks the price of each route:

- `price=1000`, minimum energy, when it retreats or when its energy minus the
  estimated way home leaves no reserve.
- `price=2` otherwise: fast digging is still on (the fast/normal threshold is
  price 34), but an equal-time route that digs less wins, so an existing tunnel
  is preferred over digging a fresh one.

The way-home estimate walks a `price=1000` `HomeField`, which is dropped on any
terrain change the planner cannot patch.

### Danger

`crates/tunneler-goodboy/src/geometry.rs` builds the `CellCost` list: other tanks and remembered
mines are `Blocked`, and close enemies, enemy muzzle rays and bullet paths get a
large finite `Extra` cost. Danger is therefore an extension of the bot, not part
of the planner.

Danger steering checks three things for the next step: a live enemy within 6 px,
an enemy muzzle ray within 96 px, and a bullet ray within 96 px. A ray stops on
terrain that blocks shots, but the impact cell itself is checked against the
tank hitbox first. The bot follows the window's step even when that cell is
dangerous, because the window priced the danger when it was planned. The long
route has no danger term, so the bot keeps a local veto while it steers along
the long route. `step_out` ranks steps by danger, and tank occupancy is handled
only by `can_step`.

The danger layer only needs a band around enemy lines of fire, not the whole
map. A bullet covers 4 px per 18 Hz DOS frame, which is 1 px per tick (√2
diagonally). Free movement is 4 ticks per pixel and digging is 12; a hit needs
`distance(center) < 4`, so the hitbox is a 3 px radius. The bot re-plans the
window once per bot turn, so a dodge started at the next decision costs one
interval more.

To clear a bullet by k pixels, the tank needs 4k ticks in free space or 12k
ticks digging. The bullet is still 1 px/tick away, so the dodge is possible
only if it is detected at least that many pixels out:

| dodge | free ticks | dig ticks | detect free | detect digging |
|---:|---:|---:|---:|---:|
| 1 px | 4 | 12 | 12 px | 20 px |
| 2 px | 8 | 24 | 16 px | 32 px |
| 3 px | 12 | 36 | 20 px | 44 px |
| 4 px | 16 | 48 | 24 px | 56 px |
| 5 px | 20 | 60 | 28 px | 68 px |
| 6 px | 24 | 72 | 32 px | 80 px |
| 7 px | 28 | 84 | 36 px | 92 px |

Diagonal bullets are not a worse case. A diagonal bullet covers √2 px per step,
but a diagonal dodge step also covers √2, so the tick counts above hold per
cell. In Euclidean pixels the two cases are within a few px of each other: about
36 px orthogonal and 40 px diagonal for the 7 px dodge in free space, 92 and 96
while digging. A 96 px radius window (`DANGER_HORIZON`) therefore covers even
the worst full-width digging dodge, with about 4 px to spare. Beyond the horizon
a bullet fired now cannot arrive before the tank clears the line.

A dodge by digging is expensive: 340 energy per pixel, so a 4 px emergency dig
costs about 1,360 energy. Recent shots decay over the same horizon, and
proximity only matters within about one tank radius.

## Goodboy bot

`crates/tunneler-goodboy/src/lib.rs` is the duel policy:

- **Attack immediately.** It leaves the base at the start and routes to the
  enemy. It lowers its retreat threshold when the enemy is closer to our base
  than its own, so an overextended enemy is punished with recharge behind the
  tank.
- **Heal toward home.** Within 256 px of its base, the shield level that sends
  it home rises from half at the edge to full at the base. It then stays in the
  base until both shield and energy are full. An enemy within 32 px overrides
  this and is fought instead of run from.
- **Aim before moving.** A shot hits when the bullet reaches the enemy's hitbox,
  including the enemy's own sprite cell. The regression test
  `a_lined_shot_counts_the_enemy_as_the_target` covers it.
- **Align close pursuit.** Within 40 px, `combat_dir` prefers the enemy's row or
  column and only digs diagonally when the offset is real.
- **Respect the camp meter.** With `homebase_damage` on, it leaves the base
  once the meter reaches its warning band and never keeps healing through a
  hot meter. The protocol seat derives the meter from `turns_till_burn_start`;
  the in-process seat reads the simulation value.

One turn is one tank cell and four bullet pixels. Decision cadence, route
replanning, the camp meter, the reverse-after threshold and shot/evasion
prediction all use turns. Ticks stay inside the simulation adapter and the
per-cell physics used to price energy.

After 90 s in one round it stops retreating and presses, so a heal-cycle
stalemate ends in a kill instead of a 600 s draw.

`crates/tunneler-agent/src/bin/tunneler-proboj-goodboy.rs` is the external
Proboj front-end for the same policy:

```sh
cargo build --release -p tunneler-agent --bin tunneler-proboj-goodboy
target/release/tunneler-proboj-goodboy
```

It owns the protocol translation only: a base-relative terrain grid, `TERRAIN`
deltas, last-seen players, bullets and mines, and the same normalized `Obs` the
in-process seat feeds to `GoodboyBot`. Unknown cells are dirt. Bullets carry
their team. `PLAYER` supplies energy, shield, bullets in flight and the camp
timers directly. `MINE` adds a mine and `MINE_EXPLODE` removes it.

The overlay has a `dec max8 ... p90 ... max ...` line for every in-process bot
and the same line measured by the server for external seats: the max over the
last 8 decisions, p90 over the 64-sample ring and peak. The goodboy seat also
reports `gbot ...` max8 timings for observation, home, long route, window,
combat, evasion, steering and terrain.

## Browser play

Build the client, then start the server:

```sh
cd web && npm install && npm run build && cd ..
cargo run --release -p tunneler-net
```

Open `http://127.0.0.1:1989/`, host an online room, and add `GBOT` seats: the
goodboy bot. The same row appears in a local match, in a browser-hosted peer
room, and as `goodboy` in `tunneler-scrim`. Add two seats to spectate: press
START with SPECTATE checked and open
`http://127.0.0.1:1989/?room=CODE&spectate=1` in another tab.

`TUNNELER_ADDR=127.0.0.1:PORT` changes the port when 1989 is busy.

## Measurements

### Planner timing

Medians over six human maps (`280d95c2`, `4dc3adca`, `6df4cbda`, `8a63c1d2`,
`bbcacac7`, `d9502d72`), prices 0 and 1000, with the 96 px window and about 300
dug cells for the update.

| stage | Rust | pyo3 |
|---|---:|---:|
| build planner | 104-216 ms | 86-188 ms |
| first route (cold block data) | 0.18-0.99 s | - |
| warm route | 0.93-2.39 ms | 0.85-2.53 ms |
| 96 px window mean | 0.13-0.66 ms | 0.08-0.64 ms |
| 96 px window max | 1.11-2.20 ms | 0.27-2.55 ms |
| update | 3.6-9.7 us/cell | 3.8-14.7 us/cell |

The pyo3 binding runs the Rust core. Updates of one or a dozen cells are
dominated by fixed overhead.

A cold portal row costs 0.01-2.8 ms. A rare full reroute can still expand many
rows, but steady-state decisions do not.

A uniform block - every cell has the same per-direction edge cost and no
intra-block edge is blocked - is solved analytically: all 84 portal rows of a
full-dirt 64x64 block take 0.5 ms (7056 pair costs). A non-uniform
route-touched block still settles 100k-344k cells. The `route/rust` test
`block_rows_terrain_cases` (feature `bench`) benchmarks one synthetic dirt block
and six route-touched blocks from the human fixtures: two rocky blocks, a real
base, two mixed dug blocks and one mostly open block.

`crates/tunneler-goodboy/examples/bot_bench.rs` times full goodboy matches with
one, two and four tanks per team.

## Known limitations

- Cost is a scalar `ticks * 1000 + price * energy`. The planner returns one
  route per price; there is no exact time/energy front and no energy budget.
- The raw `price=0` route is not checked against an energy budget, and the raw
  `price=1000` route has no time limit.
- The long route has no danger term. Enemy fire, bullets and nearby enemies
  shape only the local window through the bot's `CellCost` list.
- A deterministic shortest path makes the bot predictable; the planner has no
  route variety.
- Water, base walls and other solid changes need a fresh planner.
- Block rows are cached for `max_prices` price levels; see Block rows.

## Files

- `crates/tunneler-goodboy/src/lib.rs`: the duel policy and its `Obs` boundary.
- `crates/tunneler-goodboy/src/geometry.rs`: the steering and danger cells.
- `crates/tunneler-agent/src/bin/tunneler-proboj-goodboy.rs`: the external
  Proboj front-end for the same policy.
- `route/rust/src/lib.rs`: public re-exports and module wiring.
- `route/rust/src/planner/`: `Planner::from_bytes`, `route`, `window`,
  `home_field`, `update`, split by algorithm.
- `route/rust/src/follow.rs`: `Follow`.
- `route/rust/src/main.rs`: `route-bench` CLI.
- `route/python/src/lib.rs`: pyo3 binding.
- `route/python/tunneler_route.pyi`: binding type stubs.
- `route/capi/`: C ABI.
- `route/spec/README.md`: cost model, algorithm, invariants and API.
- `route/tests/README.md`: golden fixtures.
- `route/tests/fixtures/human/`: the 13 human maps and `manifest.tsv`.

## Commands

Build the planner and the pyo3 extension, and run the planner tests:

```sh
mise run route:build
mise run route:python
mise run route:test
```

Run a human map through the benchmark CLI: it prints the route and a
receding-horizon window walk. `--dig-in`, `--dig-out`, `--no-window`, `--reps`
and `--max-prices` are optional:

```sh
cd route
cargo run --release --bin route-bench -- \
  tests/fixtures/human/g280d95c2-r2-t14971.map 1000
```
