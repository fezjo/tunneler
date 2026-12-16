use crate::constants::{dir_index, PAD};
use crate::dump::{dirt_of, lava_of, solid_of};

use super::blocks::BlockUniform;
use super::Planner;

impl Planner {
    /// Validates that `cells` are dirt, clears them, and patches the edge bits around each.
    fn apply_dirt(&mut self, cells: &[(i32, i32)]) -> Result<(), String> {
        for &(x, y) in cells {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                return Err(format!("({x}, {y}) is outside the map"));
            }
            if !dirt_of(self.tiles[y as usize * self.w + x as usize]) {
                return Err(format!("({x}, {y}) is not dirt"));
            }
        }
        for &(x, y) in cells {
            self.tiles[y as usize * self.w + x as usize] = 0;
        }
        self.patch_around(cells);
        Ok(())
    }

    /// Recomputes every edge entry whose dig shape covers one of `cells`.
    fn patch_around(&mut self, cells: &[(i32, i32)]) {
        let mut done = vec![0u8; self.w * self.h];
        for &(x, y) in cells {
            for d in 0..8 {
                for k in 0..self.shapes[d].len() {
                    let (px, py) = self.shapes[d][k];
                    let a = (x - px, y - py);
                    if self.in_map(a) {
                        let at = &mut done[a.1 as usize * self.w + a.0 as usize];
                        if *at & (1 << d) == 0 {
                            *at |= 1 << d;
                            self.patch_entry(d, a.0, a.1);
                        }
                    }
                }
            }
        }
    }

    /// Applies dirt removal and drops the cached block rows it touched, keeping routes exact.
    pub fn update_terrain_dig(&mut self, cells: &[(i32, i32)]) -> Result<(), String> {
        self.apply_dirt(cells)?;
        let blocks = self.blocks_around(cells);
        self.blocks.drop_blocks(&blocks);
        Ok(())
    }

    /// [`Planner::update_terrain_dig`] without dropping cached block rows.
    ///
    /// Digging only opens the map, so a cached block cost can only become too
    /// high: no block edge or portal turns impassable, and a route found from
    /// stale block rows stays valid. The route may cost more than a fresh
    /// planner would find. That lets a caller that replans every few ticks and
    /// corrects locally with [`Planner::window_costs_min`] skip the cold block
    /// rebuild a dig would otherwise force. [`Planner::update_terrain_dig`]
    /// stays exact.
    pub fn update_terrain_dig_keep_blocks(&mut self, cells: &[(i32, i32)]) -> Result<(), String> {
        self.apply_dirt(cells)?;
        for b in self.blocks_around(cells) {
            self.blocks.uniform[b as usize] = BlockUniform::Unknown;
        }
        Ok(())
    }

    /// Turn cells into stone. Rejects cells outside the map, already solid, or
    /// lava. The caller re-plans when [`Planner::route_valid`] returns false.
    pub fn update_terrain_stone(&mut self, cells: &[(i32, i32)]) -> Result<(), String> {
        for &(x, y) in cells {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                return Err(format!("({x}, {y}) is outside the map"));
            }
            let code = self.tiles[y as usize * self.w + x as usize];
            if solid_of(code) {
                return Err(format!("({x}, {y}) is already solid"));
            }
            if lava_of(code) {
                return Err(format!("({x}, {y}) is lava"));
            }
        }

        let mut portal_hit = false;
        for &(x, y) in cells {
            self.tiles[y as usize * self.w + x as usize] = 3;
            let i = (y as usize + PAD) * self.pw + x as usize + PAD;
            portal_hit |= self.blocks.portal_at[i] >= 0;
        }
        if portal_hit {
            self.blocks.portals.clear();
            for slots in &mut self.blocks.block_portals {
                slots.clear();
            }
            self.blocks.portal_at.fill(-1);
            self.build_portals();
            self.blocks.rows.clear();
        }

        for &(x, y) in cells {
            for cy in (y - 3).max(3)..=(y + 3).min(self.h as i32 - 4) {
                for cx in (x - 3).max(3)..=(x + 3).min(self.w as i32 - 4) {
                    self.clear[(cy as usize + PAD) * self.pw + cx as usize + PAD] = 0;
                }
            }
        }
        self.patch_around(cells);

        let blocks = self.blocks_around(cells);
        self.blocks.drop_blocks(&blocks);
        self.build_exits();
        Ok(())
    }

    /// Whether every consecutive pair of `path` is still a legal fine edge.
    /// This is not an optimality check; re-plan when it returns false.
    pub fn route_valid(&self, path: &[(i32, i32)]) -> bool {
        for pair in path.windows(2) {
            let (ax, ay) = pair[0];
            let (bx, by) = pair[1];
            let Some(d) = dir_index(bx - ax, by - ay) else {
                return false;
            };
            if bx < 0 || by < 0 || bx >= self.w as i32 || by >= self.h as i32 {
                return false;
            }
            if solid_of(self.tiles[by as usize * self.w + bx as usize]) {
                return false;
            }
            let i = (by as usize + PAD) * self.pw + bx as usize + PAD;
            if !self.edge_passable(d, i) {
                return false;
            }
        }
        true
    }
}
