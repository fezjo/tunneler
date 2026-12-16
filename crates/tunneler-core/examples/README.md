# Core examples

Benchmarks and small diagnostics for the simulation. They are not part of the
game binaries. The goodboy examples, `bot_match.rs` and `bot_bench.rs`, are in
`crates/tunneler-goodboy/examples/`:

```sh
cargo run --release -p tunneler-goodboy --example bot_match -- 7
```

| example | purpose |
| --- | --- |
| `tick_bench.rs` | tick throughput on a chaotic eight-tank arena |
| `map_overview.rs` | render a generated map to a PPM image |

`map_overview.rs` takes the family, seed, complexity, symmetry and output path:

```sh
cargo run --release -p tunneler-core --example map_overview -- \
  classic 7 50 none /tmp/map.ppm
```
