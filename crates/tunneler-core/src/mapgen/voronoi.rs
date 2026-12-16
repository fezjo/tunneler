use super::walls::{fence_line, fill_pockets};
use super::{classic, ROCK_BORDER};
use crate::config::GameConfig;
use crate::rng::Pcg32;
use crate::world::World;

/// Scatter points across the map and fence the edges of a minimum spanning tree
/// over them. The tree has no cycles, so it can never enclose a room, and its
/// edges meet at every angle instead of lining up parallel. `complexity` adds
/// points, so more, shorter walls.
pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> World {
    let mut world = classic::generate(config.rules.world_w, config.rules.world_h, rng);
    let points = scatter(&world, rng, 40 + config.rules.complexity as i32 * 160 / 100);
    for (a, b) in mst(&points) {
        fence_line(&mut world, points[a], points[b], rng);
    }
    fill_pockets(&mut world);
    world
}

fn scatter(world: &World, rng: &mut Pcg32, count: i32) -> Vec<(i32, i32)> {
    let (w, h) = (world.w, world.h);
    (0..count)
        .map(|_| {
            (
                rng.range(ROCK_BORDER, w - 1 - ROCK_BORDER),
                rng.range(ROCK_BORDER, h - 1 - ROCK_BORDER),
            )
        })
        .collect()
}

/// Prim's algorithm, dense over the point set.
fn mst(points: &[(i32, i32)]) -> Vec<(usize, usize)> {
    let n = points.len();
    let mut in_tree = vec![false; n];
    let mut best = vec![i64::MAX; n];
    let mut from = vec![0usize; n];
    in_tree[0] = true;
    for i in 1..n {
        best[i] = dist2(points[0], points[i]);
    }
    let mut edges = Vec::new();
    for _ in 1..n {
        let mut u = usize::MAX;
        let mut bd = i64::MAX;
        for i in 0..n {
            if !in_tree[i] && best[i] < bd {
                bd = best[i];
                u = i;
            }
        }
        in_tree[u] = true;
        edges.push((from[u], u));
        for i in 0..n {
            if !in_tree[i] {
                let d = dist2(points[u], points[i]);
                if d < best[i] {
                    best[i] = d;
                    from[i] = u;
                }
            }
        }
    }
    edges
}

fn dist2(a: (i32, i32), b: (i32, i32)) -> i64 {
    let (dx, dy) = ((a.0 - b.0) as i64, (a.1 - b.1) as i64);
    dx * dx + dy * dy
}
