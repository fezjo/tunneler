//! Renders a generated map to a PPM image for eyeballing topology.
//!
//! `cargo run -p tunneler-core --example map_overview -- <family> <seed> <complexity> <symmetry> <out.ppm>`

use std::env;
use std::fs;
use tunneler_core::config::{GameConfig, MapFamily, Symmetry};
use tunneler_core::map;
use tunneler_core::rng::Pcg32;
use tunneler_core::world::Terrain;

fn main() {
    let arg = |i: usize| env::args().nth(i);
    let family = match arg(1).as_deref() {
        Some("scatter") => MapFamily::Scatter,
        Some("maze") => MapFamily::Maze,
        Some("divide") => MapFamily::Divide,
        Some("voronoi") => MapFamily::Voronoi,
        _ => MapFamily::Classic,
    };
    let seed: u64 = arg(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    let complexity: u16 = arg(3).and_then(|s| s.parse().ok()).unwrap_or(50);
    let symmetry = match arg(4).as_deref() {
        Some("mirror") => Symmetry::Mirror,
        Some("rotational") => Symmetry::Rotational,
        _ => Symmetry::None,
    };
    let out = arg(5).unwrap_or_else(|| "map.ppm".to_string());

    let mut config = GameConfig::faithful_original(seed);
    config.rules.map_family = family;
    config.rules.complexity = complexity;
    config.rules.symmetry = symmetry;
    let layout = map::generate(&config, &mut Pcg32::new(seed));

    let (w, h) = (layout.world.w, layout.world.h);
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let (r, g, b) = color(layout.world.get(x, y));
            rgb.extend_from_slice(&[r, g, b]);
        }
    }
    let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
    file.extend_from_slice(&rgb);
    fs::write(&out, file).unwrap();
}

fn color(t: Terrain) -> (u8, u8, u8) {
    match t {
        Terrain::Empty => (0, 0, 0),
        Terrain::DirtLight => (150, 100, 60),
        Terrain::DirtDark => (105, 66, 36),
        Terrain::Rock | Terrain::Border => (80, 80, 80),
        Terrain::BaseWall(0) => (60, 60, 220),
        Terrain::BaseWall(_) => (60, 200, 80),
        Terrain::WaterPuddle | Terrain::WaterLake | Terrain::WaterRiver => (40, 90, 210),
        Terrain::LavaPuddle | Terrain::LavaLake | Terrain::LavaRiver => (210, 80, 30),
    }
}
