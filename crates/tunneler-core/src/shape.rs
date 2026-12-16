use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Dir {
    N = 0,
    NE = 1,
    E = 2,
    SE = 3,
    S = 4,
    SW = 5,
    W = 6,
    NW = 7,
}

impl Dir {
    pub const ALL: [Dir; 8] = [
        Dir::N,
        Dir::NE,
        Dir::E,
        Dir::SE,
        Dir::S,
        Dir::SW,
        Dir::W,
        Dir::NW,
    ];

    pub fn delta(self) -> (i32, i32) {
        match self {
            Dir::N => (0, -1),
            Dir::NE => (1, -1),
            Dir::E => (1, 0),
            Dir::SE => (1, 1),
            Dir::S => (0, 1),
            Dir::SW => (-1, 1),
            Dir::W => (-1, 0),
            Dir::NW => (-1, -1),
        }
    }

    pub fn from_index(i: u8) -> Option<Dir> {
        Self::ALL.get(i as usize).copied()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pixel {
    Hull,
    Track,
    Barrel,
}

impl Pixel {
    pub fn code(self) -> i32 {
        match self {
            Pixel::Hull => 0,
            Pixel::Track => 1,
            Pixel::Barrel => 2,
        }
    }
}

/// Tank footprint for one facing, relative to the barrel base at (0, 0).
///
/// `pixels` is the tank itself; `delete` is the set a digging move erases on
/// top of it. `radius` is the furthest any pixel reaches from the base
/// (Chebyshev). All are transcribed from `docs/dos/PERSONAL_FINDINGS.md` for
/// East and North-East; the other six are 90-degree rotations of those two.
pub struct Shape {
    pub pixels: Vec<(i32, i32, Pixel)>,
    pub delete: Vec<(i32, i32)>,
    /// Most pixels one forward step can newly clear: `delete` minus the part the
    /// step before it already erased.
    pub dig_max: i32,
    pub radius: i32,
    /// The barrel pixel furthest from the base: the muzzle a shot leaves from.
    pub muzzle: (i32, i32),
    rows: [u8; MASK_SIDE as usize],
}

/// Sprite pixels live in a 7x7 box around the barrel base, so one 7-bit mask
/// per row holds a facing and two sprites can be overlap-tested row by row.
const MASK_SIDE: i32 = 7;
const MASK_ORIGIN: i32 = 3;

impl Shape {
    /// Whether a pixel at `(x, y)` relative to the base is part of the sprite.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        let (cx, cy) = (x + MASK_ORIGIN, y + MASK_ORIGIN);
        (cx as u32) < MASK_SIDE as u32
            && (cy as u32) < MASK_SIDE as u32
            && (self.rows[cy as usize] >> cx) & 1 != 0
    }

    fn rows_of(pixels: &[(i32, i32, Pixel)]) -> [u8; MASK_SIDE as usize] {
        let mut rows = [0; MASK_SIDE as usize];
        for &(x, y, _) in pixels {
            debug_assert!(x.abs() <= MASK_ORIGIN && y.abs() <= MASK_ORIGIN);
            rows[(y + MASK_ORIGIN) as usize] |= 1 << (x + MASK_ORIGIN);
        }
        rows
    }
}

/// Whether two sprites, based at `(ax, ay)` and `(bx, by)`, share a pixel.
pub fn overlaps(a: &Shape, ax: i32, ay: i32, b: &Shape, bx: i32, by: i32) -> bool {
    let (dx, dy) = (ax - bx, ay - by);
    let reach = a.radius + b.radius;
    if dx.abs() > reach || dy.abs() > reach {
        return false;
    }
    a.rows.iter().enumerate().any(|(row, &a_row)| {
        let b_row = row as i32 + dy;
        if !(0..MASK_SIDE).contains(&b_row) {
            return false;
        }
        let shifted = if dx >= 0 { a_row << dx } else { a_row >> -dx };
        shifted & b.rows[b_row as usize] != 0
    })
}

const EAST_HULL: [(i32, i32); 10] = [
    (-2, -1),
    (-1, -1),
    (0, -1),
    (1, -1),
    (-2, 0),
    (-1, 0),
    (-2, 1),
    (-1, 1),
    (0, 1),
    (1, 1),
];

const EAST_BARREL: [(i32, i32); 4] = [(0, 0), (1, 0), (2, 0), (3, 0)];

const EAST_TRACK: [(i32, i32); 12] = [
    (-3, -2),
    (-2, -2),
    (-1, -2),
    (0, -2),
    (1, -2),
    (2, -2),
    (-3, 2),
    (-2, 2),
    (-1, 2),
    (0, 2),
    (1, 2),
    (2, 2),
];

const NE_HULL: [(i32, i32); 11] = [
    (0, -2),
    (-1, -1),
    (0, -1),
    (-2, 0),
    (-1, 0),
    (1, 0),
    (2, 0),
    (-1, 1),
    (0, 1),
    (1, 1),
    (0, 2),
];

const NE_BARREL: [(i32, i32); 3] = [(0, 0), (1, -1), (2, -2)];

const NE_TRACK: [(i32, i32); 8] = [
    (0, -3),
    (-1, -2),
    (-2, -1),
    (-3, 0),
    (3, 0),
    (2, 1),
    (1, 2),
    (0, 3),
];

const EAST_DELETE: [(i32, i32); 13] = [
    (3, -3),
    (3, -2),
    (4, -2),
    (2, -1),
    (3, -1),
    (4, -1),
    (4, 0),
    (2, 1),
    (3, 1),
    (4, 1),
    (3, 2),
    (4, 2),
    (3, 3),
];

const NE_DELETE: [(i32, i32); 21] = [
    (-1, -4),
    (0, -4),
    (1, -4),
    (2, -4),
    (3, -4),
    (-2, -3),
    (-1, -3),
    (1, -3),
    (2, -3),
    (3, -3),
    (4, -3),
    (1, -2),
    (3, -2),
    (4, -2),
    (2, -1),
    (3, -1),
    (4, -1),
    (4, 0),
    (3, 1),
    (4, 1),
    (3, 2),
];

fn rot90(p: (i32, i32)) -> (i32, i32) {
    (-p.1, p.0)
}

fn rotate(p: (i32, i32), times: usize) -> (i32, i32) {
    let mut q = p;
    for _ in 0..times {
        q = rot90(q);
    }
    q
}

fn assemble(
    hull: &[(i32, i32)],
    track: &[(i32, i32)],
    barrel: &[(i32, i32)],
    delete: &[(i32, i32)],
    turns: usize,
) -> Shape {
    let mut pixels = Vec::with_capacity(26);
    for &p in hull {
        let q = rotate(p, turns);
        pixels.push((q.0, q.1, Pixel::Hull));
    }
    for &p in track {
        let q = rotate(p, turns);
        pixels.push((q.0, q.1, Pixel::Track));
    }
    for &p in barrel {
        let q = rotate(p, turns);
        pixels.push((q.0, q.1, Pixel::Barrel));
    }
    let delete = delete.iter().map(|&p| rotate(p, turns)).collect();
    let radius = pixels
        .iter()
        .map(|p| p.0.abs().max(p.1.abs()))
        .max()
        .unwrap();
    let tip = barrel
        .iter()
        .copied()
        .max_by_key(|p| p.0 * p.0 + p.1 * p.1)
        .unwrap();
    let rows = Shape::rows_of(&pixels);
    Shape {
        pixels,
        delete,
        dig_max: 0,
        radius,
        muzzle: rotate(tip, turns),
        rows,
    }
}

fn build(dir: Dir) -> Shape {
    let diagonal = !(dir as u8).is_multiple_of(2);
    let base = if diagonal { 1 } else { 2 };
    let turns = (((dir as i32 - base).rem_euclid(8)) / 2) as usize;
    let mut s = if diagonal {
        assemble(&NE_HULL, &NE_TRACK, &NE_BARREL, &NE_DELETE, turns)
    } else {
        assemble(&EAST_HULL, &EAST_TRACK, &EAST_BARREL, &EAST_DELETE, turns)
    };
    let (dx, dy) = dir.delta();
    let overlap = s
        .delete
        .iter()
        .filter(|&&(x, y)| s.delete.contains(&(x + dx, y + dy)))
        .count();
    s.dig_max = (s.delete.len() - overlap) as i32;
    s
}

static SHAPES: LazyLock<[Shape; 8]> = LazyLock::new(|| Dir::ALL.map(build));

pub fn shape(dir: Dir) -> &'static Shape {
    &SHAPES[dir as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotations_keep_pixel_count() {
        for d in Dir::ALL {
            assert!(!shape(d).pixels.is_empty());
        }
        assert_eq!(shape(Dir::N).pixels.len(), shape(Dir::E).pixels.len());
        assert_eq!(shape(Dir::S).pixels.len(), shape(Dir::W).pixels.len());
    }

    #[test]
    fn west_barrel_points_west() {
        let s = shape(Dir::W);
        assert!(s.pixels.contains(&(-3, 0, Pixel::Barrel)));
    }

    #[test]
    fn north_barrel_points_north() {
        let s = shape(Dir::N);
        assert!(s.pixels.contains(&(0, -3, Pixel::Barrel)));
    }

    #[test]
    fn masks_match_sprite_pixels() {
        for d in Dir::ALL {
            let s = shape(d);
            for y in -4..=4 {
                for x in -4..=4 {
                    let pixel = s.pixels.iter().any(|&(px, py, _)| px == x && py == y);
                    assert_eq!(s.covers(x, y), pixel, "{d:?} at ({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn overlap_matches_pixel_intersection() {
        for a in Dir::ALL {
            for b in Dir::ALL {
                for dy in -6..=6 {
                    for dx in -6..=6 {
                        let expected = shape(a).pixels.iter().any(|&(px, py, _)| {
                            shape(b)
                                .pixels
                                .iter()
                                .any(|&(qx, qy, _)| dx + px == qx && dy + py == qy)
                        });
                        assert_eq!(
                            overlaps(shape(a), dx, dy, shape(b), 0, 0),
                            expected,
                            "{a:?} at ({dx}, {dy}) against {b:?}"
                        );
                    }
                }
            }
        }
    }
}
