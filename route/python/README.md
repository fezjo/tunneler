# Python bindings

`tunneler_route` is a pyo3 extension over `../rust`. It is the fast path for
Python bots.

The module is built with the stable ABI (`abi3-py39`), so one wheel per platform
works on every Python from 3.9 up:

```sh
pip install tunneler_route-1.0.0-cp39-abi3-<platform>.whl
```

Once wheels are published, `pip install tunneler-route`.

Build from source:

```sh
cd route/python
maturin develop --release
maturin build --release --out dist
```

Without Maturin:

```sh
cd route
cargo build --release
cp target/release/libtunneler_route.so python/tunneler_route.so
```

On macOS the library is `libtunneler_route.dylib`; on Windows it is
`tunneler_route.dll`, which must be renamed to `tunneler_route.pyd`.

Run the smoke test against an installed wheel with `python -m pytest tests`.

Usage:

The planner takes a serialized pixel grid: one terrain byte per cell followed by
the tank-footprint table. `botlib` builds it from the bot's known terrain; most
bots call `BaseBot.route` and never construct it by hand.

```python
import tunneler_route

planner = tunneler_route.RoutePlanner(grid_bytes, max_prices=2)

path, turns, energy = planner.route((sx, sy), (gx, gy), price=1000)
window = planner.window((sx, sy), 1000, path, 96)
window = planner.window_costs((sx, sy), 1000, path, 96, [(x, y, None), (x, y, 50)])
planner.update_terrain_dig([(x, y), ...])  # dirt -> empty, exact
planner.update_terrain_dig_keep_blocks([(x, y), ...])  # keeps cached rows
planner.update_terrain_stone([(x, y), ...])  # dirt/unknown -> rock
if not planner.route_valid(path):
    path, turns, energy = planner.route((sx, sy), (gx, gy), price=1000)
```

`price` is the energy price. `route` and `window` return
`(cells, turns, energy)` or `None`; `turns` is rounded up and `energy` uses the
protocol's `0..1000` scale. `window` takes the current cell, the price, the
remaining global route and the radius, and chooses the best route cell inside the
radius. `window_costs` adds a sparse overlay of `(x, y, extra)` entries, where
`extra` is an added entry cost or `None` for a blocked cell. `route`, `window`
and `window_costs` take an optional `weight` heuristic weight (default 1;
larger values expand fewer nodes and may return a costlier route).
`path_cost` returns the exact turns and energy of an existing path.

A bot that digs every turn should prefer `update_terrain_dig_keep_blocks`: the
same patch, but it keeps the cached block rows. Digging only opens the map, so a
cached row can only overestimate and no route turns impassable. The route may
cost more than a fresh planner would find; the exact window corrects it locally.

`max_prices` limits how many prices keep cached block data. The default 2 covers
a bot that alternates free and urgent routes. Use 1 for an offline sequential
sweep; use `planner.set_max_prices(n)` to change it later.

> **Warning:** if the bot alternates more than `max_prices` price levels, every
> switch outside the cache rebuilds cold block data and the route call becomes
> slow. Raise `max_prices` for such a workload.
