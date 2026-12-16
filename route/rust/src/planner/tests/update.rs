use std::sync::Arc;

use crate::*;

use super::support::*;

/// `update_terrain_dig_keep_blocks` clears dirt while reusing the exact cached rows.
#[test]
fn keep_blocks_update_keeps_cached_block_rows() {
    let dump = dump();
    let mut p = Planner::new(dump.clone());
    let route = p.route(dump.start, dump.goal, 0).unwrap();
    let band: Vec<(i32, i32)> = route
        .path
        .iter()
        .copied()
        .filter(|&(x, _)| (70..80).contains(&x))
        .collect();
    assert!(!band.is_empty(), "route does not dig through the band");
    let before: Vec<_> = p.blocks.rows.iter().map(|(&k, v)| (k, v.clone())).collect();
    assert!(!before.is_empty());

    p.update_terrain_dig_keep_blocks(&band).unwrap();
    assert_eq!(
        p.tiles()[band[0].1 as usize * p.width() + band[0].0 as usize],
        0
    );
    for (key, row) in before {
        let kept = p
            .blocks
            .rows
            .get(&key)
            .expect("keep_blocks dropped block rows");
        assert!(Arc::ptr_eq(kept, &row), "keep_blocks rebuilt block data");
    }

    let after = p.route(dump.start, dump.goal, 0).unwrap();
    assert!(p.route_valid(&after.path));
}

/// A route builds only expanded block rows and a repeat route reuses them.
#[test]
fn route_builds_only_the_rows_it_uses_and_reuses_them() {
    let dump = dump2();
    let mut p = Planner::new(dump.clone());
    p.route(dump.start, dump.goal, 0).unwrap();
    assert!(!p.blocks.rows.is_empty(), "route built no block rows");
    assert!(
        p.blocks.rows.len() < p.portal_count(),
        "route built a row per portal"
    );
    assert!(p.last_block_us() > 0, "cold route reported no block time");

    let rows: Vec<_> = p.blocks.rows.iter().map(|(&k, v)| (k, v.clone())).collect();
    p.route(dump.start, dump.goal, 0).unwrap();
    assert_eq!(p.last_block_us(), 0, "warm route rebuilt block rows");
    for (key, row) in rows {
        assert!(
            Arc::ptr_eq(&p.blocks.rows[&key], &row),
            "second identical route rebuilt a row"
        );
    }
}

/// Stone on the route invalidates it and the replan matches a fresh planner.
#[test]
fn stone_on_route_matches_fresh() {
    for dump in [dump(), dump2()] {
        for price in [0, 1000] {
            let mut p = Planner::new(dump.clone());
            let path = p.route(dump.start, dump.goal, price).unwrap().path;
            let at = path[path.len() / 2];
            p.update_terrain_stone(&[at]).unwrap();
            assert!(!p.route_valid(&path));
            let after = p.route(dump.start, dump.goal, price);
            if let Some(route) = &after {
                assert!(p.route_valid(&route.path));
            }
            let fresh = fresh_cost(
                Dump {
                    tiles: p.tiles().to_vec(),
                    ..dump.clone()
                },
                price,
            );
            assert_eq!(
                after.map(|r| (r.turns, r.energy)),
                fresh,
                "map {}x{} price {price} stone {at:?}",
                dump.w,
                dump.h
            );
        }
    }
}

/// Stone away from the route leaves its cost unchanged.
#[test]
fn stone_off_route_keeps_cost() {
    for dump in [dump(), dump2()] {
        for price in [0, 1000] {
            let mut p = Planner::new(dump.clone());
            let route = p.route(dump.start, dump.goal, price).unwrap();
            let at = far_cell(&p, &route.path);
            p.update_terrain_stone(&[at]).unwrap();
            assert!(p.route_valid(&route.path));
            let again = p.route(dump.start, dump.goal, price).unwrap();
            assert!(p.route_valid(&again.path));
            assert_eq!(
                (again.turns, again.energy),
                (route.turns, route.energy),
                "price {price} stone {at:?}"
            );
        }
    }
}

/// Stone on a portal rebuilds the topology and matches a fresh planner.
#[test]
fn stone_on_portal_matches_fresh() {
    let dump = dump2();
    let mut p = Planner::new(dump.clone());
    let at = p
        .blocks
        .portals
        .iter()
        .map(|po| (po.x as i32, po.y as i32))
        .find(|&(x, y)| x > 80 && y > 70)
        .unwrap();
    let before = p.portal_count();
    p.update_terrain_stone(&[at]).unwrap();
    assert!(p.portal_count() < before);
    let price = 1000;
    let after = p.route(dump.start, dump.goal, price);
    if let Some(route) = &after {
        assert!(p.route_valid(&route.path));
    }
    let fresh = fresh_cost(
        Dump {
            tiles: p.tiles().to_vec(),
            ..dump
        },
        price,
    );
    assert_eq!(after.map(|r| (r.turns, r.energy)), fresh);
}

/// Stone on the start or goal returns a result without panicking.
#[test]
fn stone_on_start_or_goal_does_not_panic() {
    let dump = dump();
    for at in [dump.start, dump.goal] {
        let mut p = Planner::new(dump.clone());
        p.update_terrain_stone(&[at]).unwrap();
        if let Some(route) = p.route(dump.start, dump.goal, 0) {
            assert_eq!(p.route_valid(&route.path), at == dump.start);
        }
        let fresh = fresh_cost(
            Dump {
                tiles: p.tiles().to_vec(),
                ..dump.clone()
            },
            0,
        );
        assert_eq!(
            p.route(dump.start, dump.goal, 0)
                .map(|r| (r.turns, r.energy)),
            fresh
        );
    }
}

/// `update_terrain_stone` rejects out-of-bounds, solid, lava and border cells.
#[test]
fn stone_rejects_bad_cells() {
    let mut p = Planner::new(dump2());
    assert!(p.update_terrain_stone(&[(-1, 5)]).is_err());
    assert!(p.update_terrain_stone(&[(p.width() as i32, 5)]).is_err());
    assert!(p.update_terrain_stone(&[(2, 20)]).is_err());
    assert!(p.update_terrain_stone(&[(10, 60)]).is_err());
    assert!(p.update_terrain_stone(&[(6, 100)]).is_err());
}
