# Route planner spec

## Cost model

The planner works on a pixel grid: one terrain code per cell and one tank
footprint per direction. A bot builds the grid from the terrain it has seen.
Each cell stores terrain; the tank is a 7x7 sprite whose shape depends on the
direction. For every cell and direction the planner precomputes whether the
sprite is blocked and whether it touches dirt.

| action | turns | energy (0..1000) |
|---|---:|---:|
| move through empty tunnel | 1 | 0.35 |
| normal dig | 3 | 0.88 |
| fast dig | 1 | 2.98 |

Turning adds no planner cost. A turn made while moving is free. If the tank
cannot rotate in place, the simulator takes the requested move or dig directly;
that cost is the movement edge. The from-rest turn grace is not modelled.

`cost = turns * 4000 + price * energy * 114` with integer `price` and exact
per-edge turns and normalized energy. `price = 0` is the minimum-time route
(fast digging allowed); a large price, for example 1000, is the minimum-energy
route. The normal/fast choice is made per edge: fast digging is chosen when
`price * 240 < 8 * 1000`.

The search state is a cell. The search keeps time and energy in fixed-point
units, so the path sum is exact. `path_cost` returns that sum as whole turns
(rounded up) and normalized energy (rounded down). `route` and `window` return
the same units.

Terrain is `dirt` (passable, digs), `empty` (passable, free), `rock`, `border`,
`water` and base walls (solid), and `lava` (avoided by a 5 px mask). Unknown
cells from a bot's view are treated as dirt.

## Portal graph

The map is divided into 64x64 blocks. Every block boundary exposes a portal
every 3 px. Inside a block, one cell-only Dijkstra per source portal computes
the cost to every portal of the block. Cached block data keeps one row per
source portal. The abstract A* walks portal nodes and takes the fine boundary
step across blocks.

The heuristic is `min_step * Chebyshev(portal, goal)`, where `min_step` is the
cheapest possible fine edge. Every fine edge costs at least that, so the
heuristic is admissible and consistent. With
`weight = 1` the search returns the graph optimum. A larger weight expands fewer
portals and may return a costlier route; the Python and C++ bot libraries route
with weight 4 by default.

## Window

`window(at, price, route, radius)` runs an exact fine A* in a square of the
given radius around the tank. Every cell of the supplied long route inside the
square is a candidate endpoint. `window` and `window_costs` skip only the
tank's own cell; `window_costs_min` takes the minimum goal distance, and the bot
uses 8 px. Candidates before the nearest route cell are skipped. For each
remaining candidate the search adds the approximate remaining cost of the long
route; A* minimises `local cost + remaining route cost`. The long route is a
guide, not a path to follow faithfully.

`window_costs(at, price, route, radius, costs)` adds a sparse dynamic cost
overlay. Each entry is `((x, y), CellCost)`:

- `CellCost::Blocked` makes the cell impassable to the search; the start cell
  itself is always allowed, so a caller can mark the tank's own cell without
  trapping it;
- `CellCost::Extra(n)` adds `n` to the cost of entering the cell. The add
  saturates, so a huge finite cost stays expensive instead of wrapping.

`window_to_costs(at, price, goal, radius, costs)` plans to one explicit goal
with the same overlay. It returns `None` when the goal is the start, outside the
window or unreachable.

`Follow` is the Rust search template: it holds the long route and the exact
window, re-plans the window on a caller-chosen cadence with the current
`CellCost` list, advances its cursors by index as cells are reached, and returns
the path to follow. The caller owns the danger and obstacle policy.

## Home field

`home_field(base, price)` runs one backward portal Dijkstra over the same rows
and crossings as a route and stores a distance and successor per portal.
`dist[portal]` is the cost from that portal to the base and `next[portal]` is the
portal to follow toward the base. The base block is seeded by one reverse cell
search inside it, so each base-block portal starts at its portal-to-base cost.
Every relaxation adds a forward portal edge: a same-block row indexed by the
predecessor slot, or a cross-block exit reversed into a predecessor list built
once from `Planner::exits`.

`HomeField::path(planner, at)` runs a fine cell search from `at` to the portals
of its block and picks the portal minimizing `local + dist`. When `at` shares the
base block it also considers the direct in-block path to the base and takes it
if it is no costlier than the best portal route, so a base that is cheaper to
reach by leaving the block is still found. The path stitches `at` to the portal
forward, then walks `next` toward the base; each same-block piece is stitched
with a forward fine search. `cost` returns the turns of that path.

A bot can keep one field for its estimate of the way home.

## Block rows

Cached block data is one cell-only portal row per source portal, built on
demand. There is one block model: cell rows.

A block where every cell has the same per-direction edge cost and no intra-block
edge is blocked is solved analytically: the cheapest path is either all straight
steps or as many diagonals as fit. Stones, base walls and tunnels keep the
Dijkstra.

## Memory

Cached block data stores portal-to-portal distances, not predecessors, as
`p`-length rows keyed by source portal, built when a route first expands that
portal. Both planners keep block data and fine-edge price tables for
`max_prices` prices, default 2. Only the rows a route expanded are retained.

> **Warning:** a bot that alternates more than `max_prices` price levels
> rebuilds cold block rows on every switch outside the cache and loses the
> warm-route speed. Raise `max_prices` with the constructor or
> `set_max_prices(n)`.

## Updates

`update_terrain_dig(cells)` applies `dirt -> empty`. It patches the per-direction
edge tables and drops the affected block's cached rows. Digging never
invalidates a route; it only opens the map.

`update_terrain_dig_keep_blocks(cells)` applies the same patch but keeps cached
rows. Digging only lowers block costs, so a cached row can only overestimate and
no route becomes impassable. The returned route may cost more than a fresh
planner would find.

`update_terrain_stone(cells)` applies `unknown/dirt -> rock` (code 3). It patches
the `clear` and `blocked` masks, the edge tables and the block caches. A stone on
a portal rebuilds the portal list. Stone is permanent.

`route_valid(path)` checks every consecutive pair against the current masks. It
returns false when a stone closed the route. It is not an optimality or cost
check. Water, base walls and other solid changes need a new planner.

## API

```
Planner::from_bytes(dump) -> Planner
route(start, goal, price) -> Route | None
window(start, price, global_path, radius) -> Window | None
window_costs(start, price, global_path, radius, costs) -> Window | None
window_costs_min(start, price, global_path, radius, min_goal_distance, costs)
window_to_costs(start, price, goal, radius, costs) -> Window | None
path_cost(path, price) -> (turns, energy)
Follow::new(radius, ticks)
  set_long(path), set_window(path), hold_window(path)
  replan_window(planner, tick, pos, price, costs)
  defer_window(tick), window_due(tick), advance(pos)
  long(), window(), path()
home_field(base, price) -> HomeField
HomeField::path(planner, at) -> cells | None
HomeField::cost(planner, at) -> turns | None
update_terrain_dig(cells)
update_terrain_dig_keep_blocks(cells)
update_terrain_stone(cells)
route_valid(path) -> bool
set_max_prices(n)
```

Cells off the map are invalid input: `route`, `window`, `window_to_costs`
and `HomeField::path` return `None` for them. A `HomeField` built
before a stone rebuilt the portals is stale and its `path` and `cost` return
`None`; build a new one.

`window_costs_min`, `window_to_costs`, `Follow` and the home field are
Rust-only. The pyo3 `RoutePlanner` exposes `route`, `window`, `window_costs`,
`path_cost`, the three terrain updates and `route_valid`; `route`, `window` and
`window_costs` take an optional `weight`.

Python names are the same on `tunneler_route.RoutePlanner(data, max_prices=2)`.

<!-- doc:internal -->
## Scope

- The game server and client never link Python. pyo3 is a bot-facing artifact.
- Danger is not modelled in the planner; the bot adds `CellCost::Extra`.
- Multiple destinations are the bot's priority problem, not the planner's.
<!-- /doc -->

<!-- doc:internal -->
## Known gaps

- Water, base walls and other solid changes still require a fresh planner.
- The optional block-min corridor guide is not ported to Rust.
<!-- /doc -->
