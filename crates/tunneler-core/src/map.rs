use crate::config::{GameConfig, Symmetry};
use crate::mapgen;
use crate::rng::Pcg32;
use crate::shape::Dir;
use crate::world::{Terrain, World};

mod base;
mod egg;

pub use crate::mapgen::ROCK_BORDER;
pub use base::{
    team_spawns, BASE_ADJACENT_GAP, BASE_HALF, BASE_OPENING, BASE_PLACEMENT_INSET,
    MIN_BASE_SEPARATION,
};
pub use egg::{egg_pixel, EGG_H, EGG_OUTER, EGG_W};

/// How far liquids stay off a base centre: the wall half-width plus a matching
/// apron, so a pool cannot cap an opening and trap the tank.
const LIQUID_BASE_CLEAR: i32 = 2 * BASE_HALF;
/// The world is grown from its own stream, so its shape does not depend on how
/// the match RNG has been drawn from.
const MAP_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Modern terrain densities, one patch or river per this much world area.
const PUDDLE_AREA: i32 = 90_000;
const LAKE_AREA: i32 = 260_000;
const RIVERS: i32 = 2;
/// A separate stream, so turning water or lava on cannot move the bases or
/// reshape the dirt.
const TERRAIN_SEED: u64 = 0xD1B5_4A32_D192_ED03;

fn layout_id(config: &GameConfig) -> u64 {
    let mut h = 0x9e37_79b9_7f4a_7c15u64;
    for value in [
        config.rules.seed,
        config.rules.world_w as u64,
        config.rules.world_h as u64,
        config.teams as u64,
        config.rules.map_family.code() as u64,
        config.rules.complexity as u64,
        config.rules.symmetry.code() as u64,
        config.rules.bases_adjacent as u64,
        config.rules.water as u64,
        config.rules.lava as u64,
    ] {
        h ^= value;
        h = h.wrapping_mul(0x1000_0000_01b3);
        h ^= h >> 32;
    }
    h
}

pub struct Layout {
    pub world: World,
    pub base_centers: Vec<(i32, i32)>,
    pub spawn_dirs: Vec<Dir>,
    /// Top-left of the hidden word, when the map has room for it.
    pub egg: Option<(i32, i32)>,
    /// The cells where each painted bridge meets its banks.
    pub bridge_landings: Vec<(i32, i32)>,
}

pub fn chebyshev(a: (i32, i32), b: (i32, i32)) -> i32 {
    (a.0 - b.0).abs().max((a.1 - b.1).abs())
}

pub fn generate(config: &GameConfig, rng: &mut Pcg32) -> Layout {
    // The terrain comes from its own stream, so its shape does not depend on how
    // the match RNG has been drawn from.
    let mut world = mapgen::generate(config, &mut Pcg32::new(config.rules.seed ^ MAP_SEED));
    mapgen::apply_symmetry(&mut world, config);

    // Bases are placed before they are carved, from the caller's stream.
    let base_centers = base::place_bases(config, rng);
    for (team, &(cx, cy)) in base_centers.iter().enumerate() {
        base::carve_base(&mut world, cx, cy, team as u8);
    }

    let area = config.rules.world_w * config.rules.world_h;
    let mut terrain_rng = Pcg32::new(config.rules.seed ^ TERRAIN_SEED);
    let mut crossings = Vec::new();
    if config.rules.water {
        crossings.extend(liquid(
            &mut world,
            &mut terrain_rng,
            area,
            (
                Terrain::WaterPuddle,
                Terrain::WaterLake,
                Terrain::WaterRiver,
            ),
            &base_centers,
            0,
        ));
    }
    if config.rules.lava {
        crossings.extend(liquid(
            &mut world,
            &mut terrain_rng,
            area,
            (Terrain::LavaPuddle, Terrain::LavaLake, Terrain::LavaRiver),
            &base_centers,
            2,
        ));
    }
    let bridge_landings = mapgen::paint_bridges(&mut world, &crossings);

    // After the liquids, so a pool cannot cut the corridor and seal a base.
    base::connect_bases(&mut world, &base_centers, &mut terrain_rng);

    let mut egg_rng = Pcg32::new(config.rules.seed ^ egg::EGG_SEED);
    let egg = egg::place_egg(&world, &mut egg_rng);
    if let Some(at) = egg {
        let inverted = egg_rng.below(2) == 0;
        egg::write_egg(&mut world, at, inverted);
    }

    let spawn_dirs = (0..config.teams)
        .map(|team| if team == 0 { Dir::E } else { Dir::W })
        .collect();
    world.layout_id = layout_id(config);
    world.rebuild_codes();
    world.mark_baseline();
    Layout {
        world,
        base_centers,
        spawn_dirs,
        egg,
        bridge_landings,
    }
}

/// One liquid family: small puddles, a lake or two, and winding rivers, all
/// only over dirt and clear of the bases.
fn liquid(
    world: &mut World,
    rng: &mut Pcg32,
    area: i32,
    (puddle, lake, river): (Terrain, Terrain, Terrain),
    base_centers: &[(i32, i32)],
    first_river: u8,
) -> Vec<mapgen::Crossing> {
    mapgen::scatter(
        world,
        rng,
        puddle,
        (area / PUDDLE_AREA).max(1),
        (3, 7),
        base_centers,
        LIQUID_BASE_CLEAR,
    );
    mapgen::scatter(
        world,
        rng,
        lake,
        (area / LAKE_AREA).max(1),
        (12, 22),
        base_centers,
        LIQUID_BASE_CLEAR,
    );
    let mut crossings = Vec::new();
    for id in 0..RIVERS {
        crossings.extend(mapgen::river(
            world,
            rng,
            river,
            (3, 6),
            base_centers,
            LIQUID_BASE_CLEAR,
            first_river + id as u8,
        ));
    }
    crossings
}

pub(crate) fn reflect(config: &GameConfig, (x, y): (i32, i32)) -> (i32, i32) {
    match config.rules.symmetry {
        Symmetry::Mirror => (config.rules.world_w - 1 - x, y),
        Symmetry::Rotational => (config.rules.world_w - 1 - x, config.rules.world_h - 1 - y),
        Symmetry::None => (x, y),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::MapFamily;

    fn layout(seed: u64) -> Layout {
        generate(&GameConfig::faithful_original(seed), &mut Pcg32::new(seed))
    }

    fn center_distance(l: &Layout) -> i32 {
        let (a, b) = (l.base_centers[0], l.base_centers[1]);
        chebyshev(a, b)
    }

    #[test]
    fn faithful_map_has_two_bases() {
        let layout = layout(1);
        assert_eq!(layout.base_centers.len(), 2);
        assert!(center_distance(&layout) > 0);
    }

    #[test]
    fn base_centres_stay_in_the_dos_rectangle_and_separation() {
        let mut distinct = std::collections::HashSet::new();
        for seed in 0..300u64 {
            let layout = layout(seed);
            let (x0, x1) = (
                BASE_PLACEMENT_INSET,
                layout.world.w - 1 - BASE_PLACEMENT_INSET,
            );
            let (y0, y1) = (
                BASE_PLACEMENT_INSET,
                layout.world.h - 1 - BASE_PLACEMENT_INSET,
            );
            for &(x, y) in &layout.base_centers {
                assert!(
                    (x0..=x1).contains(&x) && (y0..=y1).contains(&y),
                    "seed {seed}"
                );
            }
            assert!(
                center_distance(&layout) >= MIN_BASE_SEPARATION,
                "seed {seed} too close"
            );
            distinct.insert(layout.base_centers.clone());
        }
        assert!(distinct.len() > 50, "placement is not random: {distinct:?}");
    }

    fn sixteen_bases_are_apart(world_w: i32, world_h: i32, adjacent: bool) {
        for seed in 0..50u64 {
            let mut config = GameConfig::faithful_original(seed);
            config.teams = 16;
            config.rules.world_w = world_w;
            config.rules.world_h = world_h;
            config.rules.bases_adjacent = adjacent;
            let layout = generate(&config, &mut Pcg32::new(seed));
            assert_eq!(layout.base_centers.len(), config.teams as usize);
            for (i, &a) in layout.base_centers.iter().enumerate() {
                assert!(
                    a.0 > BASE_HALF
                        && a.0 < world_w - 1 - BASE_HALF
                        && a.1 > BASE_HALF
                        && a.1 < world_h - 1 - BASE_HALF,
                    "seed {seed}: base {a:?} leaves the {world_w}x{world_h} map"
                );
                for &b in &layout.base_centers[i + 1..] {
                    let gap = chebyshev(a, b);
                    assert!(
                        gap > 2 * BASE_HALF,
                        "seed {seed}: bases {a:?} and {b:?} overlap"
                    );
                }
            }
        }
    }

    #[test]
    fn sixteen_bases_do_not_overlap() {
        sixteen_bases_are_apart(1024, 512, false);
    }

    #[test]
    fn sixteen_adjacent_bases_do_not_overlap() {
        sixteen_bases_are_apart(1024, 512, true);
    }

    #[test]
    fn sixteen_bases_fit_a_small_map() {
        sixteen_bases_are_apart(512, 384, false);
    }

    #[test]
    fn sixteen_adjacent_bases_fit_a_small_map() {
        sixteen_bases_are_apart(512, 384, true);
    }

    #[test]
    fn ring_bases_keep_every_roster_apart() {
        for teams in 2..=16 {
            for symmetry in [Symmetry::None, Symmetry::Mirror, Symmetry::Rotational] {
                let mut config = GameConfig::faithful_original(1);
                config.teams = teams;
                config.rules.world_w = 512;
                config.rules.world_h = 384;
                config.rules.symmetry = symmetry;
                let centers = base::ring_bases(&config);
                assert_eq!(centers.len(), teams as usize);
                for (i, &a) in centers.iter().enumerate() {
                    for &b in &centers[i + 1..] {
                        assert!(
                            base::bases_do_not_overlap(a, b),
                            "{teams} teams, {symmetry:?}: {a:?} and {b:?} overlap"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn crowded_symmetric_bases_stay_symmetric() {
        for symmetry in [Symmetry::Mirror, Symmetry::Rotational] {
            let mut config = GameConfig::faithful_original(1);
            config.teams = 16;
            config.rules.world_w = 512;
            config.rules.world_h = 384;
            config.rules.symmetry = symmetry;
            let layout = generate(&config, &mut Pcg32::new(1));
            for &center in &layout.base_centers {
                assert!(
                    layout.base_centers.contains(&reflect(&config, center)),
                    "{symmetry:?}: base {center:?} has no mirror"
                );
            }
        }
    }

    #[test]
    fn adjacent_bases_sit_close_without_overlapping() {
        let mut config = GameConfig::faithful_original(1);
        config.rules.bases_adjacent = true;
        let adjacent = generate(&config, &mut Pcg32::new(1));

        let adjacent_distance = center_distance(&adjacent);
        assert!(adjacent_distance > 2 * BASE_HALF, "bases overlap");
        assert!(
            adjacent_distance < MIN_BASE_SEPARATION,
            "adjacent bases {adjacent_distance} px apart"
        );
    }

    #[test]
    fn team_spawns_are_distinct_and_clear_of_the_walls() {
        for count in 1..=16usize {
            let spawns = team_spawns(500, 300, count);
            assert_eq!(spawns.len(), count);
            let distinct: std::collections::HashSet<(i32, i32)> = spawns.iter().copied().collect();
            assert_eq!(distinct.len(), count, "count {count}");
            for (x, y) in spawns {
                assert!((x - 500).abs() <= BASE_HALF - 1 - 3, "count {count} x {x}");
                assert!((y - 300).abs() <= BASE_HALF - 1 - 3, "count {count} y {y}");
            }
        }
    }

    #[test]
    fn base_interior_is_empty_and_walled() {
        let layout = layout(1);
        let (cx, cy) = layout.base_centers[0];

        assert_eq!(layout.world.get(cx, cy), Terrain::Empty);
        assert_eq!(
            layout.world.get(cx - (BASE_HALF - 1), cy - (BASE_HALF - 1)),
            Terrain::Empty
        );
        assert_eq!(layout.world.get(cx - BASE_HALF, cy), Terrain::BaseWall(0));
        assert_eq!(layout.world.get(cx + BASE_HALF, cy), Terrain::BaseWall(0));
    }

    #[test]
    fn base_openings_are_seven_wide() {
        let layout = layout(1);
        let (cx, cy) = layout.base_centers[0];
        let top = cy - BASE_HALF;

        let mut open = 0;
        for x in cx - BASE_HALF..=cx + BASE_HALF {
            if layout.world.get(x, top) == Terrain::Empty {
                open += 1;
            }
        }
        assert_eq!(open, BASE_OPENING);
    }

    #[test]
    fn rock_surrounds_the_blob_and_never_walls_a_base_in() {
        for seed in 0..50u64 {
            let layout = layout(seed);
            for (x, y) in [
                (2, 2),
                (layout.world.w - 3, 2),
                (2, layout.world.h - 3),
                (layout.world.w - 3, layout.world.h - 3),
            ] {
                assert_eq!(layout.world.get(x, y), Terrain::Rock, "seed {seed}");
            }
            for &(cx, cy) in &layout.base_centers {
                assert!(
                    base_has_an_exit(&layout, cx, cy),
                    "seed {seed}: base walled in"
                );
            }
        }
    }

    /// Liquids must leave the base an opening too: a pool capped onto both
    /// mouths would trap the tank in terrain it cannot dig.
    #[test]
    fn liquids_never_wall_a_base_in() {
        for seed in 0..50u64 {
            let mut config = GameConfig::faithful_original(seed);
            config.rules.water = true;
            config.rules.lava = true;
            let layout = generate(&config, &mut Pcg32::new(seed));
            for &(cx, cy) in &layout.base_centers {
                assert!(
                    base_has_an_exit(&layout, cx, cy),
                    "seed {seed}: base walled in"
                );
            }
        }
    }

    /// Rock blobs can bite up to a base and a pool can sit outside it, so a
    /// single opening may be sealed; the tank must still have one it can leave.
    fn base_has_an_exit(layout: &Layout, cx: i32, cy: i32) -> bool {
        [cy - BASE_HALF - 1, cy + BASE_HALF + 1].iter().any(|&ey| {
            (cx - BASE_OPENING / 2..=cx + BASE_OPENING / 2)
                .all(|x| !layout.world.get(x, ey).is_solid())
        })
    }

    /// The word lies in the middle third, in one of the two outer sixths.
    #[test]
    fn the_egg_word_lies_in_the_dirt_of_one_outer_sixth() {
        let mut sixths = [false, false];
        let mut inverted = [false, false];
        for seed in 0..200u64 {
            let layout = layout(seed);
            let (ex, ey) = layout.egg.unwrap_or_else(|| panic!("seed {seed}: no room"));
            let (w, h) = (layout.world.w, layout.world.h);
            assert!((w / 3..2 * w / 3).contains(&ex), "seed {seed} x {ex}");
            assert!(
                (0..h / 6).contains(&ey) || (5 * h / 6..h).contains(&ey),
                "seed {seed} y {ey}"
            );
            sixths[usize::from(ey >= h / 2)] = true;
            let corner = layout.world.get(ex - EGG_OUTER, ey - EGG_OUTER);
            inverted[usize::from(corner == Terrain::DirtDark)] = true;
            for dy in -EGG_OUTER..EGG_H + EGG_OUTER {
                for dx in -EGG_OUTER..EGG_W + EGG_OUTER {
                    let tile = layout.world.get(ex + dx, ey + dy);
                    let want = egg::egg_tile(dx, dy, corner == Terrain::DirtDark);
                    assert_eq!(tile, want, "seed {seed}: word pixel");
                }
            }
        }
        assert!(sixths[0] && sixths[1], "both sixths get the word");
        assert!(inverted[0] && inverted[1], "both contrasts get used");
    }

    #[test]
    fn the_dirt_blob_is_not_a_rectangle() {
        let irregular = (0..20u64).any(|seed| {
            let layout = layout(seed);
            (ROCK_BORDER..layout.world.h - ROCK_BORDER).any(|y| {
                (ROCK_BORDER..layout.world.w - ROCK_BORDER)
                    .any(|x| layout.world.get(x, y) == Terrain::Rock)
            })
        });
        assert!(irregular, "the dirt region is still a plain rectangle");
    }

    #[test]
    fn the_dirt_is_one_main_blob() {
        for seed in 0..40u64 {
            let layout = layout(seed);
            let (main, total) = dirt_components(&layout);
            assert!(
                main * 100 >= total * 98,
                "seed {seed}: main blob {main} of {total}"
            );
        }
    }

    /// Largest dirt component and total dirt, like DOS's 99.6% main blob.
    fn dirt_components(layout: &Layout) -> (usize, usize) {
        let (w, h) = (layout.world.w, layout.world.h);
        let dirt: Vec<bool> = layout.world.tiles().iter().map(|t| t.is_dirt()).collect();
        let total = dirt.iter().filter(|d| **d).count();
        let mut seen = vec![false; dirt.len()];
        let mut largest = 0;
        for start in 0..dirt.len() {
            if !dirt[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut stack = vec![start];
            let mut size = 0;
            while let Some(i) = stack.pop() {
                size += 1;
                let (x, y) = (i as i32 % w, i as i32 / w);
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    if nx < 0 || ny < 0 || nx >= w || ny >= h {
                        continue;
                    }
                    let j = (ny * w + nx) as usize;
                    if dirt[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
            largest = largest.max(size);
        }
        (largest, total)
    }

    #[test]
    fn liquids_scatter_only_when_enabled() {
        let mut config = GameConfig::faithful_original(3);
        let faithful = generate(&config, &mut Pcg32::new(config.rules.seed));
        assert!(!faithful.world.tiles().iter().any(|t| t.is_liquid()));

        config.rules.water = true;
        config.rules.lava = true;
        let scattered = generate(&config, &mut Pcg32::new(config.rules.seed));
        let count = |liquid: fn(Terrain) -> bool| {
            scattered
                .world
                .tiles()
                .iter()
                .filter(|&&t| liquid(t))
                .count()
        };
        assert!(count(Terrain::is_water) > 0, "water did not spawn");
        assert!(count(Terrain::is_lava) > 0, "lava did not spawn");

        for &(cx, cy) in &scattered.base_centers {
            for y in cy - BASE_HALF..=cy + BASE_HALF {
                for x in cx - BASE_HALF..=cx + BASE_HALF {
                    assert!(
                        !scattered.world.get(x, y).is_liquid(),
                        "terrain walls in the base at {x},{y}"
                    );
                }
            }
        }
    }

    /// Bots route across rivers by their bridges, so every water river must
    /// leave the bridge landings the generator painted.
    #[test]
    fn water_rivers_leave_bridge_landings() {
        for seed in 0..30u64 {
            let mut config = GameConfig::faithful_original(seed);
            config.rules.water = true;
            let layout = generate(&config, &mut Pcg32::new(seed));
            if !layout.world.tiles().contains(&Terrain::WaterRiver) {
                continue;
            }
            assert!(
                !layout.bridge_landings.is_empty(),
                "seed {seed}: river without a bridge"
            );
            for &(x, y) in &layout.bridge_landings {
                assert!(
                    !layout.world.get(x, y).is_solid(),
                    "seed {seed}: landing at {x},{y} is not passable"
                );
            }
        }
    }

    #[test]
    fn every_liquid_shape_is_generated() {
        for seed in 0..30u64 {
            let mut config = GameConfig::faithful_original(seed);
            config.rules.water = true;
            config.rules.lava = true;
            let layout = generate(&config, &mut Pcg32::new(seed));
            for shape in [
                Terrain::WaterPuddle,
                Terrain::WaterLake,
                Terrain::WaterRiver,
                Terrain::LavaPuddle,
                Terrain::LavaLake,
                Terrain::LavaRiver,
            ] {
                assert!(
                    layout.world.tiles().contains(&shape),
                    "seed {seed}: no {shape:?}"
                );
            }
        }
    }

    #[test]
    fn dirt_shades_are_mixed_randomly() {
        let layout = layout(1);
        let (mut light, mut dark) = (0u32, 0u32);
        let mut adjacent_same = false;
        for y in ROCK_BORDER..layout.world.h - ROCK_BORDER {
            for x in ROCK_BORDER..layout.world.w - ROCK_BORDER {
                match layout.world.get(x, y) {
                    Terrain::DirtLight => light += 1,
                    Terrain::DirtDark => dark += 1,
                    _ => continue,
                }
                if layout.world.get(x + 1, y) == layout.world.get(x, y) {
                    adjacent_same = true;
                }
            }
        }
        let total = light + dark;
        assert!(
            light * 4 > total && dark * 4 > total,
            "{light}/{total} light"
        );
        assert!(adjacent_same, "a checkerboard is not the dirt dither");
    }

    const FAMILIES: [MapFamily; 5] = [
        MapFamily::Classic,
        MapFamily::Scatter,
        MapFamily::Maze,
        MapFamily::Divide,
        MapFamily::Voronoi,
    ];

    fn family_layout(family: MapFamily, complexity: u16, symmetry: Symmetry, seed: u64) -> Layout {
        let mut config = GameConfig::faithful_original(seed);
        config.rules.map_family = family;
        config.rules.complexity = complexity;
        config.rules.symmetry = symmetry;
        generate(&config, &mut Pcg32::new(seed))
    }

    #[test]
    fn same_seed_reproduces_the_map_in_every_family() {
        for family in FAMILIES {
            let a = family_layout(family, 50, Symmetry::None, 7);
            let b = family_layout(family, 50, Symmetry::None, 7);
            assert_eq!(a.world.tiles(), b.world.tiles(), "{family:?}");
            assert_eq!(a.base_centers, b.base_centers, "{family:?}");
        }
    }

    #[test]
    fn symmetry_is_applied_to_the_generated_terrain() {
        for family in FAMILIES {
            for seed in 0..8u64 {
                let mut config = GameConfig::faithful_original(seed);
                config.rules.map_family = family;
                config.rules.complexity = 50;

                for symmetry in [Symmetry::Mirror, Symmetry::Rotational] {
                    config.rules.symmetry = symmetry;
                    let mut world = mapgen::generate(&config, &mut Pcg32::new(seed ^ MAP_SEED));
                    mapgen::apply_symmetry(&mut world, &config);
                    for y in 0..world.h {
                        for x in 0..world.w {
                            let (rx, ry) = match symmetry {
                                Symmetry::Mirror => (world.w - 1 - x, y),
                                _ => (world.w - 1 - x, world.h - 1 - y),
                            };
                            assert_eq!(
                                world.get(x, y),
                                world.get(rx, ry),
                                "{family:?} {symmetry:?} seed {seed}"
                            );
                        }
                    }
                }
            }
        }
    }

    fn main_tank_region(layout: &Layout) -> (Vec<i32>, i32) {
        let (label, sizes) = crate::mapgen::tank_regions(&layout.world);
        let main = crate::mapgen::largest_tank_region(&sizes);
        assert!(main >= 0, "no tank-sized region");
        (label, main)
    }

    fn every_base_is_reachable(family: MapFamily) {
        for liquids in [false, true] {
            for symmetry in [Symmetry::None, Symmetry::Mirror, Symmetry::Rotational] {
                for seed in 0..12u64 {
                    let mut config = GameConfig::faithful_original(seed);
                    config.rules.map_family = family;
                    config.rules.complexity = 100;
                    config.rules.symmetry = symmetry;
                    config.rules.water = liquids;
                    config.rules.lava = liquids;
                    let layout = generate(&config, &mut Pcg32::new(seed));
                    let (label, main) = main_tank_region(&layout);
                    for &(x, y) in &layout.base_centers {
                        assert_eq!(
                            label[(y * layout.world.w + x) as usize],
                            main,
                            "{family:?} {symmetry:?} liquids {liquids} seed {seed}: base {x},{y} has no tank-wide exit"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn crowded_maps_leave_every_base_a_tank_exit() {
        let cases = [
            (MapFamily::Classic, 512, 384, 9, 25, false, 62u64),
            (MapFamily::Classic, 512, 384, 8, 25, false, 34),
            (MapFamily::Scatter, 768, 384, 6, 100, true, 3),
        ];
        for (family, w, h, teams, complexity, liquids, seed) in cases {
            let mut config = GameConfig::default_match(seed);
            config.rules.map_family = family;
            config.rules.world_w = w;
            config.rules.world_h = h;
            config.teams = teams;
            config.rules.complexity = complexity;
            config.rules.water = liquids;
            config.rules.lava = liquids;
            let layout = generate(&config, &mut Pcg32::new(seed));
            let (label, main) = main_tank_region(&layout);
            for &(x, y) in &layout.base_centers {
                let id = label[(y * layout.world.w + x) as usize];
                assert_eq!(
                    id, main,
                    "{family:?} {w}x{h} {teams} teams liquids {liquids} seed {seed}: base {x},{y} trapped (region {id}, main {main})"
                );
            }
        }
    }

    #[test]
    fn classic_maps_leave_every_base_reachable() {
        every_base_is_reachable(MapFamily::Classic);
    }

    #[test]
    fn scatter_maps_leave_every_base_reachable() {
        every_base_is_reachable(MapFamily::Scatter);
    }

    #[test]
    fn maze_maps_leave_every_base_reachable() {
        every_base_is_reachable(MapFamily::Maze);
    }

    #[test]
    fn divide_maps_leave_every_base_reachable() {
        every_base_is_reachable(MapFamily::Divide);
    }

    #[test]
    fn voronoi_maps_leave_every_base_reachable() {
        every_base_is_reachable(MapFamily::Voronoi);
    }

    #[test]
    fn complexity_adds_obstacles() {
        let terrain = |family, complexity, kinds: &[_]| {
            family_layout(family, complexity, Symmetry::None, 3)
                .world
                .tiles()
                .iter()
                .filter(|t| kinds.contains(*t))
                .count()
        };
        // Scatter grows solid rock; the wall families grow their thin fences.
        assert!(
            terrain(MapFamily::Scatter, 100, &[Terrain::Rock])
                > terrain(MapFamily::Scatter, 0, &[Terrain::Rock])
        );
        for family in [MapFamily::Maze, MapFamily::Divide, MapFamily::Voronoi] {
            assert!(
                terrain(family, 100, &[Terrain::Empty]) > terrain(family, 0, &[Terrain::Empty]),
                "{family:?}"
            );
        }
    }

    /// A classic map smaller than the DOS world still has all four wandering
    /// borders.
    #[test]
    fn classic_borders_wander_on_a_small_map() {
        for seed in 0..5u64 {
            let mut config = GameConfig::faithful_original(seed);
            config.rules.world_w = 512;
            config.rules.world_h = 384;
            let layout = generate(&config, &mut Pcg32::new(seed));
            let (w, h) = (layout.world.w, layout.world.h);
            let rock = |x, y| layout.world.get(x, y) == Terrain::Rock;
            let xs = w / 4..3 * w / 4;
            let ys = h / 4..3 * h / 4;
            let top: Vec<usize> = xs
                .clone()
                .map(|x| (0..h).position(|y| !rock(x, y)).unwrap())
                .collect();
            let bottom: Vec<usize> = xs
                .map(|x| (0..h).rev().position(|y| !rock(x, y)).unwrap())
                .collect();
            let left: Vec<usize> = ys
                .clone()
                .map(|y| (0..w).position(|x| !rock(x, y)).unwrap())
                .collect();
            let right: Vec<usize> = ys
                .map(|y| (0..w).rev().position(|x| !rock(x, y)).unwrap())
                .collect();
            let spread = |v: &[usize]| v.iter().max().unwrap() - v.iter().min().unwrap();
            for (side, depths) in [
                ("top", &top),
                ("bottom", &bottom),
                ("left", &left),
                ("right", &right),
            ] {
                assert!(spread(depths) > 8, "seed {seed}: {side} is flat");
            }
        }
    }

    /// The first base wall cell that is no longer its team's wall, and its base.
    fn wall_breach(layout: &Layout) -> Option<(i32, i32, i32, i32)> {
        for &(cx, cy) in &layout.base_centers {
            for y in cy - BASE_HALF..=cy + BASE_HALF {
                for x in cx - BASE_HALF..=cx + BASE_HALF {
                    let on_wall =
                        x.abs_diff(cx) == BASE_HALF as u32 || y.abs_diff(cy) == BASE_HALF as u32;
                    let in_opening = y.abs_diff(cy) == BASE_HALF as u32
                        && (cx - BASE_OPENING / 2..cx - BASE_OPENING / 2 + BASE_OPENING)
                            .contains(&x);
                    if on_wall
                        && !in_opening
                        && !matches!(layout.world.get(x, y), Terrain::BaseWall(_))
                    {
                        return Some((cx, cy, x, y));
                    }
                }
            }
        }
        None
    }

    /// A sealed base is rescued through one of its openings, never by breaching
    /// a wall: that would give the base a third entrance.
    #[test]
    fn a_rescued_base_keeps_its_walls() {
        let cases = [
            (MapFamily::Scatter, 25, false, 242u64),
            (MapFamily::Scatter, 25, true, 242),
            (MapFamily::Scatter, 100, false, 57),
            (MapFamily::Classic, 25, true, 457),
        ];
        for (family, complexity, liquids, seed) in cases {
            let mut config = GameConfig::default_match(seed);
            config.rules.map_family = family;
            config.rules.complexity = complexity;
            config.rules.water = liquids;
            config.rules.lava = liquids;
            let layout = generate(&config, &mut Pcg32::new(seed));
            let (label, main) = main_tank_region(&layout);
            for &(cx, cy) in &layout.base_centers {
                assert_eq!(
                    label[(cy * layout.world.w + cx) as usize],
                    main,
                    "{family:?} seed {seed}: base {cx},{cy} sealed"
                );
            }
            if let Some((cx, cy, x, y)) = wall_breach(&layout) {
                panic!("{family:?} seed {seed}: base {cx},{cy} breached at {x},{y}");
            }
        }
    }

    /// Crowded adjacent bases are the tightest case: a rescue target can land
    /// in a neighbour's box. Every base must still connect through an opening.
    #[test]
    fn crowded_adjacent_bases_are_rescued_through_their_openings() {
        for seed in 0..50u64 {
            let mut config = GameConfig::default_match(seed);
            config.teams = 9;
            config.rules.bases_adjacent = true;
            config.rules.world_w = 512;
            config.rules.world_h = 384;
            config.rules.water = true;
            config.rules.lava = true;
            let layout = generate(&config, &mut Pcg32::new(seed));
            let (label, main) = main_tank_region(&layout);
            for &(cx, cy) in &layout.base_centers {
                assert_eq!(
                    label[(cy * layout.world.w + cx) as usize],
                    main,
                    "seed {seed}: base {cx},{cy} sealed"
                );
            }
            if let Some((cx, cy, x, y)) = wall_breach(&layout) {
                panic!("seed {seed}: base {cx},{cy} breached at {x},{y}");
            }
        }
    }

    #[test]
    fn every_family_keeps_a_solid_border() {
        for family in FAMILIES {
            let layout = family_layout(family, 50, Symmetry::None, 5);
            let (w, h) = (layout.world.w, layout.world.h);
            for (x, y) in [(2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)] {
                assert!(layout.world.get(x, y).is_solid(), "{family:?} {x},{y}");
            }
        }
    }
}
