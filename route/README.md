# Route planner

One algorithm, two ways to use it:

- `rust/` is the canonical planner. The game workspace uses it only in
  `tunneler-goodboy`; a build without the `ai` feature does not link it.
- `python/` is an optional pyo3 binding to that crate, shipped as wheels for
  common platforms.
- `capi/` is a small C ABI for the C++ starter and other native bots.

The planner is cell-only; turning adds no cost. Costs are reported as whole
turns and normalized `0..1000` energy.

```
route/
  spec/       cost model, algorithm, invariants, API
  rust/       canonical crate and `route-bench` CLI
  python/     optional pyo3 extension and build config
  capi/       small C ABI for native bots
```

## Build

```sh
cd route
cargo build --release
```

With Maturin:

```sh
cd route/python
maturin develop --release
```

The extension uses the stable ABI (`abi3-py39`), so one wheel per platform
covers Python 3.9 and newer. Without a wheel, contestants need a Rust toolchain.

## Cache warning

Block rows are cached for `max_prices` price levels, default 2. That covers a
bot alternating the free and urgent routes. A bot that alternates more price
levels will rebuild cold block rows on every switch and lose the warm-route
speed. Raise `max_prices` with the constructor or `set_max_prices(n)`. The
planner caches one cell-only portal row per block on demand, and solves a
uniform block analytically. `spec/README.md` has the measured figures.

## Bot integration

The game's goodboy bot has one pathfinder: `Planner::route`. A failed planner
route leaves the long route at the start cell so `step_out` can make progress.
Each bot owns its planner and a base-rooted `HomeField` for its energy estimate
of the way home. A stale field only overestimates that way.

The exact window syncs from the simulation's dug-cell log before a replan. Its
blocked/extra buffers are reused between replans, and `Follow` advances by index
rather than copying the path. The planner has one block model, cell rows.

The bot attacks at `price = 2`: fast digging stays on, and energy breaks
equal-time ties so it prefers an existing tunnel. Retreats, and attacks that
would leave too little energy for the way home, use `price = 1000`, the
minimum-energy route.

## Status

The Rust crate implements route, the 96 px exact window, the base-rooted home
field, incremental dirt updates and stone discovery with route invalidation. The
pyo3 binding and the C ABI expose route, the window and the terrain updates; the
home field and `Follow` are Rust-only. The C++ starter uses the C ABI. The danger
layer is the bot's job. See `spec/README.md`.
