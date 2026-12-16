# C ABI planner

`libtunneler_route_capi` exposes the Rust planner to C and C++ bots. The C++
`lib/cpp/planner.hpp` loads it with `dlopen` (or `LoadLibrary` on Windows).

Build it from `route/`:

```sh
cargo build --release -p tunneler-route-capi
```

The C++ starter looks for the library in `route/capi/`, then
`route/target/release/` and `route/target/debug/`. Set `TUNNELER_ROUTE_LIB` to
use another path.
