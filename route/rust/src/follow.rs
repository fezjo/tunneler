use crate::planner::{CellCost, Planner};

/// A long route plus an exact local window. The caller supplies the long route
/// and any dynamic cell costs, so this is the reusable search template; the
/// bot's policy stays outside it.
#[derive(Clone)]
pub struct Follow {
    long: Vec<(i32, i32)>,
    long_at: usize,
    window: Vec<(i32, i32)>,
    window_at: usize,
    window_due_at: u64,
    pos: (i32, i32),
    radius: i32,
    min_goal_distance: i32,
    ticks: u64,
}

impl Follow {
    /// Creates an empty follower with a window radius and a replan cadence in
    /// caller tick units.
    pub fn new(radius: i32, ticks: u64) -> Self {
        Follow {
            long: Vec::new(),
            long_at: 0,
            window: Vec::new(),
            window_at: 0,
            window_due_at: 0,
            pos: (0, 0),
            radius,
            min_goal_distance: 1,
            ticks,
        }
    }

    /// The minimum distance from the tank for a route cell to be a window goal.
    pub fn set_min_goal_distance(&mut self, distance: i32) {
        self.min_goal_distance = distance.max(0);
    }

    /// The unvisited suffix of the long route.
    pub fn long(&self) -> &[(i32, i32)] {
        &self.long[self.long_at..]
    }

    /// The unvisited suffix of the local window.
    pub fn window(&self) -> &[(i32, i32)] {
        &self.window[self.window_at..]
    }

    /// The path the caller should follow now: the exact window when it has a
    /// step, otherwise the long route while the tank is still on its first
    /// cell. A long route left behind by a detour yields no step, so the caller
    /// does not drive back to its stale head.
    pub fn path(&self) -> &[(i32, i32)] {
        if self.window().len() > 1 {
            self.window()
        } else if self.long().first() == Some(&self.pos) {
            self.long()
        } else {
            &[]
        }
    }

    /// Replaces the long route, resets both cursors and drops the current window.
    pub fn set_long(&mut self, path: Vec<(i32, i32)>) {
        self.pos = path.first().copied().unwrap_or(self.pos);
        self.long = path;
        self.long_at = 0;
        self.window.clear();
        self.window_at = 0;
        self.window_due_at = 0;
    }

    /// Replace the window path without changing the replan cadence.
    pub fn set_window(&mut self, path: Vec<(i32, i32)>) {
        self.window = path;
        self.window_at = 0;
    }

    /// Hold a window path until [`Follow::set_long`] resets the replan cadence.
    /// Harnesses use this to drive a fixed window.
    pub fn hold_window(&mut self, path: Vec<(i32, i32)>) {
        self.window = path;
        self.window_at = 0;
        self.window_due_at = u64::MAX;
    }

    /// Whether the window replan is due at `tick`.
    pub fn window_due(&self, tick: u64) -> bool {
        tick >= self.window_due_at
    }

    /// Keeps the current window and schedules the next cadence check.
    pub fn defer_window(&mut self, tick: u64) {
        self.window_due_at = tick + self.ticks;
    }

    /// Rebuilds the local window toward the best route cell when the cadence is
    /// due.
    pub fn replan_window(
        &mut self,
        planner: &mut Planner,
        tick: u64,
        pos: (i32, i32),
        price: u64,
        costs: &[((i32, i32), CellCost)],
    ) {
        if !self.window_due(tick) {
            return;
        }
        self.defer_window(tick);
        self.window.clear();
        self.window_at = 0;
        if self.long().len() < 2 {
            return;
        }
        let window = {
            let long = self.long();
            planner.window_costs_min(pos, price, long, self.radius, self.min_goal_distance, costs)
        };
        if let Some(window) = window {
            self.window = window.path;
        }
    }

    /// Moves the cursors to `pos`, so `window()[1]` and `long()[1]` are the
    /// next cells. Leaving the window's cells (a detour the step chose) drops
    /// the window; a long route that no longer contains the tank keeps its
    /// cursor but is not used for steering until the next replan.
    pub fn advance(&mut self, pos: (i32, i32)) {
        self.pos = pos;
        if let Some(i) = self.window().iter().position(|&p| p == pos) {
            self.window_at += i;
        } else {
            self.window.clear();
            self.window_at = 0;
        }
        if let Some(i) = self.long().iter().position(|&p| p == pos) {
            self.long_at += i;
        }
    }
}
