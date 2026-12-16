use crate::constants::{Cost, INF};
use crate::heap::Heap;

use super::Planner;

/// A portal field rooted at a base cell. `dist` is the cost from a portal to the
/// base and `next` is the portal that follows it toward the base, so
/// [`HomeField::path`] walks every edge in the direction the planner validated.
#[derive(Clone, PartialEq, Eq)]
pub struct HomeField {
    base: (i32, i32),
    price: u64,
    generation: u32,
    dist: Vec<Cost>,
    next: Vec<u32>,
}

impl Planner {
    /// Single-source portal field from `base` at `price`. The distances are the
    /// cost from each portal to the base, built by relaxing forward portal edges
    /// backwards from the base block.
    pub fn home_field(&mut self, base: (i32, i32), price: u64) -> HomeField {
        self.blocks.touch_price(price);
        let b = self.block_of(base.0, base.1);
        let (x0, y0, x1, _) = self.block_rect(b);
        let cw = x1 - x0;
        let local = (base.1 as usize - y0) * cw + (base.0 as usize - x0);
        let seed = self.reverse_cells(price, b, local);
        let n = self.blocks.portals.len();
        let mut dist = vec![INF; n];
        let mut next = vec![u32::MAX; n];
        let mut heap = Heap::new(1);
        for &pid in &self.blocks.block_portals[b as usize] {
            let po = self.blocks.portals[pid as usize];
            let p_local = (po.y as usize - y0) * cw + (po.x as usize - x0);
            let d = seed[p_local];
            if d < INF {
                dist[pid as usize] = d;
                heap.push(d as u64, d as u64, pid);
            }
        }
        let mut rev_exits: Vec<Vec<(u32, u8, u32)>> = vec![Vec::new(); n];
        for (pid, exits) in self.blocks.exits.iter().enumerate() {
            for &(npid, dir, ni) in exits {
                rev_exits[npid as usize].push((pid as u32, dir, ni));
            }
        }
        let costs = Self::edge_costs(price);
        let mut closed = vec![false; n];
        while let Some((_d, pid)) = heap.pop() {
            let pid = pid as usize;
            if closed[pid] {
                continue;
            }
            let cost = dist[pid];
            closed[pid] = true;
            let po = self.blocks.portals[pid];
            let pb = po.block;
            let target = po.slot as usize;
            for pos in 0..self.blocks.block_portals[pb as usize].len() {
                let p = self.blocks.block_portals[pb as usize][pos] as usize;
                if closed[p] {
                    continue;
                }
                let row = self.block_row(price, pb, pos);
                if row[target] >= INF {
                    continue;
                }
                let nd = cost + row[target];
                if nd < dist[p] {
                    dist[p] = nd;
                    next[p] = pid as u32;
                    heap.push(nd as u64, nd as u64, p as u32);
                }
            }
            for &(p, dir, ni) in &rev_exits[pid] {
                let p = p as usize;
                if closed[p] {
                    continue;
                }
                let nd = cost + self.edge_cost(dir as usize, ni as usize, &costs);
                if nd < dist[p] {
                    dist[p] = nd;
                    next[p] = pid as u32;
                    heap.push(nd as u64, nd as u64, p as u32);
                }
            }
        }
        HomeField {
            base,
            price,
            generation: self.blocks.generation,
            dist,
            next,
        }
    }
}

impl HomeField {
    /// The base cell this field routes to.
    pub fn base(&self) -> (i32, i32) {
        self.base
    }

    /// `at -> base`, or `None` when `at` is off the map or a stone rebuilt the
    /// portals after this field was built. A fine search reaches the base directly when it shares
    /// `at`'s block, or the best portal of `at`'s block, whichever is cheaper in
    /// total; the path then follows `next` and stitches each piece forward.
    pub fn path(&mut self, planner: &mut Planner, at: (i32, i32)) -> Option<Vec<(i32, i32)>> {
        if !planner.in_map(at) || self.generation != planner.blocks.generation {
            return None;
        }
        if at == self.base {
            return Some(vec![at]);
        }
        let ab = planner.block_of(at.0, at.1);
        let (x0, y0, x1, _) = planner.block_rect(ab);
        let cw = x1 - x0;
        let a_local = (at.1 as usize - y0) * cw + (at.0 as usize - x0);
        let (local, pred) = planner.forward_cells(self.price, ab, a_local, None);
        let mut best: Option<(Cost, u32)> = None;
        for &pid in &planner.blocks.block_portals[ab as usize] {
            let po = planner.blocks.portals[pid as usize];
            let p_local = (po.y as usize - y0) * cw + (po.x as usize - x0);
            let d = local[p_local];
            if d >= INF || self.dist[pid as usize] >= INF {
                continue;
            }
            let total = d.saturating_add(self.dist[pid as usize]);
            if best.is_none_or(|(b, _)| total < b) {
                best = Some((total, pid));
            }
        }
        if ab == planner.block_of(self.base.0, self.base.1) {
            let b_local = (self.base.1 as usize - y0) * cw + (self.base.0 as usize - x0);
            if local[b_local] < INF && best.is_none_or(|(total, _)| local[b_local] <= total) {
                let locals = planner.reconstruct_cells(&pred, a_local, b_local)?;
                return Some(
                    locals
                        .iter()
                        .map(|&i| ((x0 + i % cw) as i32, (y0 + i / cw) as i32))
                        .collect(),
                );
            }
        }
        let (_, portal) = best?;
        let po = planner.blocks.portals[portal as usize];
        let p_local = (po.y as usize - y0) * cw + (po.x as usize - x0);
        if local[p_local] >= INF {
            return None;
        }
        let locals = planner.reconstruct_cells(&pred, a_local, p_local)?;
        let mut path: Vec<(i32, i32)> = locals
            .iter()
            .map(|&i| ((x0 + i % cw) as i32, (y0 + i / cw) as i32))
            .collect();

        let mut chain = Vec::new();
        let mut p = portal;
        while p != u32::MAX {
            chain.push(p);
            p = self.next[p as usize];
        }

        let mut prev = (po.x as i32, po.y as i32);
        for &pid in &chain[1..] {
            let npo = planner.blocks.portals[pid as usize];
            let next_cell = (npo.x as i32, npo.y as i32);
            if planner.block_of(prev.0, prev.1) == planner.block_of(next_cell.0, next_cell.1) {
                let piece = planner.block_piece(self.price, prev, next_cell)?;
                path.extend_from_slice(&piece[1..]);
            } else {
                path.push(next_cell);
            }
            prev = next_cell;
        }
        if prev != self.base {
            let piece = planner.block_piece(self.price, prev, self.base)?;
            path.extend_from_slice(&piece[1..]);
        }
        Some(path)
    }

    /// Turns from `at` to the base along the field.
    pub fn cost(&mut self, planner: &mut Planner, at: (i32, i32)) -> Option<u64> {
        let path = self.path(planner, at)?;
        Some(planner.path_cost(&path, self.price).0)
    }
}
