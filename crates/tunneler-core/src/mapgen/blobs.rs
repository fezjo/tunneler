use super::{classic, disc, ROCK_BORDER};
use crate::config::GameConfig;
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// Rock clumps and a few wandering veins strewn over the classic dirt blob.
/// `complexity` scales how much rock there is.
pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> World {
    let (w, h) = (config.rules.world_w, config.rules.world_h);
    let mut world = classic::generate(w, h, rng);
    let band = (w - 2 * ROCK_BORDER) as i64 * (h - 2 * ROCK_BORDER) as i64;

    let clumps = config.rules.complexity as i64 * band / 60_000;
    for _ in 0..clumps {
        let cx = rng.range(ROCK_BORDER, w - 1 - ROCK_BORDER);
        let cy = rng.range(ROCK_BORDER, h - 1 - ROCK_BORDER);
        disc(&mut world, cx, cy, 2 + rng.below(7) as i32, Terrain::Rock);
    }

    let veins = config.rules.complexity as i32 / 12;
    for _ in 0..veins {
        vein(&mut world, w, h, rng);
    }
    world
}

/// A wandering rock rope across the map.
fn vein(world: &mut World, w: i32, h: i32, rng: &mut Pcg32) {
    const DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let (mut x, mut y) = (
        rng.range(ROCK_BORDER, w - 1 - ROCK_BORDER),
        rng.range(ROCK_BORDER, h - 1 - ROCK_BORDER),
    );
    let (mut dx, mut dy) = DIRS[rng.below(4) as usize];
    for _ in 0..rng.range(150, 450) {
        disc(world, x, y, 3, Terrain::Rock);
        if rng.below(6) == 0 {
            (dx, dy) = DIRS[rng.below(4) as usize];
        }
        x += dx;
        y += dy;
        if x < ROCK_BORDER || y < ROCK_BORDER || x >= w - ROCK_BORDER || y >= h - ROCK_BORDER {
            break;
        }
    }
}
