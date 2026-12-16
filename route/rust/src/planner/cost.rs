use crate::constants::{
    dir_index, normalized_energy, turns, Cost, DIG_ENERGY, DIG_TIME, FAST_DIG_ENERGY, FREE_ENERGY,
    FREE_TIME, INF, PAD, SCALE,
};

use super::Planner;

pub(super) const BLOCKED: u8 = 1;
pub(super) const DIG: u8 = 2;

impl Planner {
    /// Raw ticks and energy of a free step and of a digging step at `price`.
    pub(super) fn step_costs(price: u64) -> [(u64, u64); 2] {
        let fast = price * (FAST_DIG_ENERGY - DIG_ENERGY) < (DIG_TIME - FREE_TIME) * SCALE;
        if fast {
            [(FREE_TIME, FREE_ENERGY), (FREE_TIME, FAST_DIG_ENERGY)]
        } else {
            [(FREE_TIME, FREE_ENERGY), (DIG_TIME, DIG_ENERGY)]
        }
    }

    /// Weighted cost of a free step and of a digging step: ticks scaled by `SCALE` plus energy times `price`.
    pub(super) fn edge_costs(price: u64) -> [Cost; 2] {
        Self::step_costs(price).map(|(ticks, energy)| {
            let cost = ticks * SCALE + price * energy;
            if cost >= INF as u64 {
                INF
            } else {
                cost as Cost
            }
        })
    }

    /// 1 when entering `i` in direction `d` digs dirt, else 0.
    pub(super) fn dig_index(&self, d: usize, i: usize) -> usize {
        (self.edge[d][i] & DIG != 0) as usize
    }

    /// Cost of entering `i` in direction `d`, picked from [`Planner::edge_costs`].
    pub(super) fn edge_cost(&self, d: usize, i: usize, costs: &[Cost; 2]) -> Cost {
        costs[self.dig_index(d, i)]
    }

    /// Whether a step into `i` in direction `d` avoids lava and blocked terrain.
    pub(super) fn edge_passable(&self, d: usize, i: usize) -> bool {
        self.near_lava[i] == 0 && (self.clear[i] != 0 || self.edge[d][i] & BLOCKED == 0)
    }

    /// Raw ticks and energy of entering `i` in direction `d` at `price`.
    pub fn edge(&self, d: usize, i: usize, price: u64) -> (u64, u64) {
        Self::step_costs(price)[self.dig_index(d, i)]
    }

    /// Ticks and raw energy of `path`.
    pub(super) fn path_cost_raw(&self, path: &[(i32, i32)], price: u64) -> (u64, u64) {
        let mut ticks = 0;
        let mut energy = 0;
        for pair in path.windows(2) {
            let (ax, ay) = pair[0];
            let (bx, by) = pair[1];
            let Some(d) = dir_index(bx - ax, by - ay) else {
                continue;
            };
            if !self.in_map((bx, by)) {
                continue;
            }
            let ni = (by as usize + PAD) * self.pw + bx as usize + PAD;
            let (t, e) = self.edge(d, ni, price);
            ticks += t;
            energy += e;
        }
        (ticks, energy)
    }

    /// Turns and normalized energy of `path`.
    pub fn path_cost(&self, path: &[(i32, i32)], price: u64) -> (u64, u64) {
        let (ticks, energy) = self.path_cost_raw(path, price);
        (turns(ticks), normalized_energy(energy))
    }
}
