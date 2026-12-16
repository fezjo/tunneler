use crate::constants::{normalized_energy, turns, Cost, FREE_ENERGY, FREE_TIME, INF, SCALE};
use crate::heap::Heap;

use super::{cheb, Planner};

/// A route and its exact cost.
pub struct Route {
    /// Cells from start to goal, inclusive.
    pub path: Vec<(i32, i32)>,
    /// Whole turns needed for the route, rounded up.
    pub turns: u64,
    /// Normalized energy cost on the protocol's `0..1000` scale.
    pub energy: u64,
    /// Portal nodes in the abstract route.
    pub portals: usize,
    /// Portal nodes expanded by the abstract search.
    pub expanded: usize,
}

/// Fewest steps from `(x, y)` to a cell outside the block rectangle.
fn steps_to_leave((x0, y0, x1, y1): (usize, usize, usize, usize), (x, y): (i32, i32)) -> u64 {
    let (x, y) = (x as usize, y as usize);
    (x - x0 + 1).min(x1 - x).min(y - y0 + 1).min(y1 - y) as u64
}

impl Planner {
    /// Shortest route from `start` to `goal` at `price`.
    pub fn route(&mut self, start: (i32, i32), goal: (i32, i32), price: u64) -> Option<Route> {
        self.route_weighted(start, goal, price, 1)
    }

    /// Route with a heuristic weight; values above one trade optimality for speed.
    pub fn route_weighted(
        &mut self,
        start: (i32, i32),
        goal: (i32, i32),
        price: u64,
        weight: u64,
    ) -> Option<Route> {
        self.route_portals(start, goal, price, weight)
    }

    /// Portal search over the cached cell-only rows. The fine start, stitch and
    /// goal searches are exact.
    fn route_portals(
        &mut self,
        start: (i32, i32),
        goal: (i32, i32),
        price: u64,
        weight: u64,
    ) -> Option<Route> {
        if !self.in_map(start) || !self.in_map(goal) {
            return None;
        }
        self.blocks.last_block_us = 0;
        self.blocks.touch_price(price);
        let sb = self.block_of(start.0, start.1);
        let gb = self.block_of(goal.0, goal.1);
        if !self.blocks_connected(sb, gb) {
            return None;
        }
        let (sx0, sy0, sx1, _) = self.block_rect(sb);
        let s_cw = sx1 - sx0;
        let s_local = (start.1 as usize - sy0) * s_cw + (start.0 as usize - sx0);
        let (gx0, gy0, gx1, _) = self.block_rect(gb);
        let g_cw = gx1 - gx0;
        let g_local = (goal.1 as usize - gy0) * g_cw + (goal.0 as usize - gx0);

        let min_step = FREE_TIME * SCALE + price * FREE_ENERGY;
        if sb == gb {
            let (dist, pred) = self.forward_cells(price, sb, s_local, Some(g_local));
            let rect = self.block_rect(sb);
            let leave = min_step
                * (steps_to_leave(rect, start) + steps_to_leave(rect, goal))
                    .max(cheb(start.0, start.1, goal.0, goal.1));
            if dist[g_local] < INF && dist[g_local] as u64 <= leave {
                let locals = self.reconstruct_cells(&pred, s_local, g_local)?;
                let path = locals
                    .iter()
                    .map(|&i| ((sx0 + i % s_cw) as i32, (sy0 + i / s_cw) as i32))
                    .collect();
                return Some(self.finish_route(path, price, 0, 0));
            }
        }

        let (s_dist, s_pred) = self.forward_cells(price, sb, s_local, None);
        let goal_rev = self.reverse_cells(price, gb, g_local);
        let start_ok = self.blocks.block_portals[sb as usize].iter().any(|&pid| {
            let po = self.blocks.portals[pid as usize];
            let local = (po.y as usize - sy0) * s_cw + (po.x as usize - sx0);
            s_dist[local] < INF
        });
        let goal_ok = self.blocks.block_portals[gb as usize].iter().any(|&pid| {
            let po = self.blocks.portals[pid as usize];
            let local = (po.y as usize - gy0) * g_cw + (po.x as usize - gx0);
            goal_rev[local] < INF
        });
        let mut best = if sb == gb { s_dist[g_local] } else { INF };
        if best >= INF && (!start_ok || !goal_ok) {
            return None;
        }

        let (gx, gy) = goal;
        let n = self.blocks.portals.len();
        let mut g: Vec<Cost> = vec![INF; n];
        let mut came = vec![-1i32; n];
        let mut closed = vec![false; n];
        let mut heap = Heap::new(weight);
        let costs = Self::edge_costs(price);

        for &pid in &self.blocks.block_portals[sb as usize] {
            let po = self.blocks.portals[pid as usize];
            let local = (po.y as usize - sy0) * s_cw + (po.x as usize - sx0);
            let d = s_dist[local];
            if d >= INF {
                continue;
            }
            let h = min_step * cheb(po.x as i32, po.y as i32, gx, gy);
            g[pid as usize] = d;
            heap.push(d as u64 + weight * h, d as u64, pid);
        }

        let mut goal_from: i32 = -1;
        let mut expanded = 0usize;
        while let Some((_f, pid)) = heap.pop() {
            let pid = pid as usize;
            if closed[pid] {
                continue;
            }
            let cost = g[pid];
            if cost >= best {
                break;
            }
            closed[pid] = true;
            expanded += 1;
            let po = self.blocks.portals[pid];
            let pb = po.block;
            let pos = po.slot as usize;
            let row = self.block_row(price, pb, pos);

            if pb == gb {
                let local = (po.y as usize - gy0) * g_cw + (po.x as usize - gx0);
                let d = goal_rev[local];
                if d < INF && cost + d < best {
                    best = cost + d;
                    goal_from = pid as i32;
                }
            }

            for (t, &npid) in self.blocks.block_portals[pb as usize].iter().enumerate() {
                let npid = npid as usize;
                if closed[npid] {
                    continue;
                }
                let d = row[t];
                if d >= INF {
                    continue;
                }
                let nd = cost + d;
                if nd < g[npid] {
                    g[npid] = nd;
                    came[npid] = pid as i32;
                    let npo = self.blocks.portals[npid];
                    let h = min_step * cheb(npo.x as i32, npo.y as i32, gx, gy);
                    heap.push(nd as u64 + weight * h, nd as u64, npid as u32);
                }
            }
            for &(npid, dir, ni) in &self.blocks.exits[pid] {
                let npid = npid as usize;
                if closed[npid] {
                    continue;
                }
                let nd = cost + self.edge_cost(dir as usize, ni as usize, &costs);
                if nd < g[npid] {
                    g[npid] = nd;
                    came[npid] = pid as i32;
                    let npo = self.blocks.portals[npid];
                    let h = min_step * cheb(npo.x as i32, npo.y as i32, gx, gy);
                    heap.push(nd as u64 + weight * h, nd as u64, npid as u32);
                }
            }
        }

        if goal_from < 0 {
            if best >= INF {
                return None;
            }
            let locals = self.reconstruct_cells(&s_pred, s_local, g_local)?;
            let path: Vec<(i32, i32)> = locals
                .iter()
                .map(|&i| ((sx0 + i % s_cw) as i32, (sy0 + i / s_cw) as i32))
                .collect();
            return Some(self.finish_route(path, price, 0, expanded));
        }
        let mut chain = Vec::new();
        let mut pid = goal_from;
        while pid >= 0 {
            chain.push(pid as usize);
            pid = came[pid as usize];
        }
        chain.reverse();

        let first = self.blocks.portals[chain[0]];
        let first_local = (first.y as usize - sy0) * s_cw + (first.x as usize - sx0);
        if s_dist[first_local] >= INF {
            return None;
        }
        let locals = self.reconstruct_cells(&s_pred, s_local, first_local)?;
        let mut path: Vec<(i32, i32)> = locals
            .iter()
            .map(|&i| ((sx0 + i % s_cw) as i32, (sy0 + i / s_cw) as i32))
            .collect();

        for pair in chain.windows(2) {
            let prev = self.blocks.portals[pair[0]];
            let cur = self.blocks.portals[pair[1]];
            if cur.block == prev.block {
                let piece = self.block_piece(
                    price,
                    (prev.x as i32, prev.y as i32),
                    (cur.x as i32, cur.y as i32),
                )?;
                path.extend_from_slice(&piece[1..]);
            } else {
                path.push((cur.x as i32, cur.y as i32));
            }
        }

        let last = self.blocks.portals[*chain.last().unwrap()];
        let a_local = (last.y as usize - gy0) * g_cw + (last.x as usize - gx0);
        if a_local != g_local {
            let (dist, pred) = self.forward_cells(price, gb, a_local, Some(g_local));
            if dist[g_local] >= INF {
                return None;
            }
            let piece = self.reconstruct_cells(&pred, a_local, g_local)?;
            for &i in &piece[1..] {
                path.push(((gx0 + i % g_cw) as i32, (gy0 + i / g_cw) as i32));
            }
        }

        Some(self.finish_route(path, price, chain.len(), expanded))
    }

    fn finish_route(
        &self,
        path: Vec<(i32, i32)>,
        price: u64,
        portals: usize,
        expanded: usize,
    ) -> Route {
        let (ticks, energy) = self.path_cost_raw(&path, price);
        Route {
            path,
            turns: turns(ticks),
            energy: normalized_energy(energy),
            portals,
            expanded,
        }
    }
}
