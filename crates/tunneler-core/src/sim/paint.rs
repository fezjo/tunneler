use super::{Terrain, World};

/// The widest cheat brush, so a typo cannot stall the server or a snapshot
/// restore.
pub(super) const BRUSH_MAX: i32 = 64;

/// A terrain cheat, replayed over the generated map when a snapshot is
/// restored. Gameplay only creates `Empty`, which the state codec already
/// carries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    Rect {
        terrain: Terrain,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    },
    Line {
        terrain: Terrain,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        width: i32,
    },
}

impl Paint {
    pub(crate) fn apply(self, world: &mut World) {
        match self {
            Paint::Rect {
                terrain,
                x,
                y,
                w,
                h,
            } => {
                let x1 = x.saturating_add(w.max(0)).min(world.w);
                let y1 = y.saturating_add(h.max(0)).min(world.h);
                for py in y.max(0)..y1 {
                    for px in x.max(0)..x1 {
                        cell(world, px, py, terrain);
                    }
                }
            }
            Paint::Line {
                terrain,
                x0,
                y0,
                x1,
                y1,
                width,
            } => {
                let Some((x0, y0, x1, y1)) = clip_line(world.w, world.h, x0, y0, x1, y1) else {
                    return;
                };
                let (mut x, mut y) = (x0, y0);
                let width = width.clamp(1, BRUSH_MAX);
                let lo = (width - 1) / 2;
                let hi = width - 1 - lo;
                let dx = (x1 - x).abs();
                let sx = if x < x1 { 1 } else { -1 };
                let dy = -(y1 - y).abs();
                let sy = if y < y1 { 1 } else { -1 };
                let mut err = dx + dy;
                loop {
                    for py in y.saturating_sub(lo)..=y.saturating_add(hi) {
                        for px in x.saturating_sub(lo)..=x.saturating_add(hi) {
                            cell(world, px, py, terrain);
                        }
                    }
                    if x == x1 && y == y1 {
                        break;
                    }
                    let e2 = 2 * err;
                    if e2 >= dy {
                        err += dy;
                        x += sx;
                    }
                    if e2 <= dx {
                        err += dx;
                        y += sy;
                    }
                }
            }
        }
    }
}

fn cell(world: &mut World, x: i32, y: i32, terrain: Terrain) {
    if !matches!(world.get(x, y), Terrain::BaseWall(_) | Terrain::Border) {
        world.set(x, y, terrain);
    }
}

/// Liang-Barsky clipping of the segment to the `w`x`h` map. Endpoints are
/// first limited to a range where the products below fit in `i64`.
pub(super) fn clip_line(
    w: i32,
    h: i32,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
) -> Option<(i32, i32, i32, i32)> {
    const FAR: i32 = 1 << 20;
    let [x0, y0, x1, y1] = [x0, y0, x1, y1].map(|v| i64::from(v.clamp(-FAR, FAR)));
    let (dx, dy) = (x1 - x0, y1 - y0);
    let (mut lo, mut hi) = ((0, 1), (1, 1));
    let edges = [
        (-dx, x0),
        (dx, i64::from(w) - 1 - x0),
        (-dy, y0),
        (dy, i64::from(h) - 1 - y0),
    ];
    for (p, q) in edges {
        if p == 0 {
            if q < 0 {
                return None;
            }
            continue;
        }
        let t = if p < 0 { (-q, -p) } else { (q, p) };
        let before = |a: (i64, i64), b: (i64, i64)| a.0 * b.1 < b.0 * a.1;
        if p < 0 {
            if before(hi, t) {
                return None;
            }
            if before(lo, t) {
                lo = t;
            }
        } else {
            if before(t, lo) {
                return None;
            }
            if before(t, hi) {
                hi = t;
            }
        }
    }
    let at = |from: i64, delta: i64, (num, den): (i64, i64)| {
        ((2 * (from * den + num * delta) + den).div_euclid(2 * den)) as i32
    };
    Some((
        at(x0, dx, lo),
        at(y0, dy, lo),
        at(x0, dx, hi),
        at(y0, dy, hi),
    ))
}
