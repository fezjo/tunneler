use crate::config::{GameConfig, Symmetry};
use crate::mapgen::{dirt, TANK_HALF};
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

use super::{chebyshev, reflect};

pub const BASE_HALF: i32 = 17;
pub const BASE_OPENING: i32 = 7;
/// Gap between the walls of two adjacent bases.
pub const BASE_ADJACENT_GAP: i32 = 12;

/// DOS picks each base centre uniformly in the map inset 160 px: x 160..863,
/// y 160..351 (`RE_FINDINGS` → World and map generation).
pub const BASE_PLACEMENT_INSET: i32 = 160;
/// Rejection sampling keeps base centres at least this far apart along their
/// longer axis: DOS rejects `Distance < 101`, which is `max(|dx|, |dy|)` at
/// this range (`FUN_1000_0c65`, `FUN_1000_23d7`).
pub const MIN_BASE_SEPARATION: i32 = 101;
const PLACEMENT_TRIES: u32 = 64;

pub(super) fn place_bases(config: &GameConfig, rng: &mut Pcg32) -> Vec<(i32, i32)> {
    if config.rules.bases_adjacent {
        let centers = adjacent_bases(config);
        if bases_are_clear(config, &centers) {
            return centers;
        }
    }
    let (x0, x1) = (
        BASE_PLACEMENT_INSET,
        config.rules.world_w - 1 - BASE_PLACEMENT_INSET,
    );
    let (y0, y1) = (
        BASE_PLACEMENT_INSET,
        config.rules.world_h - 1 - BASE_PLACEMENT_INSET,
    );
    let mirrored = config.rules.symmetry != Symmetry::None;
    let to_place = if mirrored {
        config.teams.div_ceil(2)
    } else {
        config.teams
    } as usize;
    let mut centers: Vec<(i32, i32)> = Vec::new();
    for _ in 0..to_place {
        let center = random_center(config, rng, &centers, (x0, x1), (y0, y1));
        let center = if clear_of(config, &centers, center) {
            center
        } else {
            spread_center(config, rng, &centers, (x0, x1), (y0, y1))
        };
        centers.push(center);
    }
    for i in 0..config.teams as usize - to_place {
        centers.push(reflect(config, centers[i]));
    }
    if bases_are_clear(config, &centers) {
        centers
    } else {
        ring_bases(config)
    }
}

fn bases_are_clear(config: &GameConfig, centers: &[(i32, i32)]) -> bool {
    centers.iter().enumerate().all(|(i, &a)| {
        a.0 > BASE_HALF
            && a.0 < config.rules.world_w - 1 - BASE_HALF
            && a.1 > BASE_HALF
            && a.1 < config.rules.world_h - 1 - BASE_HALF
            && centers[i + 1..].iter().all(|&b| bases_do_not_overlap(a, b))
    })
}

pub(super) fn bases_do_not_overlap(a: (i32, i32), b: (i32, i32)) -> bool {
    (a.0 - b.0).abs() > 2 * BASE_HALF || (a.1 - b.1).abs() > 2 * BASE_HALF
}

/// The last resort for crowded maps: evenly spaced bases around the map's
/// perimeter, where there is always room at the supported sizes. A symmetric
/// map places half the bases and reflects them.
pub(super) fn ring_bases(config: &GameConfig) -> Vec<(i32, i32)> {
    let mirrored = config.rules.symmetry != Symmetry::None;
    let count = if mirrored {
        (config.teams as usize).div_ceil(2)
    } else {
        config.teams as usize
    };
    let mut centers = match config.rules.symmetry {
        Symmetry::None => full_ring(config, count),
        Symmetry::Mirror => mirror_half_ring(config, count),
        Symmetry::Rotational => rotation_half_ring(config, count),
    };
    if mirrored {
        for i in 0..config.teams as usize - count {
            centers.push(reflect(config, centers[i]));
        }
    }
    centers
}

fn ring_bounds(config: &GameConfig) -> (i32, i32, i32, i32) {
    let (left, top) = (BASE_HALF + 1, BASE_HALF + 1);
    (
        left,
        top,
        config.rules.world_w - 1 - left,
        config.rules.world_h - 1 - top,
    )
}

fn full_ring(config: &GameConfig, count: usize) -> Vec<(i32, i32)> {
    let (left, top, right, bottom) = ring_bounds(config);
    let (wide, tall) = (right - left, bottom - top);
    let perimeter = 2 * (wide + tall);
    (0..count as i32)
        .map(|base| {
            let at = base * perimeter / count as i32;
            if at < wide {
                (left + at, top)
            } else if at < wide + tall {
                (right, top + at - wide)
            } else if at < 2 * wide + tall {
                (right - (at - wide - tall), bottom)
            } else {
                (left, bottom - (at - 2 * wide - tall))
            }
        })
        .collect()
}

fn mirror_half_ring(config: &GameConfig, count: usize) -> Vec<(i32, i32)> {
    let (left, top, right, bottom) = ring_bounds(config);
    let (half_wide, tall) = ((right - left) / 2, bottom - top);
    let mid = left + half_wide;
    let length = 2 * half_wide + tall;
    (0..count as i32)
        .map(|base| {
            let at = (2 * base + 1) * length / (2 * count as i32);
            if at < half_wide {
                (mid - at, top)
            } else if at < half_wide + tall {
                (left, top + at - half_wide)
            } else {
                (left + at - half_wide - tall, bottom)
            }
        })
        .collect()
}

fn rotation_half_ring(config: &GameConfig, count: usize) -> Vec<(i32, i32)> {
    let (left, top, right, bottom) = ring_bounds(config);
    let (wide, tall) = (right - left, bottom - top);
    let length = wide + tall;
    (0..count as i32)
        .map(|base| {
            let at = (2 * base + 1) * length / (2 * count as i32);
            if at < wide {
                (left + at, top)
            } else {
                (right, top + at - wide)
            }
        })
        .collect()
}

/// The DOS rule: redraw a centre until it clears the ones already placed, up to
/// `PLACEMENT_TRIES` times.
fn random_center(
    config: &GameConfig,
    rng: &mut Pcg32,
    centers: &[(i32, i32)],
    (x0, x1): (i32, i32),
    (y0, y1): (i32, i32),
) -> (i32, i32) {
    let mut center = (rng.range(x0, x1), rng.range(y0, y1));
    for _ in 0..PLACEMENT_TRIES {
        if clear_of(config, centers, center) {
            break;
        }
        center = (rng.range(x0, x1), rng.range(y0, y1));
    }
    center
}

/// Crowded modern rosters need more than rejection: take the candidate that
/// leaves the most room, so every base stays apart.
fn spread_center(
    config: &GameConfig,
    rng: &mut Pcg32,
    centers: &[(i32, i32)],
    (x0, x1): (i32, i32),
    (y0, y1): (i32, i32),
) -> (i32, i32) {
    let mut best = (rng.range(x0, x1), rng.range(y0, y1));
    let mut best_room = clearance(config, centers, best);
    for _ in 0..PLACEMENT_TRIES {
        let center = (rng.range(x0, x1), rng.range(y0, y1));
        let room = clearance(config, centers, center);
        if room > best_room {
            best = center;
            best_room = room;
        }
    }
    best
}

fn clear_of(config: &GameConfig, centers: &[(i32, i32)], center: (i32, i32)) -> bool {
    let mirrored = config.rules.symmetry != Symmetry::None;
    centers.iter().all(|&c| separated(center, c))
        && (!mirrored
            || (separated(center, reflect(config, center))
                && centers
                    .iter()
                    .all(|&c| separated(reflect(config, center), c))))
}

fn clearance(config: &GameConfig, centers: &[(i32, i32)], center: (i32, i32)) -> i32 {
    let mirrored = config.rules.symmetry != Symmetry::None;
    let mut room = i32::MAX;
    if mirrored {
        room = chebyshev(center, reflect(config, center));
    }
    for &c in centers {
        room = room.min(chebyshev(center, c));
        if mirrored {
            room = room.min(chebyshev(reflect(config, center), c));
            room = room.min(chebyshev(center, reflect(config, c)));
        }
    }
    room
}

fn separated(a: (i32, i32), b: (i32, i32)) -> bool {
    chebyshev(a, b) >= MIN_BASE_SEPARATION
}

/// Rescue any base that cannot drive into the map's main tank-sized region.
/// The corridor leaves through an opening; its walls are never breached.
pub(super) fn connect_bases(world: &mut World, centers: &[(i32, i32)], rng: &mut Pcg32) {
    let (label, sizes) = crate::mapgen::tank_regions(world);
    let main = crate::mapgen::largest_tank_region(&sizes);
    if main < 0 {
        return;
    }
    let mut main_cells: Vec<bool> = label.iter().map(|&id| id == main).collect();
    let blocked = wall_clearance(world);
    for &(cx, cy) in centers {
        let Some(path) = rescue_path(world, &main_cells, &blocked, cx, cy) else {
            continue;
        };
        if path.len() == 1 {
            continue;
        }
        for &(x, y) in &path {
            carve_dirt(world, rng, x, y);
            main_cells[(y * world.w + x) as usize] = true;
        }
    }
}

/// Cells whose 7x7 tank box would touch a base wall.
fn wall_clearance(world: &World) -> Vec<bool> {
    let n = (world.w * world.h) as usize;
    let mut blocked = vec![false; n];
    for y in 0..world.h {
        for x in 0..world.w {
            blocked[(y * world.w + x) as usize] |= x < TANK_HALF
                || y < TANK_HALF
                || x >= world.w - TANK_HALF
                || y >= world.h - TANK_HALF;
            if !matches!(world.get(x, y), Terrain::BaseWall(_)) {
                continue;
            }
            for dy in -TANK_HALF..=TANK_HALF {
                for dx in -TANK_HALF..=TANK_HALF {
                    let (bx, by) = (x + dx, y + dy);
                    if (0..world.w).contains(&bx) && (0..world.h).contains(&by) {
                        blocked[(by * world.w + bx) as usize] = true;
                    }
                }
            }
        }
    }
    blocked
}

/// Shortest path from the base centre to the main tank-sized region that keeps
/// a tank's 7x7 box clear of every base wall.
fn rescue_path(
    world: &World,
    main: &[bool],
    blocked: &[bool],
    cx: i32,
    cy: i32,
) -> Option<Vec<(i32, i32)>> {
    let n = (world.w * world.h) as usize;
    let start = (cy * world.w + cx) as usize;
    if blocked[start] {
        return None;
    }
    let mut parent = vec![usize::MAX; n];
    parent[start] = start;
    let mut queue = std::collections::VecDeque::from([start]);
    let mut target = None;
    while let Some(i) = queue.pop_front() {
        if main[i] {
            target = Some(i);
            break;
        }
        let (x, y) = (i as i32 % world.w, i as i32 / world.w);
        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let (nx, ny) = (x + dx, y + dy);
            if !(0..world.w).contains(&nx) || !(0..world.h).contains(&ny) {
                continue;
            }
            let j = (ny * world.w + nx) as usize;
            if parent[j] == usize::MAX && !blocked[j] {
                parent[j] = i;
                queue.push_back(j);
            }
        }
    }
    let mut i = target?;
    let mut path = Vec::new();
    loop {
        path.push((i as i32 % world.w, i as i32 / world.w));
        if i == start {
            break;
        }
        i = parent[i];
    }
    path.reverse();
    Some(path)
}

fn carve_dirt(world: &mut World, rng: &mut Pcg32, x: i32, y: i32) {
    for dy in -TANK_HALF..=TANK_HALF {
        for dx in -TANK_HALF..=TANK_HALF {
            let terrain = world.get(x + dx, y + dy);
            if terrain.is_solid() && !matches!(terrain, Terrain::BaseWall(_)) {
                world.set(x + dx, y + dy, dirt(rng));
            }
        }
    }
}

/// The bases side by side in the middle, used when `rules.bases_adjacent` is set.
fn adjacent_bases(config: &GameConfig) -> Vec<(i32, i32)> {
    let cy = config.rules.world_h / 2;
    let steps = (config.teams - 1).max(1) as i32;
    let spacing = 2 * BASE_HALF + BASE_ADJACENT_GAP;
    (0..config.teams)
        .map(|team| {
            (
                config.rules.world_w / 2 - spacing * steps / 2 + spacing * team as i32,
                cy,
            )
        })
        .collect()
}

/// Distinct spawn cells inside a team's base, one per tank, laid out in a
/// compact grid around the centre so a team of several tanks does not start
/// stacked. The grid stays at least three pixels clear of the walls.
pub fn team_spawns(cx: i32, cy: i32, count: usize) -> Vec<(i32, i32)> {
    const SPACING: i32 = 8;
    let mut cols = 1usize;
    while cols * cols < count {
        cols += 1;
    }
    let rows = count.div_ceil(cols);
    (0..count)
        .map(|i| {
            let col = (i % cols) as i32;
            let row = (i / cols) as i32;
            let dx = (2 * col - (cols as i32 - 1)) * SPACING / 2;
            let dy = (2 * row - (rows as i32 - 1)) * SPACING / 2;
            (cx + dx, cy + dy)
        })
        .collect()
}

pub(super) fn carve_base(world: &mut World, cx: i32, cy: i32, team: u8) {
    let x0 = cx - BASE_HALF;
    let y0 = cy - BASE_HALF;
    let x1 = cx + BASE_HALF;
    let y1 = cy + BASE_HALF;

    for y in y0 + 1..=y1 - 1 {
        for x in x0 + 1..=x1 - 1 {
            world.set(x, y, Terrain::Empty);
        }
    }
    for x in x0..=x1 {
        world.set(x, y0, Terrain::BaseWall(team));
        world.set(x, y1, Terrain::BaseWall(team));
    }
    for y in y0..=y1 {
        world.set(x0, y, Terrain::BaseWall(team));
        world.set(x1, y, Terrain::BaseWall(team));
    }

    let opening_start = cx - BASE_OPENING / 2;
    for x in opening_start..opening_start + BASE_OPENING {
        world.set(x, y0, Terrain::Empty);
        world.set(x, y1, Terrain::Empty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separation_is_measured_along_the_longer_axis() {
        assert!(separated((0, 0), (MIN_BASE_SEPARATION, 0)));
        assert!(!separated(
            (0, 0),
            (MIN_BASE_SEPARATION - 1, MIN_BASE_SEPARATION - 1)
        ));
    }
}
