use crate::dump::{lava_of, solid_of};
use crate::*;

/// A 160x120 map with a dirt band between start and goal.
pub(super) fn dump() -> Dump {
    let (w, h) = (160, 120);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                tiles[y * w + x] = 3;
            } else if (70..80).contains(&x) {
                tiles[y * w + x] = 1;
            }
        }
    }
    let shape: Vec<(i32, i32)> = (-3..=3)
        .flat_map(|y| (-3..=3).map(move |x| (x, y)))
        .collect();
    Dump {
        w,
        h,
        start: (20, 20),
        goal: (140, 100),
        tiles,
        shapes: std::array::from_fn(|_| shape.clone()),
    }
}

/// A 120x100 open map with a stone border.
pub(super) fn open_dump() -> Dump {
    let (w, h) = (120, 100);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                tiles[y * w + x] = 3;
            }
        }
    }
    let shape: Vec<(i32, i32)> = (-3..=3)
        .flat_map(|y| (-3..=3).map(move |x| (x, y)))
        .collect();
    Dump {
        w,
        h,
        start: (20, 50),
        goal: (100, 50),
        tiles,
        shapes: std::array::from_fn(|_| shape.clone()),
    }
}

/// The straight row-50 path used by the window tests.
pub(super) fn straight() -> Vec<(i32, i32)> {
    (20..=100).map(|x| (x, 50)).collect()
}

/// Whether `path` contains `cell`.
pub(super) fn has(path: &[(i32, i32)], cell: (i32, i32)) -> bool {
    path.contains(&cell)
}

/// Asserts a route's cost, endpoints and adjacent steps.
pub(super) fn check(p: &Planner, r: &Route, price: u64) {
    let (turns, energy) = p.path_cost(&r.path, price);
    assert_eq!((turns, energy), (r.turns, r.energy));
    assert_eq!(r.path.first().copied(), Some((20, 20)));
    assert_eq!(r.path.last().copied(), Some((140, 100)));
    for pair in r.path.windows(2) {
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        assert!(dx.abs() <= 1 && dy.abs() <= 1 && (dx, dy) != (0, 0));
    }
}

/// A 160x120 map with a wall, two dirt bands and one lava cell.
pub(super) fn dump2() -> Dump {
    let (w, h) = (160, 120);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let border = x < 3 || y < 3 || x >= w - 3 || y >= h - 3;
            let wall = (58..63).contains(&y) && !(90..120).contains(&x);
            if border || wall {
                tiles[y * w + x] = 3;
            } else if (30..36).contains(&x) || (120..126).contains(&x) {
                tiles[y * w + x] = 1;
            } else if x == 6 && y == 100 {
                tiles[y * w + x] = 9;
            }
        }
    }
    let shape: Vec<(i32, i32)> = (-3..=3)
        .flat_map(|y| (-3..=3).map(move |x| (x, y)))
        .collect();
    Dump {
        w,
        h,
        start: (20, 20),
        goal: (140, 100),
        tiles,
        shapes: std::array::from_fn(|_| shape.clone()),
    }
}

/// One-cell-wide line shapes in each direction.
pub(super) fn line_shapes() -> [Vec<(i32, i32)>; 8] {
    std::array::from_fn(|d| {
        let (dx, dy) = DIRS[d];
        (-3..=3).map(|k| (dx * k, dy * k)).collect()
    })
}

/// An 80x40 open map for turn-cost tests.
pub(super) fn turn_dump() -> Dump {
    let (w, h) = (80, 40);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                tiles[y * w + x] = 3;
            }
        }
    }
    Dump {
        w,
        h,
        start: (20, 20),
        goal: (30, 20),
        tiles,
        shapes: std::array::from_fn(|_| {
            (-3..=3)
                .flat_map(|y| (-3..=3).map(move |x| (x, y)))
                .collect()
        }),
    }
}

/// Ticks and energy of a fresh planner's route, or `None`.
pub(super) fn fresh_cost(dump: Dump, price: u64) -> Option<(u64, u64)> {
    let (start, goal) = (dump.start, dump.goal);
    Planner::new(dump)
        .route(start, goal, price)
        .map(|r| (r.turns, r.energy))
}

/// First free, non-lava cell more than three cells away from `path`.
pub(super) fn far_cell(p: &Planner, path: &[(i32, i32)]) -> (i32, i32) {
    for y in 0..p.height() as i32 {
        for x in 0..p.width() as i32 {
            let near = path
                .iter()
                .any(|&(px, py)| (px - x).abs() <= 3 && (py - y).abs() <= 3);
            let code = p.tiles()[y as usize * p.width() + x as usize];
            if !near && !solid_of(code) && !lava_of(code) {
                return (x, y);
            }
        }
    }
    panic!("no free cell");
}

/// A full 7x7 shape with the rear cell removed for direction `d`.
pub(super) fn turned_shape(d: usize) -> Vec<(i32, i32)> {
    let (dx, dy) = DIRS[d];
    (-3..=3)
        .flat_map(|y| (-3..=3).map(move |x| (x, y)))
        .filter(|&(x, y)| (x, y) != (-3 * dx, -3 * dy))
        .collect()
}

/// A 160x128 map with a wall gap and dirt pockets for home-field tests.
pub(super) fn home_dump() -> Dump {
    let (w, h) = (160, 128);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let border = x < 3 || y < 3 || x >= w - 3 || y >= h - 3;
            let wall = (76..=80).contains(&x) && !(51..=77).contains(&y);
            let dirt = ((20..=26).contains(&x) && (30..=40).contains(&y))
                || ((134..=140).contains(&x) && (88..=98).contains(&y));
            if border || wall {
                tiles[y * w + x] = 3;
            } else if dirt {
                tiles[y * w + x] = 1;
            }
        }
    }
    Dump {
        w,
        h,
        start: (80, 60),
        goal: (120, 60),
        tiles,
        shapes: std::array::from_fn(turned_shape),
    }
}
