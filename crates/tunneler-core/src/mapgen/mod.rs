//! Map generation strategies. `classic` is the original's world builder; the
//! others vary the impassable skeleton inside the dirt.

mod blobs;
mod classic;
mod divide;
mod maze;
mod terrain;
mod voronoi;
mod walls;

pub(crate) use terrain::{largest_tank_region, tank_regions, TANK_HALF};
pub use terrain::{paint_bridges, river, scatter, Crossing};

use crate::config::{GameConfig, MapFamily};
use crate::map::reflect;
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// The dirt band is inset this far on every side; rock covers the rest.
pub const ROCK_BORDER: i32 = 40;

pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> World {
    match config.rules.map_family {
        MapFamily::Classic => classic::generate(config.rules.world_w, config.rules.world_h, rng),
        MapFamily::Scatter => blobs::generate(config, rng),
        MapFamily::Maze => maze::generate(config, rng),
        MapFamily::Divide => divide::generate(config, rng),
        MapFamily::Voronoi => voronoi::generate(config, rng),
    }
}

pub(crate) fn dirt(rng: &mut Pcg32) -> Terrain {
    if rng.below(2) == 0 {
        Terrain::DirtLight
    } else {
        Terrain::DirtDark
    }
}

/// A filled rock disc, clipped to the world.
pub(crate) fn disc(world: &mut World, cx: i32, cy: i32, r: i32, t: Terrain) {
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            let (dx, dy) = (x - cx, y - cy);
            if dx * dx + dy * dy <= r * r {
                world.set(x, y, t);
            }
        }
    }
}

/// Copy one half of the world onto the other, so a symmetric map is fair.
pub fn apply_symmetry(world: &mut World, config: &GameConfig) {
    let (w, h) = (world.w, world.h);
    for y in 0..h {
        for x in 0..w {
            let (rx, ry) = reflect(config, (x, y));
            if y * w + x < ry * w + rx {
                let t = world.get(x, y);
                world.set(rx, ry, t);
            }
        }
    }
}
