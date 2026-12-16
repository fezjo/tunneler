# Route golden fixtures

Small fixtures for the Rust planner. The planner is cell-only; turning adds no
cost.

## Files

- `fixtures/*.map` -- `TUNMAP01` maps, 96x64, a few kB each.
- `fixtures/*.golden` -- expected scalars for the Rust planner.
- `fixtures/shapes.txt` -- the eight rotated tank shapes, one line per
  direction, taken from a `TUNMAP01` dump of `replay7`.
- `fixtures/human/*.map` -- the 13 recorded human maps, 1024x512 except one at
  1280x768. `fixtures/human/manifest.tsv` lists each game, round, tick and base
  endpoints. `route-bench` runs them.

The routes are forced through 7 px corridors so turns and energy are unique;
the open rooms at the ends must not change the optimal cost.

## Golden format

Line-based text, one file per map:

```
map open.map
start 8 8
goal 84 50
price 0
turns 76
energy 45
window 27 27 96 57 38
window 46 31 96 38 26
window 65 31 96 19 6
price 1000
turns 90
energy 30
window 27 27 96 71 23
window 46 31 96 48 15
window 65 31 96 19 6
dirt 48 31
dirt 48 29
dirt 48 33
dirt 48 30
dirt 48 32
dirt_update 5 consistent 76 26
stone_on_route 46 31 invalid 93 32
stone_off_route 84 6 valid 90 30
```

- `price` opens a cost section; `turns` and `energy` are the route at that price.
- `window X Y RADIUS TURNS ENERGY` is an exact window from `(X, Y)` with the
  route at that price as the long route. The maps are smaller than the 96 px radius, so the whole suffix is inside.
- `dirt X Y` lists one cell cleared before `dirt_update`.
- `dirt_update COUNT consistent TURNS ENERGY` records the number of cleared cells
  and the route cost after the incremental update.
- `stone_on_route` must invalidate the route, and the re-planned cost follows.
- `stone_off_route` is at least 7 px from the path, so the route stays valid and
  its cost is unchanged.

`dirt_update` and both stone lines use the price of the section they follow.

The fixture maps use the real rotated tank shapes from `shapes.txt`. Each
corridor mouth flares by three cells so the shortest path is unique instead of
tying a diagonal shortcut through narrow cells with a three-step detour.

The golden files record the planner's answer. Edit one only when the planner's
behaviour changes on purpose.

## Run

```sh
cd route && cargo test --release --offline
```
