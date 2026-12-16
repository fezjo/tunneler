use super::walls::{dashed_h, dashed_v, fill_pockets};
use super::{classic, ROCK_BORDER};
use crate::config::GameConfig;
use crate::rng::Pcg32;
use crate::world::World;

/// Recursive division: split the map with a fence, then split each half, down to
/// a minimum region size. Walls are nested and land at irregular positions and
/// scales rather than at independent offsets, so they do not line up into a
/// grid. `complexity` lowers the minimum region, so it splits further.
pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> World {
    let mut world = classic::generate(config.rules.world_w, config.rules.world_h, rng);
    let min = (120 - config.rules.complexity as i32 * 70 / 100).max(40);
    let (w, h) = (world.w, world.h);
    divide(
        &mut world,
        rng,
        ROCK_BORDER,
        ROCK_BORDER,
        w - ROCK_BORDER,
        h - ROCK_BORDER,
        min,
    );
    fill_pockets(&mut world);
    world
}

fn divide(world: &mut World, rng: &mut Pcg32, x0: i32, y0: i32, x1: i32, y1: i32, min: i32) {
    let (rw, rh) = (x1 - x0, y1 - y0);
    let can_v = rw >= 2 * min;
    let can_h = rh >= 2 * min;
    if !can_v && !can_h {
        return;
    }
    let vertical = if !can_v {
        false
    } else if !can_h {
        true
    } else {
        rng.below(2) == 0
    };
    if vertical {
        let x = x0 + rw * rng.range(20, 80) / 100;
        dashed_v(world, x, y0, y1, rng);
        divide(world, rng, x0, y0, x, y1, min);
        divide(world, rng, x, y0, x1, y1, min);
    } else {
        let y = y0 + rh * rng.range(20, 80) / 100;
        dashed_h(world, x0, x1, y, rng);
        divide(world, rng, x0, y0, x1, y, min);
        divide(world, rng, x0, y, x1, y1, min);
    }
}
