use crate::*;

use super::support::*;

/// Two equal-length paths with the same edges cost the same, however they turn.
#[test]
fn turning_is_free() {
    let p = Planner::new(turn_dump());
    let straight: Vec<(i32, i32)> = (20..=30).map(|x| (x, 20)).collect();
    let zigzag = [
        (20, 20),
        (21, 20),
        (22, 21),
        (23, 20),
        (24, 21),
        (25, 20),
        (26, 21),
        (27, 20),
        (28, 21),
        (29, 20),
        (30, 20),
    ];
    assert_eq!(zigzag.len(), straight.len());
    assert_eq!(
        p.path_cost(&straight, 1),
        p.path_cost(&zigzag, 1),
        "a turn added time or energy"
    );
}

/// A route with free turns still has the cost of its path.
#[test]
fn zigzag_route_cost_is_exact() {
    let mut p = Planner::new(turn_dump());
    let route = p.route((20, 20), (30, 20), 1).unwrap();
    assert!(p.route_valid(&route.path));
    assert_eq!(p.path_cost(&route.path, 1), (route.turns, route.energy));
}

/// Routes and windows report exactly the cost of their path.
#[test]
fn route_and_window_costs_are_exact() {
    let dump = dump2();
    let mut p = Planner::new(dump.clone());
    let route = p.route(dump.start, dump.goal, 1000).expect("route");
    assert!(p.route_valid(&route.path));
    assert_eq!(p.path_cost(&route.path, 1000), (route.turns, route.energy));
    let (ticks, energy) = p.path_cost_raw(&route.path, 1000);
    assert_eq!(
        route.turns,
        ticks.div_ceil(crate::constants::TICKS_PER_TURN)
    );
    assert_eq!(route.energy, energy * 1000 / crate::constants::ENERGY_MAX);
    assert!(route.energy <= 1000);
    let mid = route.path.len() / 2;
    let window = p
        .window(route.path[mid], 1000, &route.path[mid..], 96)
        .expect("window");
    assert!(p.route_valid(&window.path));
    assert_eq!(
        p.path_cost(&window.path, 1000),
        (window.turns, window.energy)
    );
}

/// A turn adds no time or energy, whether the source cell is wide or narrow.
#[test]
fn turns_are_free_on_clear_and_narrow_cells() {
    let (w, h) = (40, 30);
    let mut tiles = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if x < 3 || y < 3 || x >= w - 3 || y >= h - 3 {
                tiles[y * w + x] = 3;
            }
        }
    }
    tiles[23 * w + 8] = 3;
    tiles[21 * w + 27] = 3;
    let p = Planner::new(Dump {
        w,
        h,
        start: (20, 20),
        goal: (20, 20),
        tiles,
        shapes: line_shapes(),
    });
    let at = |x: i32, y: i32| (y as usize + PAD) * p.pw + x as usize + PAD;
    let edge = |dir: usize, cell: (i32, i32)| p.edge(dir, at(cell.0, cell.1), 1);

    let (src, mid, dst, prev, d) = ((11, 21), (11, 20), (12, 20), 0, 2);
    assert!(p.edge_passable(prev, at(mid.0, mid.1)) && p.edge_passable(d, at(dst.0, dst.1)));
    assert_eq!(p.clear[at(mid.0, mid.1)], 0);
    assert_ne!(p.clear[at(dst.0, dst.1)], 0);
    let (t1, e1) = edge(prev, mid);
    let (t2, e2) = edge(d, dst);
    assert_eq!(p.path_cost_raw(&[src, mid, dst], 1), (t1 + t2, e1 + e2));

    let (src, mid, dst, prev, d) = ((23, 21), (23, 20), (24, 20), 0, 2);
    assert!(p.edge_passable(prev, at(mid.0, mid.1)) && p.edge_passable(d, at(dst.0, dst.1)));
    assert_ne!(p.clear[at(mid.0, mid.1)], 0);
    assert_eq!(p.clear[at(dst.0, dst.1)], 0);
    let (t1, e1) = edge(prev, mid);
    let (t2, e2) = edge(d, dst);
    assert_eq!(p.path_cost_raw(&[src, mid, dst], 1), (t1 + t2, e1 + e2));
}

/// A price whose edges exceed the cost sentinel returns no route instead of
/// panicking.
#[test]
fn a_large_price_does_not_panic() {
    let mut p = Planner::new(dump());
    let _ = p.route((20, 20), (140, 100), 10_000_000);
}

/// Switching prices keeps routes valid and evicts the oldest price level.
#[test]
fn price_switch_keeps_routes_valid() {
    let mut p = Planner::new(dump());
    let urgent = p.route((20, 20), (140, 100), 0).unwrap();
    let free = p.route((20, 20), (140, 100), 1000).unwrap();
    let again = p.route((20, 20), (140, 100), 0).unwrap();
    check(&p, &urgent, 0);
    check(&p, &free, 1000);
    check(&p, &again, 0);
    assert_eq!((urgent.turns, urgent.energy), (again.turns, again.energy));
    assert!(urgent.turns <= free.turns);
    assert!(urgent.energy >= free.energy);
    assert!(p.blocks.price_age.len() <= DEFAULT_MAX_PRICES);
    assert!(p.blocks.price_age.contains(&0) && p.blocks.price_age.contains(&1000));
    for &(price, _, _) in p.blocks.rows.keys() {
        assert!(p.blocks.price_age.contains(&price));
    }

    p.set_max_prices(1);
    assert_eq!(p.max_prices(), 1);
    assert_eq!(p.blocks.price_age, vec![0]);
    assert!(p.blocks.rows.keys().all(|&(price, _, _)| price == 0));
    let one = p.route((20, 20), (140, 100), 1000).unwrap();
    check(&p, &one, 1000);
    assert_eq!(p.blocks.price_age, vec![1000]);
}

/// Cells off the map give no route and no panic.
#[test]
fn cells_off_the_map_have_no_route() {
    let mut p = Planner::new(dump());
    let (w, h) = (p.width() as i32, p.height() as i32);
    let inside = (20, 20);
    let path = [inside, (21, 20)];
    let mut field = p.home_field(inside, 0);
    for off in [(-1, 20), (20, -1), (w, 20), (20, h), (w + 500, h + 500)] {
        assert!(p.route(off, inside, 0).is_none(), "{off:?} as start");
        assert!(p.route(inside, off, 0).is_none(), "{off:?} as goal");
        assert!(p.window(off, 0, &path, 96).is_none(), "{off:?} as window");
        assert!(p.window_to_costs(off, 0, inside, 96, &[]).is_none());
        assert!(field.path(&mut p, off).is_none(), "{off:?} as home start");
    }
}
