use crate::*;

use super::support::*;

/// Window replans follow the tick cadence and `advance` moves both cursors.
#[test]
fn follow_replans_on_cadence_and_advances() {
    let mut p = Planner::new(open_dump());
    let mut f = Follow::new(30, 4);
    f.set_long(straight());
    assert!(f.window_due(0));
    f.replan_window(&mut p, 0, (20, 50), 0, &[]);
    assert!(!f.window_due(3));
    assert!(f.window_due(4));
    let next = f.window()[1];
    assert_eq!(f.path()[0], (20, 50));
    f.advance((20, 50));
    assert_eq!(f.window()[0], (20, 50));
    f.advance(next);
    assert_eq!(f.window()[0], next);
    assert_eq!(f.path()[0], next);
}

/// Stepping off the held window leaves no path to follow rather than stepping
/// back along a stale long route.
#[test]
fn follow_does_not_step_back_to_a_stale_long_route() {
    let mut f = Follow::new(96, 4);
    f.set_long(vec![(0, 0), (1, 0), (2, 0), (3, 0), (4, 0)]);
    f.hold_window(vec![(2, 0), (3, 0), (4, 0)]);
    f.advance((2, 0));
    assert_eq!(f.long()[0], (2, 0));
    assert_eq!(f.path()[0], (2, 0));

    f.advance((2, 1));
    assert!(
        f.path().is_empty(),
        "a stale long route still offered a step"
    );
    assert_eq!(f.long().last(), Some(&(4, 0)));
}

/// `set_window` replaces the window without disabling future replans.
#[test]
fn follow_set_window_keeps_the_replan_cadence() {
    let mut p = Planner::new(open_dump());
    let mut f = Follow::new(30, 4);
    f.set_long(straight());
    f.set_window(vec![(20, 50)]);
    f.replan_window(&mut p, 0, (20, 50), 0, &[]);
    assert!(f.window().len() > 1, "set_window froze the replan schedule");
}

/// A held window ignores replans until `set_long` resets it.
#[test]
fn follow_hold_window_survives_a_replan_until_reset() {
    let mut p = Planner::new(open_dump());
    let mut f = Follow::new(30, 4);
    f.set_long(straight());
    f.hold_window(vec![(20, 50), (21, 50)]);
    f.replan_window(&mut p, 100_000, (20, 50), 0, &[]);
    assert_eq!(f.window(), &[(20, 50), (21, 50)]);
    f.set_long(straight());
    assert!(f.window_due(0));
}

/// Without a long route the follower produces no window and no step.
#[test]
fn follow_without_a_long_route_has_no_window_or_step() {
    let mut p = Planner::new(open_dump());
    let mut f = Follow::new(30, 4);
    f.replan_window(&mut p, 0, (20, 50), 0, &[]);
    assert!(f.window().is_empty());
    assert!(f.path().is_empty());
}

/// All route cells blocked: no window, but the long route still has a step when
/// the tank stands on its first cell.
#[test]
fn follow_with_every_route_cell_blocked_has_no_window() {
    let mut p = Planner::new(open_dump());
    let mut f = Follow::new(30, 4);
    f.set_long(straight());
    let blocked: Vec<((i32, i32), CellCost)> = straight()
        .into_iter()
        .map(|cell| (cell, CellCost::Blocked))
        .collect();
    f.replan_window(&mut p, 0, (20, 50), 0, &blocked);
    assert!(f.window().is_empty());
    assert_eq!(f.path(), &straight()[..]);
}

/// `advance` follows both cursors and drops the window after leaving it.
#[test]
fn follow_advance_walks_the_remaining_paths() {
    let mut f = Follow::new(96, 4);
    f.set_long(vec![(0, 0), (1, 0), (2, 0), (3, 0), (4, 0)]);
    f.set_window(vec![(1, 0), (2, 0), (3, 0), (4, 0)]);

    f.advance((1, 0));
    assert_eq!(f.long(), &[(1, 0), (2, 0), (3, 0), (4, 0)]);
    assert_eq!(f.window(), &[(1, 0), (2, 0), (3, 0), (4, 0)]);

    f.advance((2, 0));
    assert_eq!(f.long(), &[(2, 0), (3, 0), (4, 0)]);
    assert_eq!(f.window(), &[(2, 0), (3, 0), (4, 0)]);

    f.advance((1, 0));
    assert!(f.window().is_empty(), "a detour should drop the window");
    assert_eq!(f.long(), &[(2, 0), (3, 0), (4, 0)]);
    assert!(f.path().is_empty(), "a stale long route offered a step");

    f.advance((3, 0));
    assert_eq!(f.long(), &[(3, 0), (4, 0)]);
    assert_eq!(f.path(), &[(3, 0), (4, 0)]);
}
