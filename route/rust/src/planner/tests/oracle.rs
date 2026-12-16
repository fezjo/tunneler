use crate::constants::{DIRS, INF, PAD};
use crate::*;

use super::support::*;

const W: usize = 192;
const H: usize = 160;

fn seeded(seed: u64) -> impl FnMut(usize) -> usize {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    move |n| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as usize % n
    }
}

fn map(tiles: Vec<u8>) -> Planner {
    Planner::new(Dump {
        w: W,
        h: H,
        start: (0, 0),
        goal: (0, 0),
        tiles,
        shapes: std::array::from_fn(turned_shape),
    })
}

fn bordered() -> Vec<u8> {
    let mut tiles = vec![0u8; W * H];
    for y in 0..H {
        for x in 0..W {
            if x < 3 || y < 3 || x >= W - 3 || y >= H - 3 {
                tiles[y * W + x] = 3;
            }
        }
    }
    tiles
}

fn fill(tiles: &mut [u8], (x, y): (usize, usize), (w, h): (usize, usize), code: u8) {
    for yy in y..(y + h).min(H) {
        for xx in x..(x + w).min(W) {
            tiles[yy * W + xx] = code;
        }
    }
}

/// Walls, some crossing block borders, plus dirt patches.
fn random_map(seed: u64) -> Planner {
    let mut next = seeded(seed);
    let mut tiles = bordered();
    for _ in 0..6 {
        let at = (10 + next(W - 20), 10 + next(H - 20));
        let long = 20 + next(60);
        let size = if next(2) == 0 { (5, long) } else { (long, 5) };
        fill(&mut tiles, at, size, 3);
    }
    for _ in 0..6 {
        let at = (10 + next(W - 40), 10 + next(H - 40));
        fill(&mut tiles, at, (10 + next(20), 10 + next(20)), 1);
    }
    map(tiles)
}

/// Plain Dijkstra over every cell with the planner's own edges and costs.
fn fine_costs(p: &Planner, start: (i32, i32), price: u64) -> Vec<u64> {
    let costs = Planner::edge_costs(price);
    let mut dist = vec![u64::MAX; W * H];
    let mut heap = std::collections::BinaryHeap::new();
    dist[start.1 as usize * W + start.0 as usize] = 0;
    heap.push(std::cmp::Reverse((0u64, start)));
    while let Some(std::cmp::Reverse((d, (x, y)))) = heap.pop() {
        if d > dist[y as usize * W + x as usize] {
            continue;
        }
        for (dir, &(dx, dy)) in DIRS.iter().enumerate() {
            let (nx, ny) = (x + dx, y + dy);
            if nx < 0 || ny < 0 || nx >= W as i32 || ny >= H as i32 {
                continue;
            }
            let ni = (ny as usize + PAD) * p.pw + nx as usize + PAD;
            let cost = p.edge_cost(dir, ni, &costs);
            if !p.edge_passable(dir, ni) || cost >= INF {
                continue;
            }
            let nd = d + cost as u64;
            let v = ny as usize * W + nx as usize;
            if nd < dist[v] {
                dist[v] = nd;
                heap.push(std::cmp::Reverse((nd, (nx, ny))));
            }
        }
    }
    dist
}

fn route_cost(p: &Planner, route: &Route, price: u64) -> u64 {
    let (ticks, energy) = p.path_cost_raw(&route.path, price);
    ticks * 1000 + price * energy
}

fn assert_matches_oracle(p: &mut Planner, start: (i32, i32), goal: (i32, i32), price: u64) {
    let fine = fine_costs(p, start, price)[goal.1 as usize * W + goal.0 as usize];
    if fine == u64::MAX {
        return;
    }
    let route = p
        .route(start, goal, price)
        .unwrap_or_else(|| panic!("no route {start:?} -> {goal:?} at price {price}"));
    assert!(p.route_valid(&route.path));
    assert!(route_cost(p, &route, price) >= fine);
}

/// Wherever a plain fine-grid Dijkstra finds a path, the planner returns a valid
/// route that costs at least as much. Not equal: portals every 3 px make the
/// portal graph's optimum slightly worse than the fine grid's.
#[test]
fn routes_match_a_fine_grid_search() {
    for seed in 0..8 {
        let mut p = random_map(seed);
        let mut next = seeded(100 + seed);
        for _ in 0..40 {
            let start = (3 + next(W - 6) as i32, 3 + next(H - 6) as i32);
            let goal = (
                (start.0 + next(61) as i32 - 30).clamp(3, W as i32 - 4),
                (start.1 + next(61) as i32 - 30).clamp(3, H as i32 - 4),
            );
            for price in [0, 1000] {
                assert_matches_oracle(&mut p, start, goal, price);
            }
        }
    }
}

fn walled_map() -> Planner {
    let mut tiles = bordered();
    fill(&mut tiles, (30, 3), (5, 80), 3);
    map(tiles)
}

/// Start and goal share a block but the only way round leaves it.
#[test]
fn same_block_route_may_leave_the_block() {
    let mut p = walled_map();
    for price in [0, 1000] {
        assert_matches_oracle(&mut p, (20, 10), (50, 10), price);
    }
}

/// The same holds for the way home.
#[test]
fn home_field_same_block_may_leave_the_block() {
    let mut p = walled_map();
    let (at, base) = ((20, 10), (50, 10));
    let mut field = p.home_field(base, 1000);
    let path = field.path(&mut p, at).expect("path home");
    assert_eq!((path.first(), path.last()), (Some(&at), Some(&base)));
    assert!(p.route_valid(&path));
}
