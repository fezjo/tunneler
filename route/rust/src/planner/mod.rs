mod blocks;
mod cost;
mod home_field;
mod masks;
mod route;
mod search;
mod topology;
mod update;
mod window;

#[cfg(feature = "bench")]
mod bench;

use crate::constants::{dir_index, Cost, BLOCK, INF, PAD, SCALE};
use crate::dump::{dirt_of, parse_dump, solid_of, Dump};

pub use blocks::Portal;
pub use home_field::HomeField;
pub use route::Route;
pub use window::{CellCost, Window};

use blocks::BlockCache;
use cost::{BLOCKED, DIG};
use masks::build_masks;
use window::WindowState;

/// Route planner over a TUNMAP01 map.
///
/// Block rows are cached for [`DEFAULT_MAX_PRICES`] price levels. A bot that
/// alternates more price levels rebuilds cold block rows on every switch; call
/// [`Planner::set_max_prices`] with a larger value for such a workload. Only
/// dirt and stone are incremental; water, base walls and other solid changes
/// need a new planner.
#[derive(Clone)]
pub struct Planner {
    w: usize,
    h: usize,
    pw: usize,
    tiles: Vec<u8>,
    clear: Vec<u8>,
    near_lava: Vec<u8>,
    edge: [Vec<u8>; 8],
    shapes: [Vec<(i32, i32)>; 8],
    bw: usize,
    bh: usize,
    blocks: BlockCache,
    win: WindowState,
}

impl Planner {
    /// Parses a TUNMAP01 dump and builds a planner.
    pub fn from_bytes(data: &[u8]) -> Result<Planner, String> {
        let dump = parse_dump(data)?;
        Ok(Planner::new(dump))
    }

    /// Builds the padded edge bits, masks, portals and exits for a dump.
    pub fn new(dump: Dump) -> Planner {
        let Dump {
            w,
            h,
            tiles,
            shapes,
            ..
        } = dump;
        let pw = w + 2 * PAD;
        let ph = h + 2 * PAD;
        let (clear, near_lava) = build_masks(&tiles, w, h, pw, ph);

        let mut solid_pad = vec![0u8; pw * ph];
        let mut dirt_pad = vec![0u8; pw * ph];
        for y in 0..h {
            for x in 0..w {
                let code = tiles[y * w + x];
                let i = (y + PAD) * pw + x + PAD;
                solid_pad[i] = solid_of(code) as u8;
                dirt_pad[i] = dirt_of(code) as u8;
            }
        }

        let mut masks: [u64; 8] = [0; 8];
        for (d, shape) in shapes.iter().enumerate() {
            for &(px, py) in shape {
                masks[d] |= 1u64 << ((py + 3) * 7 + (px + 3));
            }
        }

        let mut edge: [Vec<u8>; 8] = std::array::from_fn(|_| vec![BLOCKED; pw * ph]);

        let mut solid7 = vec![0u64; pw * ph];
        let mut dirt7 = vec![0u64; pw * ph];
        for y in 0..h {
            for x in 0..w {
                let mut s = 0u64;
                let mut dr = 0u64;
                for k in 0..49usize {
                    let px = (k % 7) as i32 - 3;
                    let py = (k / 7) as i32 - 3;
                    let i = (y + PAD).wrapping_add_signed(py as isize) * pw
                        + (x + PAD).wrapping_add_signed(px as isize);
                    s |= (solid_pad[i] as u64) << k;
                    dr |= (dirt_pad[i] as u64) << k;
                }
                let i = (y + PAD) * pw + x + PAD;
                solid7[i] = s;
                dirt7[i] = dr;
            }
        }

        for y in 0..h {
            for x in 0..w {
                let i = (y + PAD) * pw + x + PAD;
                for d in 0..8 {
                    let blocked = solid7[i] & masks[d] != 0;
                    let dig = dirt7[i] & masks[d] != 0;
                    edge[d][i] = if blocked { BLOCKED } else { 0 } | if dig { DIG } else { 0 };
                }
            }
        }

        let bw = w.div_ceil(BLOCK);
        let bh = h.div_ceil(BLOCK);
        let mut planner = Planner {
            w,
            h,
            pw,
            tiles,
            clear,
            near_lava,
            edge,
            shapes,
            bw,
            bh,
            blocks: BlockCache::new(bw, bh, pw * ph),
            win: WindowState::new(),
        };
        planner.build_portals();
        planner.build_exits();
        planner
    }

    /// Map width in cells.
    pub fn width(&self) -> usize {
        self.w
    }
    /// Map height in cells.
    pub fn height(&self) -> usize {
        self.h
    }
    /// Current tile codes, row-major without padding.
    pub fn tiles(&self) -> &[u8] {
        &self.tiles
    }
    /// Number of portal cells currently in the topology.
    pub fn portal_count(&self) -> usize {
        self.blocks.portals.len()
    }

    /// Sorted, deduplicated blocks within three cells of any of `cells`.
    fn blocks_around(&self, cells: &[(i32, i32)]) -> Vec<u32> {
        let mut blocks = Vec::new();
        for &(x, y) in cells {
            let x0 = (x - 3).max(0) as usize;
            let x1 = ((x + 3).min(self.w as i32 - 1)) as usize;
            let y0 = (y - 3).max(0) as usize;
            let y1 = ((y + 3).min(self.h as i32 - 1)) as usize;
            for by in y0 / BLOCK..=y1 / BLOCK {
                for bx in x0 / BLOCK..=x1 / BLOCK {
                    blocks.push((by * self.bw + bx) as u32);
                }
            }
        }
        blocks.sort_unstable();
        blocks.dedup();
        blocks
    }

    /// Half-open cell rectangle `(x0, y0, x1, y1)` covered by block `b`.
    fn block_rect(&self, b: u32) -> (usize, usize, usize, usize) {
        let bx = b as usize % self.bw;
        let by = b as usize / self.bw;
        let x0 = bx * BLOCK;
        let y0 = by * BLOCK;
        (x0, y0, (x0 + BLOCK).min(self.w), (y0 + BLOCK).min(self.h))
    }

    /// Whether `(x, y)` is a cell of the map.
    fn in_map(&self, (x, y): (i32, i32)) -> bool {
        x >= 0 && y >= 0 && x < self.w as i32 && y < self.h as i32
    }

    /// Block id containing cell `(x, y)`.
    pub fn block_of(&self, x: i32, y: i32) -> u32 {
        ((y as usize / BLOCK) * self.bw + x as usize / BLOCK) as u32
    }

    /// Set how many price levels keep cached block rows.
    ///
    /// The default 2 covers the free and urgent routes. Raise it if the bot
    /// alternates more prices; otherwise every switch outside the cache
    /// rebuilds cold block rows. Values below 1 are clamped to 1.
    pub fn set_max_prices(&mut self, max_prices: usize) {
        self.blocks.set_max_prices(max_prices);
    }

    /// Number of price levels whose block rows stay cached.
    pub fn max_prices(&self) -> usize {
        self.blocks.max_prices()
    }
}

/// Chebyshev distance from `(x, y)` to `(gx, gy)` as a `u64`.
fn cheb(x: i32, y: i32, gx: i32, gy: i32) -> u64 {
    (x - gx).unsigned_abs().max((y - gy).unsigned_abs()) as u64
}

/// Cost between two cells of a uniform block. The optimal path is either all
/// straight steps or as many diagonals as fit; the cost is linear in the
/// diagonal count, so only those two ends need checking.
fn uniform_cost(table: &[(u64, u64); 8], price: u64, dx: i32, dy: i32) -> Cost {
    let ax = dx.unsigned_abs() as u64;
    let ay = dy.unsigned_abs() as u64;
    if ax == 0 && ay == 0 {
        return 0;
    }
    let sx = if dx < 0 { -1 } else { 1 };
    let sy = if dy < 0 { -1 } else { 1 };
    let step = |d: usize| table[d].0 * SCALE + price * table[d].1;
    let cx = step(dir_index(sx, 0).expect("horizontal"));
    let cy = step(dir_index(0, sy).expect("vertical"));
    let straight = ax * cx + ay * cy;
    let cost = if ax == 0 || ay == 0 {
        straight
    } else {
        let cd = step(dir_index(sx, sy).expect("diagonal"));
        let k = ax.min(ay);
        let diagonal = k * cd + (ax - k) * cx + (ay - k) * cy;
        straight.min(diagonal)
    };
    if cost >= INF as u64 {
        INF
    } else {
        cost as Cost
    }
}

#[cfg(test)]
mod tests;
