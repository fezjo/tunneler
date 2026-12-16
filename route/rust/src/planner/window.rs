use crate::constants::{
    dir_index, normalized_energy, turns, Cost, DIRS, FREE_ENERGY, FREE_TIME, INF, PAD, SCALE,
};
use crate::heap::Heap;

use super::cost::BLOCKED;
use super::{cheb, Planner};

/// A local window route and its exact cost.
pub struct Window {
    /// Cells from the current cell to the chosen route cell, inclusive.
    pub path: Vec<(i32, i32)>,
    /// Whole turns needed for the window, rounded up.
    pub turns: u64,
    /// Normalized energy cost on the protocol's `0..1000` scale.
    pub energy: u64,
    /// Cells expanded by the search.
    pub expanded: usize,
}

/// A dynamic cost the caller attaches to one cell. The planner only skips
/// [`CellCost::Blocked`] and adds [`CellCost::Extra`]; it has no opinion about
/// why a cell costs more.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CellCost {
    Blocked,
    Extra(Cost),
}

#[derive(Clone)]
pub(super) struct WindowState {
    pub(super) g: Vec<Cost>,
    pub(super) came: Vec<u32>,
    pub(super) stamp: Vec<u32>,
    pub(super) closed: Vec<u32>,
    pub(super) term: Vec<Cost>,
    pub(super) term_stamp: Vec<u32>,
    pub(super) gen: u32,
    pub(super) blocked: Vec<bool>,
    pub(super) extra: Vec<Cost>,
    pub(super) written: Vec<u32>,
    pub(super) heap: Heap,
    pub(super) heap_weight: u64,
}

impl WindowState {
    /// Creates empty reusable buffers for the local search.
    pub(super) fn new() -> WindowState {
        WindowState {
            g: Vec::new(),
            came: Vec::new(),
            stamp: Vec::new(),
            closed: Vec::new(),
            term: Vec::new(),
            term_stamp: Vec::new(),
            gen: 0,
            blocked: Vec::new(),
            extra: Vec::new(),
            written: Vec::new(),
            heap: Heap::new(1),
            heap_weight: 1,
        }
    }
}

/// The rectangular search area and the reusable buffers it covers.
#[derive(Clone, Copy)]
struct Geom {
    x0: usize,
    y0: usize,
    cw: usize,
    ch: usize,
    start: usize,
}

impl Geom {
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        if x < self.x0 as i32
            || y < self.y0 as i32
            || x >= (self.x0 + self.cw) as i32
            || y >= (self.y0 + self.ch) as i32
        {
            return None;
        }
        Some((y as usize - self.y0) * self.cw + (x as usize - self.x0))
    }
}

impl Planner {
    /// Local window toward the long route, choosing the best route cell inside
    /// `radius`.
    pub fn window(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
    ) -> Option<Window> {
        self.window_costs_min(start, price, global_path, radius, 1, &[])
    }

    /// Window search with a heuristic weight; values above one trade optimality for speed.
    pub fn window_weighted(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
        weight: u64,
    ) -> Option<Window> {
        self.window_search(start, price, global_path, radius, weight, 1, &[])
    }

    /// Weighted window search over sparse dynamic cell costs.
    pub fn window_weighted_costs(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
        weight: u64,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Window> {
        self.window_search(start, price, global_path, radius, weight, 1, costs)
    }

    /// [`Planner::window`] over sparse dynamic cell costs. Blocked cells are
    /// impassable and extra costs are added on entry, so a caller can prefer a
    /// detour while still allowing a path when every route pays.
    pub fn window_costs(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Window> {
        self.window_costs_min(start, price, global_path, radius, 1, costs)
    }

    /// [`Planner::window_costs`] with a minimum distance from the tank for a
    /// route cell to be a goal.
    pub fn window_costs_min(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
        min_goal_distance: i32,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Window> {
        self.window_search(
            start,
            price,
            global_path,
            radius,
            1,
            min_goal_distance,
            costs,
        )
    }

    /// Window search to an explicit `goal` over sparse dynamic costs. Returns
    /// `None` when the goal is the start, outside `radius` or unreachable.
    pub fn window_to_costs(
        &mut self,
        start: (i32, i32),
        price: u64,
        goal: (i32, i32),
        radius: i32,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Window> {
        if goal == start {
            return None;
        }
        let geom = self.begin_window(start, radius, costs)?;
        let goal_local = geom.at(goal.0, goal.1)?;
        self.set_term(goal_local, 0);
        self.run_window(geom, start, price, 1, goal)
    }

    #[allow(clippy::too_many_arguments)]
    fn window_search(
        &mut self,
        start: (i32, i32),
        price: u64,
        global_path: &[(i32, i32)],
        radius: i32,
        weight: u64,
        min_goal_distance: i32,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Window> {
        let (&final_goal, _) = global_path.split_last()?;
        let geom = self.begin_window(start, radius, costs)?;
        let costs = Self::edge_costs(price);
        let n = global_path.len();
        let mut suffix: Vec<Cost> = vec![INF; n];
        suffix[n - 1] = 0;
        for i in (0..n - 1).rev() {
            let (ax, ay) = global_path[i];
            let (bx, by) = global_path[i + 1];
            if ax < 0
                || ay < 0
                || bx < 0
                || by < 0
                || ax >= self.w as i32
                || ay >= self.h as i32
                || bx >= self.w as i32
                || by >= self.h as i32
            {
                suffix[i] = INF;
                continue;
            }
            let Some(d) = dir_index(bx - ax, by - ay) else {
                suffix[i] = suffix[i + 1];
                continue;
            };
            let ni = (by as usize + PAD) * self.pw + bx as usize + PAD;
            suffix[i] = suffix[i + 1].saturating_add(self.edge_cost(d, ni, &costs));
        }

        let min = min_goal_distance.max(0) as u64;
        let mut start_index = 0;
        let mut nearest = i32::MAX;
        for (i, &cell) in global_path.iter().enumerate() {
            let distance = cheb(start.0, start.1, cell.0, cell.1) as i32;
            if distance <= nearest {
                nearest = distance;
                start_index = i;
            }
        }
        let mut goals = 0;
        for (i, &cell) in global_path.iter().enumerate().skip(start_index) {
            if suffix[i] >= INF || cheb(start.0, start.1, cell.0, cell.1) < min {
                continue;
            }
            let Some(local) = geom.at(cell.0, cell.1) else {
                continue;
            };
            self.set_term(local, suffix[i]);
            goals += 1;
        }
        if goals == 0 {
            let local = geom.at(final_goal.0, final_goal.1)?;
            if local == geom.start {
                return None;
            }
            self.set_term(local, 0);
        }

        self.run_window(geom, start, price, weight, final_goal)
    }

    /// Prepares the reusable buffers and applies the caller's sparse costs; `None` when `start` is off the map.
    fn begin_window(
        &mut self,
        start: (i32, i32),
        radius: i32,
        costs: &[((i32, i32), CellCost)],
    ) -> Option<Geom> {
        if !self.in_map(start) {
            return None;
        }
        let radius = radius.max(0);
        let (sx, sy) = start;
        let x0 = (sx - radius).max(0) as usize;
        let y0 = (sy - radius).max(0) as usize;
        let x1 = ((sx + radius + 1).min(self.w as i32)) as usize;
        let y1 = ((sy + radius + 1).min(self.h as i32)) as usize;
        let cw = x1 - x0;
        let ch = y1 - y0;
        let cells = cw * ch;

        if self.win.blocked.len() < cells {
            self.win.blocked.resize(cells, false);
            self.win.extra.resize(cells, 0);
        }
        for &i in &self.win.written {
            self.win.blocked[i as usize] = false;
            self.win.extra[i as usize] = 0;
        }
        self.win.written.clear();
        let geom = Geom {
            x0,
            y0,
            cw,
            ch,
            start: (sy as usize - y0) * cw + (sx as usize - x0),
        };
        for &((x, y), cost) in costs {
            let Some(i) = geom.at(x, y) else {
                continue;
            };
            self.win.written.push(i as u32);
            match cost {
                CellCost::Blocked => self.win.blocked[i] = true,
                CellCost::Extra(cost) => {
                    self.win.extra[i] = self.win.extra[i].saturating_add(cost);
                }
            }
        }

        if self.win.g.len() < cells {
            self.win.g.resize(cells, 0);
            self.win.came.resize(cells, u32::MAX);
            self.win.stamp.resize(cells, 0);
            self.win.closed.resize(cells, 0);
            self.win.term.resize(cells, 0);
            self.win.term_stamp.resize(cells, 0);
        }
        self.win.gen = self.win.gen.wrapping_add(1);
        if self.win.gen == 0 {
            self.win.stamp.fill(0);
            self.win.closed.fill(0);
            self.win.term_stamp.fill(0);
            self.win.gen = 1;
        }
        Some(geom)
    }

    fn set_term(&mut self, local: usize, cost: Cost) {
        if self.win.term_stamp[local] != self.win.gen || cost < self.win.term[local] {
            self.win.term_stamp[local] = self.win.gen;
            self.win.term[local] = cost;
        }
    }

    /// A* over cells. Every cell with a terminal cost is a candidate; the
    /// search minimizes `g + term` and stops once the heap cannot beat it.
    fn run_window(
        &mut self,
        geom: Geom,
        start: (i32, i32),
        price: u64,
        weight: u64,
        final_goal: (i32, i32),
    ) -> Option<Window> {
        if self.win.heap_weight != weight {
            self.win.heap = Heap::new(weight);
            self.win.heap_weight = weight;
        }
        let mut heap = std::mem::take(&mut self.win.heap);
        heap.clear();
        let gen = self.win.gen;
        let start_local = geom.start;
        self.win.stamp[start_local] = gen;
        self.win.came[start_local] = u32::MAX;
        self.win.g[start_local] = 0;

        let min_step = FREE_TIME * SCALE + price * FREE_ENERGY;
        let costs = Self::edge_costs(price);
        let start_h = min_step * cheb(start.0, start.1, final_goal.0, final_goal.1);
        heap.push(weight * start_h, 0, start_local as u32);

        let mut best_total = INF;
        let mut best_term = INF;
        let mut best_state = None;
        let mut expanded = 0usize;
        while let Some((f, state)) = heap.pop() {
            if weight == 1 && f > best_total as u64 {
                break;
            }
            let state = state as usize;
            if self.win.closed[state] == gen {
                continue;
            }
            let cost = self.win.g[state];
            self.win.closed[state] = gen;
            expanded += 1;

            if self.win.term_stamp[state] == gen {
                let term = self.win.term[state];
                let total = cost.saturating_add(term);
                if total < best_total || (total == best_total && term < best_term) {
                    best_total = total;
                    best_term = term;
                    best_state = Some(state);
                }
            }

            let x = geom.x0 + state % geom.cw;
            let y = geom.y0 + state / geom.cw;
            for (dir, &(dx, dy)) in DIRS.iter().enumerate() {
                let nx = x as i32 + dx;
                let ny = y as i32 + dy;
                let Some(at_local) = geom.at(nx, ny) else {
                    continue;
                };
                let ni = (ny as usize + PAD) * self.pw + nx as usize + PAD;
                if self.near_lava[ni] != 0 {
                    continue;
                }
                if self.win.blocked[at_local] {
                    continue;
                }
                if self.clear[ni] == 0 && self.edge[dir][ni] & BLOCKED != 0 {
                    continue;
                }
                let nxt = cost
                    .saturating_add(self.edge_cost(dir, ni, &costs))
                    .saturating_add(self.win.extra[at_local]);
                if self.win.stamp[at_local] != gen || nxt < self.win.g[at_local] {
                    self.win.stamp[at_local] = gen;
                    self.win.g[at_local] = nxt;
                    self.win.came[at_local] = state as u32;
                    let h = min_step * cheb(nx, ny, final_goal.0, final_goal.1);
                    heap.push(nxt as u64 + weight * h, nxt as u64, at_local as u32);
                }
            }
        }
        self.win.heap = heap;
        let mut state = best_state?;
        let mut locals = Vec::new();
        loop {
            locals.push(state);
            if state == start_local {
                break;
            }
            let prev = self.win.came[state];
            if prev == u32::MAX {
                return None;
            }
            state = prev as usize;
        }
        locals.reverse();
        let path: Vec<(i32, i32)> = locals
            .iter()
            .map(|&i| {
                (
                    (geom.x0 + i % geom.cw) as i32,
                    (geom.y0 + i / geom.cw) as i32,
                )
            })
            .collect();
        let (ticks, energy) = self.path_cost_raw(&path, price);
        Some(Window {
            path,
            turns: turns(ticks),
            energy: normalized_energy(energy),
            expanded,
        })
    }
}
