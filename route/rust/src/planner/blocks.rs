use std::collections::HashMap;
use std::sync::Arc;

use crate::constants::{Cost, DEFAULT_MAX_PRICES, DIRS, INF, PAD};
use crate::heap::RadixHeap;

use super::{uniform_cost, Planner};

#[derive(Clone, Copy)]
pub struct Portal {
    pub block: u32,
    pub x: u32,
    pub y: u32,
    pub slot: u32,
}

/// Per-direction dig bit of a uniform block: every cell has the same
/// edge cost in each direction, so no search is needed.
#[derive(Clone, Copy)]
pub(super) struct Uniform {
    dig_index: [usize; 8],
}

#[derive(Clone, Copy)]
pub(super) enum BlockUniform {
    Unknown,
    Uniform(Uniform),
    Mixed,
}

#[derive(Clone)]
pub(super) struct BlockCache {
    pub(super) portals: Vec<Portal>,
    /// Counts portal rebuilds; a portal id is only meaningful within one generation.
    pub(super) generation: u32,
    pub(super) block_portals: Vec<Vec<u32>>,
    /// For each portal, the portal it steps to in each direction across a block
    /// boundary: the target id, the direction and the target's padded index.
    pub(super) exits: Vec<Vec<(u32, u8, u32)>>,
    /// Blocks reachable from each block through a cross-boundary portal pair.
    pub(super) block_neighbors: Vec<Vec<u32>>,
    pub(super) portal_at: Vec<i32>,
    /// Coarse block rows: `(price, block, source portal slot)` to the cost of
    /// every portal of that block, indexed by target slot.
    pub(super) rows: HashMap<(u64, u32, u32), Arc<Vec<Cost>>>,
    pub(super) uniform: Vec<BlockUniform>,
    pub(super) price_age: Vec<u64>,
    pub(super) max_prices: usize,
    pub(super) row_heap: RadixHeap,
    pub(super) last_block_us: u32,
    pub(super) last_row_cells: usize,
}

impl BlockCache {
    /// Creates an empty cache for a block grid covering `cells` padded cells.
    pub(super) fn new(bw: usize, bh: usize, cells: usize) -> BlockCache {
        BlockCache {
            portals: Vec::new(),
            generation: 0,
            block_portals: vec![Vec::new(); bw * bh],
            exits: Vec::new(),
            block_neighbors: vec![Vec::new(); bw * bh],
            portal_at: vec![-1; cells],
            rows: HashMap::new(),
            uniform: vec![BlockUniform::Unknown; bw * bh],
            price_age: Vec::new(),
            max_prices: DEFAULT_MAX_PRICES,
            row_heap: RadixHeap::new(),
            last_block_us: 0,
            last_row_cells: 0,
        }
    }

    /// Clamps the cache to at least one price level and evicts the oldest levels beyond it.
    pub(super) fn set_max_prices(&mut self, max_prices: usize) {
        self.max_prices = max_prices.max(1);
        while self.price_age.len() > self.max_prices {
            let old = self.price_age.pop().unwrap();
            self.drop_price(old);
        }
    }

    /// Number of price levels whose rows stay cached.
    pub(super) fn max_prices(&self) -> usize {
        self.max_prices
    }

    /// Marks `price` as most recently used and evicts the oldest price level beyond the limit.
    pub(super) fn touch_price(&mut self, price: u64) {
        if let Some(at) = self.price_age.iter().position(|&p| p == price) {
            self.price_age.remove(at);
        }
        self.price_age.insert(0, price);
        while self.price_age.len() > self.max_prices {
            let old = self.price_age.pop().unwrap();
            self.drop_price(old);
        }
    }

    /// Drops every cached row for `price`.
    fn drop_price(&mut self, price: u64) {
        self.rows.retain(|&(p, _, _), _| p != price);
    }

    /// Forgets the uniform flag and cached rows of `blocks`, which must be sorted.
    pub(super) fn drop_blocks(&mut self, blocks: &[u32]) {
        for &b in blocks {
            self.uniform[b as usize] = BlockUniform::Unknown;
        }
        self.rows
            .retain(|&(_, b, _), _| blocks.binary_search(&b).is_err());
    }
}

impl Planner {
    /// Finds the intra-block path between two cells of one block, or `None` when they differ.
    pub(super) fn block_piece(
        &self,
        price: u64,
        from: (i32, i32),
        to: (i32, i32),
    ) -> Option<Vec<(i32, i32)>> {
        let b = self.block_of(from.0, from.1);
        if self.block_of(to.0, to.1) != b {
            return None;
        }
        let (x0, y0, x1, _) = self.block_rect(b);
        let cw = x1 - x0;
        let a_local = (from.1 as usize - y0) * cw + (from.0 as usize - x0);
        let b_local = (to.1 as usize - y0) * cw + (to.0 as usize - x0);
        if a_local == b_local {
            return Some(vec![from]);
        }
        let (dist, pred) = self.forward_cells(price, b, a_local, Some(b_local));
        if dist[b_local] >= INF {
            return None;
        }
        let locals = self.reconstruct_cells(&pred, a_local, b_local)?;
        Some(
            locals
                .iter()
                .map(|&i| ((x0 + i % cw) as i32, (y0 + i / cw) as i32))
                .collect(),
        )
    }

    /// Returns the cached portal row for a price, block and source slot, building and timing it on a miss.
    pub(super) fn block_row(&mut self, price: u64, b: u32, pos: usize) -> Arc<Vec<Cost>> {
        let key = (price, b, pos as u32);
        if let Some(row) = self.blocks.rows.get(&key) {
            return row.clone();
        }
        let t0 = block_clock();
        let (row, cells) = self.build_row(price, b, pos);
        self.blocks.last_row_cells = cells;
        let row = Arc::new(row);
        self.add_block_us(t0);
        self.blocks.rows.insert(key, row.clone());
        row
    }

    /// Builds a block row with the uniform shortcut when possible, otherwise by Dijkstra.
    fn build_row(&mut self, price: u64, b: u32, pos: usize) -> (Vec<Cost>, usize) {
        if matches!(self.blocks.uniform[b as usize], BlockUniform::Unknown) {
            let uniform = self.detect_uniform(b);
            self.blocks.uniform[b as usize] = match uniform {
                Some(u) => BlockUniform::Uniform(u),
                None => BlockUniform::Mixed,
            };
        }
        match self.blocks.uniform[b as usize] {
            BlockUniform::Uniform(u) => self.row_uniform(price, b, pos, &u),
            _ => self.row_cell_dijkstra(price, b, pos),
        }
    }

    /// Find the per-direction costs when every cell in the block has the same
    /// edge cost in each direction and no intra-block edge is blocked.
    fn detect_uniform(&self, b: u32) -> Option<Uniform> {
        let (x0, y0, x1, y1) = self.block_rect(b);
        let mut dig_index: [Option<usize>; 8] = [None; 8];
        for y in y0..y1 {
            for x in x0..x1 {
                for (d, &(dx, dy)) in DIRS.iter().enumerate() {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if nx < x0 as i32 || ny < y0 as i32 || nx >= x1 as i32 || ny >= y1 as i32 {
                        continue;
                    }
                    let ni = (ny as usize + PAD) * self.pw + nx as usize + PAD;
                    if !self.edge_passable(d, ni) {
                        return None;
                    }
                    let dig = self.dig_index(d, ni);
                    if *dig_index[d].get_or_insert(dig) != dig {
                        return None;
                    }
                }
            }
        }
        Some(Uniform {
            dig_index: dig_index.map(|dig| dig.unwrap_or(0)),
        })
    }

    /// Computes a row in closed form when the block has one edge cost per direction.
    fn row_uniform(&self, price: u64, b: u32, pos: usize, uniform: &Uniform) -> (Vec<Cost>, usize) {
        let steps = Self::step_costs(price);
        let table = uniform.dig_index.map(|dig| steps[dig]);
        let pids = &self.blocks.block_portals[b as usize];
        let source = self.blocks.portals[pids[pos] as usize];
        let row: Vec<Cost> = pids
            .iter()
            .map(|&pid| {
                let target = self.blocks.portals[pid as usize];
                uniform_cost(
                    &table,
                    price,
                    target.x as i32 - source.x as i32,
                    target.y as i32 - source.y as i32,
                )
            })
            .collect();
        (row, pids.len())
    }

    /// One cell-only row: no turn is charged anywhere in the block.
    pub(super) fn row_cell_dijkstra(
        &mut self,
        price: u64,
        b: u32,
        pos: usize,
    ) -> (Vec<Cost>, usize) {
        let (x0, y0, x1, y1) = self.block_rect(b);
        let cw = x1 - x0;
        let ch = y1 - y0;
        let pids = self.blocks.block_portals[b as usize].clone();
        let p = pids.len();
        let mut slots = vec![-1i32; cw * ch];
        for (s, &pid) in pids.iter().enumerate() {
            let po = self.blocks.portals[pid as usize];
            slots[(po.y as usize - y0) * cw + (po.x as usize - x0)] = s as i32;
        }
        let mut row = vec![INF; p];
        let mut dcell = vec![INF; cw * ch];
        let costs = Self::edge_costs(price);
        let mut heap = std::mem::take(&mut self.blocks.row_heap);
        heap.clear();
        let po = self.blocks.portals[pids[pos] as usize];
        let src = (po.y as usize - y0) * cw + (po.x as usize - x0);
        dcell[src] = 0;
        heap.push(0, src as u32);
        let mut left = p;
        let mut cells = 0;
        while let Some((d, at)) = heap.pop() {
            let d = d as Cost;
            let at = at as usize;
            if d > dcell[at] {
                continue;
            }
            cells += 1;
            let slot = slots[at];
            if slot >= 0 && row[slot as usize] == INF {
                row[slot as usize] = d;
                left -= 1;
                if left == 0 {
                    break;
                }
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
                if nd < dcell[v] {
                    dcell[v] = nd;
                    heap.push(nd as u64, v as u32);
                }
            }
        }
        self.blocks.row_heap = heap;
        (row, cells)
    }

    /// Microseconds spent building block data during the last route. Zero on
    /// wasm. A route only pays for the rows it expands.
    pub fn last_block_us(&self) -> u32 {
        self.blocks.last_block_us
    }

    /// Adds the time since `since` to the last route's block-build total.
    fn add_block_us(&mut self, since: Option<std::time::Instant>) {
        let Some(t0) = since else { return };
        let us = t0.elapsed().as_micros().min(u32::MAX as u128) as u32;
        self.blocks.last_block_us = self.blocks.last_block_us.saturating_add(us);
    }
}

/// Starts a block-build timer, or returns `None` on wasm where timing is unavailable.
#[cfg(not(target_arch = "wasm32"))]
fn block_clock() -> Option<std::time::Instant> {
    Some(std::time::Instant::now())
}

/// Starts a block-build timer, or returns `None` on wasm where timing is unavailable.
#[cfg(target_arch = "wasm32")]
fn block_clock() -> Option<std::time::Instant> {
    None
}
