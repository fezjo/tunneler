use crate::*;

/// A fully dirt-filled map with a stone border.
fn dirt_dump() -> Dump {
    let (w, h) = (192, 192);
    let mut tiles = vec![1u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                tiles[y * w + x] = 3;
            }
        }
    }
    let shape: Vec<(i32, i32)> = (-2..=2)
        .flat_map(|y| (-2..=2).map(move |x| (x, y)))
        .collect();
    Dump {
        w,
        h,
        start: (96, 96),
        goal: (100, 96),
        tiles,
        shapes: std::array::from_fn(|_| shape.clone()),
    }
}

/// Loads a committed human fixture map into a planner.
fn real_planner(map: &str) -> Planner {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/human")
        .join(map);
    Planner::from_bytes(&std::fs::read(path).unwrap()).unwrap()
}

/// Route-touched blocks from the committed human fixtures: two rocky blocks,
/// a real base, two mixed dug blocks and one mostly open block.
const REAL_CASES: &[(&str, i32, i32, &str)] = &[
    ("g280d95c2-r2-t14971.map", 320, 64, "rocky"),
    ("g280d95c2-r2-t14971.map", 384, 64, "rocky2"),
    ("g280d95c2-r2-t14971.map", 192, 256, "base"),
    ("g280d95c2-r2-t14971.map", 320, 256, "mixed"),
    ("g280d95c2-r2-t14971.map", 384, 256, "mixed2"),
    ("g65d5e87d-r4-t12163.map", 384, 192, "open"),
];

/// Asserts the uniform shortcut matches the Dijkstra row for every portal slot.
fn check_rows(p: &mut Planner, price: u64, b: u32, label: &str) {
    let rows = p.blocks.block_portals[b as usize].len();
    for pos in 0..rows {
        let fast = p.block_row(price, b, pos);
        let (slow, _) = p.row_cell_dijkstra(price, b, pos);
        assert_eq!(
            fast.as_slice(),
            slow.as_slice(),
            "{label} {price} row {pos}"
        );
    }
}

/// Benchmarks and cross-checks block rows on synthetic dirt and real fixture blocks.
#[test]
fn block_rows_terrain_cases() {
    let mut p = Planner::new(dirt_dump());
    let b = p.block_of(96, 96);
    let (ms, rows, cells) = p.block_rows_bench(0, b);
    println!("dirt: {rows} rows, {cells} cells, {ms:.2} ms");
    check_rows(&mut p, 0, b, "dirt");

    for &(map, x, y, label) in REAL_CASES {
        let mut p = real_planner(map);
        let b = p.block_of(x, y);
        for price in [0u64, 1000] {
            let (ms, rows, cells) = p.block_rows_bench(price, b);
            println!("{label} price {price}: {rows} rows, {cells} cells, {ms:.2} ms");
            assert!(rows > 0 && cells > 0);
            check_rows(&mut p, price, b, label);
        }
    }
}
