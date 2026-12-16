use super::terrain::{largest_tank_region, tank_regions, TANK_HALF};
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// An axis-aligned fence is two pixels thick. Each of its rows holds a rock post
/// every `POST_PERIOD` pixels, the rows phased apart by `POST_PHASE`, so no
/// five-pixel run is clear across both rows: a five-pixel tank cannot cross a
/// wall run, while a shot threads the open gaps. The dashes below are wider
/// openings a tank drives through.
const POST_PERIOD: i32 = 10;
const POST_PHASE: [i32; 2] = [0, 5];
/// A wall at an arbitrary angle is two pixels thick and single-file, so a post
/// every five steps is what stops the five-pixel tank.
const ANGLED_POST: usize = 5;

/// Write one fence pixel: a post is always solid, a gap only clears dirt so it
/// never punches a hole through rock or another wall.
fn mark(world: &mut World, x: i32, y: i32, post: bool) {
    if post {
        world.set(x, y, Terrain::Rock);
    } else if world.get(x, y).is_dirt() {
        world.set(x, y, Terrain::Empty);
    }
}

/// One row of a vertical fence.
pub fn post_v(world: &mut World, x: i32, y: i32) {
    for (d, phase) in POST_PHASE.iter().enumerate() {
        mark(world, x + d as i32, y, y.rem_euclid(POST_PERIOD) == *phase);
    }
}

/// One column of a horizontal fence.
pub fn post_h(world: &mut World, x: i32, y: i32) {
    for (d, phase) in POST_PHASE.iter().enumerate() {
        mark(world, x, y + d as i32, x.rem_euclid(POST_PERIOD) == *phase);
    }
}

/// A vertical fence from `y0` to `y1`, broken by gaps a tank weaves through.
pub fn dashed_v(world: &mut World, x: i32, y0: i32, y1: i32, rng: &mut Pcg32) {
    let (mut y, end) = (y0, y1);
    while y <= end {
        for _ in 0..rng.range(30, 80) {
            if y > end {
                return;
            }
            post_v(world, x, y);
            y += 1;
        }
        y += rng.range(12, 26);
    }
}

/// A horizontal fence from `x0` to `x1`.
pub fn dashed_h(world: &mut World, x0: i32, x1: i32, y: i32, rng: &mut Pcg32) {
    let (mut x, end) = (x0, x1);
    while x <= end {
        for _ in 0..rng.range(30, 80) {
            if x > end {
                return;
            }
            post_h(world, x, y);
            x += 1;
        }
        x += rng.range(12, 26);
    }
}

/// A fence along an arbitrary line from `a` to `b`, dashed and post-studded.
pub fn fence_line(world: &mut World, a: (i32, i32), b: (i32, i32), rng: &mut Pcg32) {
    let (mut drawing, mut phase) = (true, rng.range(30, 80));
    walk_line(a, b, |x, y, step| {
        if drawing {
            let post = step.is_multiple_of(ANGLED_POST);
            mark(world, x, y, post);
            mark(world, x + 1, y, post);
        }
        phase -= 1;
        if phase == 0 {
            drawing = !drawing;
            phase = if drawing {
                rng.range(30, 80)
            } else {
                rng.range(12, 26)
            };
        }
    });
}

/// Bresenham over `(x, y, step)` from `a` to `b` inclusive.
fn walk_line(a: (i32, i32), b: (i32, i32), mut visit: impl FnMut(i32, i32, usize)) {
    let (mut x, mut y) = a;
    let (dx, dy) = ((b.0 - a.0).abs(), (b.1 - a.1).abs());
    let (sx, sy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
    let mut err = dx - dy;
    let mut step = 0usize;
    loop {
        visit(x, y, step);
        if (x, y) == b {
            break;
        }
        let e2 = 2 * err;
        if e2 > -dy {
            err -= dy;
            x += sx;
        }
        if e2 < dx {
            err += dx;
            y += sy;
        }
        step += 1;
    }
}

/// Fill every diggable room a tank cannot reach from the main tank region,
/// including rooms a fence seals against a tank but not against a shot.
pub fn fill_pockets(world: &mut World) {
    let (label, sizes) = tank_regions(world);
    let main = largest_tank_region(&sizes);
    if main < 0 {
        return;
    }
    let (w, h) = (world.w as usize, world.h as usize);
    let centres: Vec<bool> = label.iter().map(|&id| id == main).collect();
    let rows = spread(&centres, h, w, w, 1);
    let reach = spread(&rows, w, h, 1, w);
    for (cell, &reached) in reach.iter().enumerate() {
        let (x, y) = (cell as i32 % world.w, cell as i32 / world.w);
        if !reached && !world.get(x, y).is_solid() {
            world.set(x, y, Terrain::Rock);
        }
    }
}

/// `mask` with every cell within `TANK_HALF` of a set cell along each of `lines`
/// lines of `len` cells set too.
fn spread(mask: &[bool], lines: usize, len: usize, line_step: usize, step: usize) -> Vec<bool> {
    let reach = TANK_HALF as usize;
    let mut out = mask.to_vec();
    for line in 0..lines {
        for backward in [false, true] {
            let mut since = usize::MAX;
            for i in 0..len {
                let k = line * line_step + (if backward { len - 1 - i } else { i }) * step;
                since = if mask[k] { 0 } else { since.saturating_add(1) };
                out[k] |= since <= reach;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clear_window(world: &World, x: i32, y: i32) -> bool {
        (x..x + 5).all(|cx| (y..y + 5).all(|cy| world.get(cx, cy) != Terrain::Rock))
    }

    #[test]
    fn a_vertical_fence_stops_a_five_wide_tank_but_not_a_shot() {
        let mut world = World::new(60, 60, Terrain::DirtLight);
        for y in 0..world.h {
            post_v(&mut world, 20, y);
        }
        let cols = [20, 21];
        let blocked =
            |y: i32| (y..y + 5).all(|r| cols.iter().all(|&c| world.get(c, r) != Terrain::Rock));
        assert!(
            !(0..world.h - 4).any(blocked),
            "a five-wide tank slips through"
        );
        let lanes = (0..world.h)
            .filter(|&y| cols.iter().all(|&c| world.get(c, y) != Terrain::Rock))
            .count();
        assert!(lanes * 3 > world.h as usize, "too few shot lanes: {lanes}");
    }

    #[test]
    fn a_room_a_tank_cannot_leave_is_filled_though_a_shot_could() {
        let mut world = World::new(60, 60, Terrain::DirtLight);
        for y in 0..world.h {
            post_v(&mut world, 15, y);
        }
        fill_pockets(&mut world);
        assert!(world.get(5, 30).is_solid(), "the walled-off room is open");
        assert!(!world.get(40, 30).is_solid(), "the main area was filled");
    }

    #[test]
    fn a_horizontal_fence_stops_a_five_wide_tank_but_not_a_shot() {
        let mut world = World::new(60, 60, Terrain::DirtLight);
        for x in 0..world.w {
            post_h(&mut world, x, 20);
        }
        let rows = [20, 21];
        let blocked =
            |x: i32| (x..x + 5).all(|c| rows.iter().all(|&r| world.get(c, r) != Terrain::Rock));
        assert!(
            !(0..world.w - 4).any(blocked),
            "a five-wide tank slips through"
        );
    }

    #[test]
    fn an_angled_fence_leaves_no_five_wide_window_open_on_it() {
        let mut world = World::new(160, 160, Terrain::DirtLight);
        walk_line((10, 20), (150, 140), |x, y, step| {
            let post = step.is_multiple_of(ANGLED_POST);
            mark(&mut world, x, y, post);
            mark(&mut world, x + 1, y, post);
        });
        walk_line((10, 20), (150, 140), |x, y, _| {
            assert!(
                !clear_window(&world, x - 2, y - 2),
                "an open five-wide window on the angled fence at {x},{y}"
            );
        });
    }
}
