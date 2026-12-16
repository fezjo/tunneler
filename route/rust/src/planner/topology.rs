use crate::constants::{BLOCK, DIRS, PAD, STRIDE};
use crate::dump::solid_of;

use super::blocks::Portal;
use super::Planner;

impl Planner {
    /// Places portals every `STRIDE` cells along block borders where the cell is open and not near lava.
    pub(super) fn build_portals(&mut self) {
        self.blocks.generation += 1;
        for by in 0..self.bh {
            for bx in 0..self.bw {
                let b = (by * self.bw + bx) as u32;
                let x0 = bx * BLOCK;
                let y0 = by * BLOCK;
                let x1 = (x0 + BLOCK).min(self.w);
                let y1 = (y0 + BLOCK).min(self.h);
                let mut points = Vec::new();
                for x in x0..x1 {
                    if x % STRIDE == 0 {
                        points.push((x, y0));
                        points.push((x, y1 - 1));
                    }
                }
                for y in y0..y1 {
                    if y % STRIDE == 0 {
                        points.push((x0, y));
                        points.push((x1 - 1, y));
                    }
                }
                points.sort_unstable();
                points.dedup();
                for (x, y) in points {
                    let i = (y + PAD) * self.pw + x + PAD;
                    if solid_of(self.tiles[y * self.w + x]) || self.near_lava[i] != 0 {
                        continue;
                    }
                    let pid = self.blocks.portals.len() as u32;
                    let slot = self.blocks.block_portals[b as usize].len() as u32;
                    self.blocks.portals.push(Portal {
                        block: b,
                        x: x as u32,
                        y: y as u32,
                        slot,
                    });
                    self.blocks.block_portals[b as usize].push(pid);
                    self.blocks.portal_at[i] = pid as i32;
                }
            }
        }
    }

    /// Links portals across block boundaries and derives the block adjacency list.
    pub(super) fn build_exits(&mut self) {
        let mut exits = Vec::with_capacity(self.blocks.portals.len());
        for po in &self.blocks.portals {
            let mut out = Vec::new();
            for (dir, &(dx, dy)) in DIRS.iter().enumerate() {
                let (nx, ny) = (po.x as i32 + dx, po.y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= self.w as i32 || ny >= self.h as i32 {
                    continue;
                }
                if self.block_of(nx, ny) == po.block {
                    continue;
                }
                let ni = (ny as usize + PAD) * self.pw + nx as usize + PAD;
                let npid = self.blocks.portal_at[ni];
                if npid < 0 || !self.edge_passable(dir, ni) {
                    continue;
                }
                out.push((npid as u32, dir as u8, ni as u32));
            }
            exits.push(out);
        }
        self.blocks.exits = exits;
        let mut neighbors = vec![Vec::new(); self.bw * self.bh];
        for (pid, exits) in self.blocks.exits.iter().enumerate() {
            let from = self.blocks.portals[pid].block;
            for &(npid, _, _) in exits {
                neighbors[from as usize].push(self.blocks.portals[npid as usize].block);
            }
        }
        for list in &mut neighbors {
            list.sort_unstable();
            list.dedup();
        }
        self.blocks.block_neighbors = neighbors;
    }

    /// Whether a portal chain can connect two blocks. A failed portal search
    /// would otherwise explore the whole map and build every block first.
    pub(super) fn blocks_connected(&self, from: u32, to: u32) -> bool {
        if from == to {
            return true;
        }
        let mut seen = vec![false; self.blocks.block_neighbors.len()];
        let mut stack = vec![from];
        seen[from as usize] = true;
        while let Some(b) = stack.pop() {
            for &next in &self.blocks.block_neighbors[b as usize] {
                if next == to {
                    return true;
                }
                if !seen[next as usize] {
                    seen[next as usize] = true;
                    stack.push(next);
                }
            }
        }
        false
    }
}
