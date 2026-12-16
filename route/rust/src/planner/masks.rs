use crate::constants::PAD;
use crate::dump::{dirt_of, lava_of, solid_of};

use super::cost::{BLOCKED, DIG};
use super::Planner;

impl Planner {
    /// Recomputes the blocked and dig bits for entering `(ax, ay)` in direction `d` after a tile change.
    pub(super) fn patch_entry(&mut self, d: usize, ax: i32, ay: i32) {
        if ax < 0 || ay < 0 || ax >= self.w as i32 || ay >= self.h as i32 {
            return;
        }
        let mut dig = false;
        let mut blk = false;
        for k in 0..self.shapes[d].len() {
            let (px, py) = self.shapes[d][k];
            let bx = ax + px;
            let by = ay + py;
            if bx < 0 || by < 0 || bx >= self.w as i32 || by >= self.h as i32 {
                continue;
            }
            let code = self.tiles[by as usize * self.w + bx as usize];
            dig |= dirt_of(code);
            blk |= solid_of(code);
        }
        let i = (ay as usize + PAD) * self.pw + ax as usize + PAD;
        self.edge[d][i] = if blk { BLOCKED } else { 0 } | if dig { DIG } else { 0 };
    }
}

/// Builds the clear-interior and near-lava masks with summed-area tables.
pub(super) fn build_masks(
    tiles: &[u8],
    w: usize,
    h: usize,
    pw: usize,
    ph: usize,
) -> (Vec<u8>, Vec<u8>) {
    let mut clear = vec![0u8; pw * ph];
    let mut near_lava = vec![0u8; pw * ph];
    let stride = w + 1;
    let mut ps = vec![0u32; (h + 1) * stride];

    for (lava, out) in [(false, &mut clear), (true, &mut near_lava)] {
        ps.fill(0);
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let code = tiles[row + x];
                let hit = if lava { lava_of(code) } else { solid_of(code) } as u32;
                ps[(y + 1) * stride + x + 1] =
                    hit + ps[y * stride + x + 1] + ps[(y + 1) * stride + x] - ps[y * stride + x];
            }
        }
        let r = if lava { 5usize } else { 3usize };
        if h <= 2 * r || w <= 2 * r {
            continue;
        }
        for y in r..h - r {
            for x in r..w - r {
                let count = ps[(y + r + 1) * stride + x + r + 1]
                    .wrapping_sub(ps[(y - r) * stride + x + r + 1])
                    .wrapping_sub(ps[(y + r + 1) * stride + x - r])
                    .wrapping_add(ps[(y - r) * stride + x - r]);
                let hit = if lava { count > 0 } else { count == 0 };
                out[(y + PAD) * pw + x + PAD] = hit as u8;
            }
        }
    }
    (clear, near_lava)
}
