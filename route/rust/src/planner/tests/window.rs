use crate::*;

use super::support::*;

/// A blocked cell on the window path forces a detour.
#[test]
fn window_costs_goes_round_a_blocked_cell() {
    let mut p = Planner::new(open_dump());
    let plain = p.window((20, 50), 0, &straight(), 30).unwrap();
    let at = plain.path[plain.path.len() / 2];
    assert!(has(&plain.path, at));

    let detour = p
        .window_costs((20, 50), 0, &straight(), 30, &[(at, CellCost::Blocked)])
        .unwrap();
    assert!(!has(&detour.path, at), "blocked cell used");
    assert_eq!(detour.path.first().copied(), Some((20, 50)));
    assert_eq!(detour.path.last().copied(), plain.path.last().copied());
    assert!(detour.turns >= plain.turns, "detour should not be shorter");
}

/// Extra costs are avoided when possible but crossed when every cell pays.
#[test]
fn window_costs_prefers_a_cheap_detour_but_crosses_when_forced() {
    let mut p = Planner::new(open_dump());
    let band: Vec<((i32, i32), CellCost)> = (40..=60)
        .map(|y| ((35, y), CellCost::Extra(1 << 24)))
        .collect();
    let safe = p.window_costs((20, 50), 0, &straight(), 30, &band).unwrap();
    assert!(
        band.iter().all(|&(c, _)| !has(&safe.path, c)),
        "costly cell used while a safe detour exists"
    );

    let mut flooded: Vec<((i32, i32), CellCost)> = Vec::new();
    for y in 20..80 {
        for x in 20..51 {
            flooded.push(((x, y), CellCost::Extra(1 << 24)));
        }
    }
    let forced = p
        .window_costs((20, 50), 0, &straight(), 30, &flooded)
        .unwrap();
    assert!(
        flooded.iter().any(|&(c, _)| has(&forced.path, c)),
        "a costly path should still be returned when every cell costs"
    );
}

/// A costly band makes the window stop at the last route cell before it.
#[test]
fn window_stops_before_a_costly_band() {
    let mut p = Planner::new(open_dump());
    let band: Vec<((i32, i32), CellCost)> = (20..=80)
        .map(|y| ((35, y), CellCost::Extra(1 << 24)))
        .collect();
    let window = p.window_costs((20, 50), 0, &straight(), 30, &band).unwrap();
    assert_eq!(window.path.last().copied(), Some((34, 50)));
    assert!(
        band.iter().all(|&(c, _)| !has(&window.path, c)),
        "window crossed a costly band with a clean route cell before it"
    );
}

/// No window is returned without a global path or without a legal first step.
#[test]
fn window_costs_returns_none_for_an_empty_or_fully_blocked_window() {
    let mut p = Planner::new(open_dump());
    assert!(p.window_costs((20, 50), 0, &[], 30, &[]).is_none());

    let ring: Vec<((i32, i32), CellCost)> = DIRS
        .iter()
        .map(|&(dx, dy)| ((20 + dx, 50 + dy), CellCost::Blocked))
        .collect();
    assert!(
        p.window_costs((20, 50), 0, &straight(), 30, &ring)
            .is_none(),
        "a window with no first step must not return a path"
    );
}

/// The window never jumps to a non-adjacent global cell.
#[test]
fn window_rejects_a_non_adjacent_first_step() {
    let mut p = Planner::new(open_dump());
    let costs = [((25, 50), CellCost::Extra(1 << 24))];
    let window = p
        .window_costs((20, 50), 0, &[(20, 50), (25, 50)], 30, &costs)
        .unwrap();
    assert!(
        window.path.windows(2).all(|pair| {
            (pair[1].0 - pair[0].0).abs() <= 1 && (pair[1].1 - pair[0].1).abs() <= 1
        }),
        "window jumped between non-adjacent cells: {:?}",
        window.path
    );
}

/// Cost buffers are cleared between plans so stale costs do not leak.
#[test]
fn window_reuses_its_cost_buffers_between_plans() {
    let mut p = Planner::new(open_dump());
    let goal = (50, 50);
    let plain = p.window_costs((20, 50), 0, &straight(), 30, &[]).unwrap();
    assert!(has(&plain.path, goal));

    let blocked = p
        .window_costs((20, 50), 0, &straight(), 30, &[(goal, CellCost::Blocked)])
        .unwrap();
    assert!(!has(&blocked.path, goal), "a stale blocked cell was reused");

    let extra = p
        .window_costs(
            (20, 50),
            0,
            &straight(),
            30,
            &[(goal, CellCost::Extra(1 << 24))],
        )
        .unwrap();
    assert_ne!(
        extra.path.last().copied(),
        Some(goal),
        "the window paid to reach a goal with a cheaper route cell before it"
    );

    p.window_costs((20, 50), 0, &straight(), 5, &[(goal, CellCost::Blocked)]);
    let again = p.window_costs((20, 50), 0, &straight(), 30, &[]).unwrap();
    assert_eq!(again.path, plain.path);
    assert_eq!((again.turns, again.energy), (plain.turns, plain.energy));
}

/// A diagonal route still reaches the far end of the window.
#[test]
fn window_reaches_the_far_cell_on_a_diagonal_route() {
    let mut p = Planner::new(open_dump());
    let long: Vec<(i32, i32)> = (20..=80).map(|i| (i, i)).collect();
    let window = p.window((20, 20), 0, &long, 96).expect("diagonal window");
    assert_eq!(window.path.last().copied(), Some((80, 80)));
}

/// A huge finite extra cost is not treated as cheap by overflow.
#[test]
fn window_avoids_a_cell_with_a_max_extra_cost() {
    let mut p = Planner::new(open_dump());
    let blocked = (30, 50);
    let window = p
        .window_to_costs(
            (20, 50),
            0,
            (40, 50),
            30,
            &[(blocked, CellCost::Extra(u32::MAX))],
        )
        .expect("window around the max extra");
    assert!(!has(&window.path, blocked));
}

/// A route cell outside the map is ignored instead of indexing the tables.
#[test]
fn window_ignores_route_cells_outside_the_map() {
    let mut p = Planner::new(open_dump());
    assert!(p
        .window((20, 50), 0, &[(20, 50), (20, 103), (20, 104)], 30)
        .is_none());
}

/// A global path behind the tank does not hide the live suffix.
#[test]
fn window_ignores_a_stale_route_prefix() {
    let mut p = Planner::new(open_dump());
    let long: Vec<(i32, i32)> = (4..=9).chain(20..=24).map(|x| (x, 50)).collect();
    let window = p
        .window((20, 50), 0, &long, 10)
        .expect("stale prefix hid the live suffix");
    assert_eq!(window.path.last().copied(), Some((24, 50)));
    assert!(
        window.path[1].0 >= 20,
        "window stepped back: {:?}",
        window.path
    );
}

/// Windows keep advancing past a stale prefix until the end.
#[test]
fn window_makes_progress_past_a_stale_prefix() {
    let mut p = Planner::new(open_dump());
    let long: Vec<(i32, i32)> = (4..=40).map(|x| (x, 50)).collect();
    let mut pos = (20, 50);
    let mut steps = 0;
    while pos != (40, 50) {
        let window = p.window(pos, 0, &long, 10).unwrap();
        let next = *window.path.last().unwrap();
        assert!(
            next.0 >= pos.0,
            "window stepped back from {pos:?} to {next:?}"
        );
        assert_ne!(next, pos, "window made no progress at {pos:?}");
        pos = next;
        steps += 1;
        assert!(steps < 60, "window did not reach the end");
    }
}

/// An explicit goal is planned to, and is rejected when it is the start or
/// outside the window.
#[test]
fn window_to_costs_needs_a_reachable_goal_inside_the_window() {
    let mut p = Planner::new(open_dump());
    let costs = [((30, 50), CellCost::Extra(1 << 24))];

    let window = p
        .window_to_costs((20, 50), 0, (40, 50), 30, &costs)
        .expect("explicit goal");
    assert_eq!(window.path.first().copied(), Some((20, 50)));
    assert_eq!(window.path.last().copied(), Some((40, 50)));

    assert!(
        p.window_to_costs((20, 50), 0, (20, 50), 30, &[]).is_none(),
        "a window to the start must not be returned"
    );
    assert!(
        p.window_to_costs((20, 50), 0, (60, 50), 30, &[]).is_none(),
        "a goal outside the window must not be returned"
    );
    assert!(
        p.window_to_costs((20, 50), 0, (40, 50), 30, &[((40, 50), CellCost::Blocked)],)
            .is_none(),
        "a blocked goal must not be returned"
    );
}
