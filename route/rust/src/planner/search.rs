use crate::constants::{Cost, DIRS, FREE_ENERGY, FREE_TIME, INF, PAD, SCALE};
use crate::heap::Heap;

use super::{cheb, Planner};

impl Planner {
    /// Distance from every cell in block `b` to `goal_local`.
    pub(super) fn reverse_cells(&self, price: u64, b: u32, goal_local: usize) -> Vec<Cost> {
        let (x0, y0, x1, y1) = self.block_rect(b);
        let cw = x1 - x0;
        let ch = y1 - y0;
        let mut dist = vec![INF; cw * ch];
        let costs = Self::edge_costs(price);
        let mut heap = Heap::new(1);
        dist[goal_local] = 0;
        heap.push(0, 0, goal_local as u32);
        while let Some((d, at)) = heap.pop() {
            let d = d as Cost;
            let at = at as usize;
            if d > dist[at] {
                continue;
            }
            let yx = x0 + at % cw;
            let yy = y0 + at / cw;
            let ni = (yy + PAD) * self.pw + yx + PAD;
            for (dir, &(dx, dy)) in DIRS.iter().enumerate() {
                let xx = yx as i32 - dx;
                let xy = yy as i32 - dy;
                if xx < x0 as i32 || xy < y0 as i32 || xx >= x1 as i32 || xy >= y1 as i32 {
                    continue;
                }
                if !self.edge_passable(dir, ni) {
                    continue;
                }
                let xlocal = (xy as usize - y0) * cw + (xx as usize - x0);
                let nd = d + self.edge_cost(dir, ni, &costs);
                if nd < dist[xlocal] {
                    dist[xlocal] = nd;
                    heap.push(nd as u64, nd as u64, xlocal as u32);
                }
            }
        }
        dist
    }

    /// A* over cells in one block from `src`, optionally stopping at `goal`;
    /// returns distances and predecessors.
    pub(super) fn forward_cells(
        &self,
        price: u64,
        b: u32,
        src: usize,
        goal: Option<usize>,
    ) -> (Vec<Cost>, Vec<u32>) {
        let (x0, y0, x1, y1) = self.block_rect(b);
        let cw = x1 - x0;
        let ch = y1 - y0;
        let mut dist = vec![INF; cw * ch];
        let mut pred = vec![u32::MAX; cw * ch];
        let costs = Self::edge_costs(price);
        let min_step = FREE_TIME * SCALE + price * FREE_ENERGY;
        let heur = |local: usize| match goal {
            Some(goal) => {
                min_step
                    * cheb(
                        (x0 + local % cw) as i32,
                        (y0 + local / cw) as i32,
                        (x0 + goal % cw) as i32,
                        (y0 + goal / cw) as i32,
                    )
            }
            None => 0,
        };
        let mut closed = vec![false; cw * ch];
        let mut heap = Heap::new(1);
        dist[src] = 0;
        heap.push(heur(src), 0, src as u32);
        while let Some((_f, at)) = heap.pop() {
            let at = at as usize;
            if closed[at] {
                continue;
            }
            closed[at] = true;
            let d = dist[at];
            if goal == Some(at) {
                break;
            }
            let ux = x0 + at % cw;
            let uy = y0 + at / cw;
            for (dir, &(dx, dy)) in DIRS.iter().enumerate() {
                let nx = ux as i32 + dx;
                let ny = uy as i32 + dy;
                if nx < x0 as i32 || ny < y0 as i32 || nx >= x1 as i32 || ny >= y1 as i32 {
                    continue;
                }
                let ni = (ny as usize + PAD) * self.pw + nx as usize + PAD;
                if !self.edge_passable(dir, ni) {
                    continue;
                }
                let nd = d + self.edge_cost(dir, ni, &costs);
                let v = (ny as usize - y0) * cw + (nx as usize - x0);
                if nd < dist[v] {
                    dist[v] = nd;
                    pred[v] = at as u32;
                    heap.push(nd as u64 + heur(v), nd as u64, v as u32);
                }
            }
        }
        (dist, pred)
    }

    /// Walks predecessors from `end` back to `start` and returns cells in
    /// forward order, or `None` on a broken chain.
    pub(super) fn reconstruct_cells(
        &self,
        pred: &[u32],
        start: usize,
        end: usize,
    ) -> Option<Vec<usize>> {
        let mut rev = Vec::new();
        let mut at = end;
        loop {
            rev.push(at);
            if at == start {
                break;
            }
            let p = *pred.get(at)?;
            if p == u32::MAX {
                return None;
            }
            at = p as usize;
        }
        rev.reverse();
        Some(rev)
    }
}
