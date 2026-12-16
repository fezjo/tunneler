use crate::*;

use super::support::*;

/// The field's cost matches a route to the base and its path ends there.
#[test]
fn home_field_cost_matches_route_and_path_ends_at_the_base() {
    let mut p = Planner::new(home_dump());
    let base = (84, 60);
    let mut field = p.home_field(base, 1000);
    for at in [
        (40, 60),
        (120, 60),
        (60, 20),
        (20, 60),
        (140, 60),
        (60, 108),
    ] {
        let route = p.route(at, base, 1000).expect("route home");
        let cost = field.cost(&mut p, at).expect("field cost");
        assert_eq!(
            cost, route.turns,
            "{at:?}: field {cost} turns, route {} turns",
            route.turns
        );
        let path = field.path(&mut p, at).expect("field path");
        assert_eq!(path.first(), Some(&at));
        assert_eq!(path.last(), Some(&base));
        assert!(p.route_valid(&path), "{at:?}: invalid path {path:?}");
    }
}

/// A same-block query uses a direct cell search without leaving the block.
#[test]
fn home_field_same_block_is_a_direct_search() {
    let mut p = Planner::new(open_dump());
    let base = (60, 50);
    let mut field = p.home_field(base, 1000);
    for at in [(62, 50), (61, 51), (58, 48)] {
        let route = p.route(at, base, 1000).expect("route home");
        let path = field.path(&mut p, at).expect("field path");
        let cost = field.cost(&mut p, at).expect("field cost");
        assert_eq!(path.first(), Some(&at));
        assert_eq!(path.last(), Some(&base));
        assert_eq!(
            path.len(),
            route.path.len(),
            "{at:?}: field path leaves the block: {path:?}"
        );
        assert_eq!(
            cost, route.turns,
            "{at:?}: field {cost} turns, route {} turns",
            route.turns
        );
        assert!(p.route_valid(&path), "{at:?}: invalid path {path:?}");
    }
}

/// Field paths stay legal on a real map with asymmetric dig shapes.
#[test]
fn home_field_path_stays_valid_on_asymmetric_shapes() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/fixtures/human/g280d95c2-r2-t14971.map");
    let mut p = Planner::from_bytes(&std::fs::read(path).unwrap()).unwrap();
    let base = (562, 277);
    let goal = (229, 306);
    let route = p.route(base, goal, 1000).expect("route");
    let mut field = p.home_field(base, 1000);
    let mut samples = Vec::new();
    for y in (16..p.height() as i32 - 16).step_by(128) {
        for x in (16..p.width() as i32 - 16).step_by(256) {
            samples.push((x, y));
        }
    }
    samples.extend([(83, 146), (496, 64)]);
    samples.extend(route.path.iter().copied().step_by(64));
    samples.sort_unstable();
    samples.dedup();
    let mut checked = 0;
    for at in samples {
        let Some(path) = field.path(&mut p, at) else {
            continue;
        };
        assert!(p.route_valid(&path), "{at:?}: invalid path");
        assert_eq!(path.first(), Some(&at), "{at:?}: wrong start");
        assert_eq!(path.last(), Some(&base), "{at:?}: wrong end");
        checked += 1;
    }
    assert!(checked > 15, "only {checked} reachable cells");
}

/// A stone on a portal rebuilds the portals, so an older field must not walk their ids.
#[test]
fn home_field_is_stale_after_a_portal_rebuild() {
    let mut p = Planner::new(open_dump());
    let mut field = p.home_field((60, 50), 1000);
    let at = (100, 50);
    assert!(field.path(&mut p, at).is_some());
    let portal = p.blocks.portals[0];
    p.update_terrain_stone(&[(portal.x as i32, portal.y as i32)])
        .unwrap();
    assert!(field.path(&mut p, at).is_none());
    let mut fresh = p.home_field((60, 50), 1000);
    assert!(fresh.path(&mut p, at).is_some());
}
