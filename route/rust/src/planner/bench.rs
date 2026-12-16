use super::blocks::BlockUniform;
use super::Planner;

impl Planner {
    /// Wall time, portal rows and settled cells to build every portal row of
    /// one block from scratch.
    pub fn block_rows_bench(&mut self, price: u64, b: u32) -> (f64, usize, usize) {
        let rows = self.blocks.block_portals[b as usize].len();
        self.blocks.uniform[b as usize] = BlockUniform::Unknown;
        self.blocks
            .rows
            .retain(|&(p, bb, _), _| p != price || bb != b);
        let t0 = std::time::Instant::now();
        let mut cells = 0;
        for pos in 0..rows {
            let _ = self.block_row(price, b, pos);
            cells += self.blocks.last_row_cells;
        }
        (t0.elapsed().as_secs_f64() * 1000.0, rows, cells)
    }
}
