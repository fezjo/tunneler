use super::walls::{fill_pockets, post_h, post_v};
use super::{classic, ROCK_BORDER};
use crate::config::GameConfig;
use crate::rng::Pcg32;
use crate::world::World;

/// Fences laid as wandering polylines over the classic dirt blob, so straight
/// digging meets a wall and turns, but the walls sit at irregular angles instead
/// of on a grid. Each wall stops when it meets another, so they branch rather
/// than weave into closed rooms, and any pocket one does close is filled in.
/// `complexity` adds walls.
pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> World {
    let mut world = classic::generate(config.rules.world_w, config.rules.world_h, rng);
    let walls = 5 + config.rules.complexity as i32;
    for _ in 0..walls {
        walk(&mut world, rng, config.rules.complexity as i32);
    }
    fill_pockets(&mut world);
    world
}

fn walk(world: &mut World, rng: &mut Pcg32, complexity: i32) {
    let (w, h) = (world.w, world.h);
    let inside = |x: i32, y: i32| {
        (ROCK_BORDER..w - ROCK_BORDER).contains(&x) && (ROCK_BORDER..h - ROCK_BORDER).contains(&y)
    };
    let mut x = rng.range(ROCK_BORDER, w - 1 - ROCK_BORDER);
    let mut y = rng.range(ROCK_BORDER, h - 1 - ROCK_BORDER);
    let mut vertical = rng.below(2) == 0;
    let run = 30 + complexity * 3 / 10;
    for _ in 0..rng.range(3, 5) {
        let sign = if rng.below(2) == 0 { 1 } else { -1 };
        let mut left = rng.range(110, 260);
        let (mut drawing, mut phase) = (true, rng.range(30, run));
        while left > 0 {
            if !inside(x, y) || !world.get(x, y).is_dirt() {
                return;
            }
            if drawing {
                if vertical {
                    post_v(world, x, y);
                } else {
                    post_h(world, x, y);
                }
            }
            if vertical {
                y += sign;
            } else {
                x += sign;
            }
            left -= 1;
            phase -= 1;
            if phase == 0 {
                drawing = !drawing;
                phase = if drawing {
                    rng.range(30, run)
                } else {
                    rng.range(12, 26)
                };
            }
        }
        vertical = !vertical;
    }
}
