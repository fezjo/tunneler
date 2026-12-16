# Route planner

`tunneler_route` is the Python route planner used by `pynimal.py`. The wheel in
`dist/` uses the stable ABI (`abi3-py39`), so it works on Python 3.9 and newer:

```sh
pip install dist/tunneler_route-*.whl
```

```python
import tunneler_route

planner = tunneler_route.RoutePlanner(map_bytes, max_prices=2)
path, turns, energy = planner.route((sx, sy), (gx, gy), price=1000)
window = planner.window((sx, sy), 1000, path, 96)
planner.update_terrain_dig([(x, y), ...])
```

`spec/README.md` covers the cost model, portal graph, exact window, home field
and incremental terrain updates.

The planner is cell-only; turning adds no cost. `route` and `window` return
turns and energy on the protocol's `0..1000` scale. `price` trades time against
energy: `0` is the minimum-time route, a large value is the minimum-energy
route.
