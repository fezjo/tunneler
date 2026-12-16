use crate::shape::Dir;

pub const FIXED_BITS: u32 = 8;
pub const FIXED: i32 = 1 << FIXED_BITS;

/// The 8-way `Distance` (`FUN_1000_0c65`): `trunc(sqrt(dx^2 + dy^2))`. Every
/// hit, overlap and recharge test in the original goes through it.
pub fn distance(dx: i32, dy: i32) -> i32 {
    (dx * dx + dy * dy).isqrt()
}

/// A bullet flies in whole one-pixel steps along its 8-way direction; a
/// diagonal steps both axes at once, so it is √2 faster in absolute speed. The
/// fixed-point bank turns the DOS 4 px/frame into the sim's tick rate.
#[derive(Clone)]
pub struct Bullet {
    pub owner: usize,
    pub x: i32,
    pub y: i32,
    pub dir: Dir,
    pub(crate) steps: i32,
}

impl Bullet {
    pub fn new(owner: usize, x: i32, y: i32, dir: Dir) -> Self {
        Bullet {
            owner,
            x,
            y,
            dir,
            steps: 0,
        }
    }

    /// Banks one tick of travel and returns the whole 1 px steps now due.
    pub fn due_steps(&mut self, step: i32) -> i32 {
        self.steps += step;
        let n = self.steps >> FIXED_BITS;
        self.steps -= n << FIXED_BITS;
        n
    }

    pub fn step(&mut self) {
        let (dx, dy) = self.dir.delta();
        self.x += dx;
        self.y += dy;
    }

    pub fn pixel(&self) -> (i32, i32) {
        (self.x, self.y)
    }
}

/// One fragment. Position is in 1/32 px (`<< 5`) and velocity in 1/32 px per
/// tick, the DOS subpixel units. `FUN_1000_0fd5` gives each axis an
/// independent `Random(32) - Random(32)`.
#[derive(Clone)]
pub struct Particle {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) vx: i32,
    pub(crate) vy: i32,
    pub(crate) age: i32,
    pub(crate) life: i32,
    /// Tank slot that produced the fragment, for stains.
    pub(crate) owner: u8,
}

impl Particle {
    pub fn new(owner: u8, x: i32, y: i32, vx: i32, vy: i32, life: i32) -> Self {
        Particle {
            x: x << 5,
            y: y << 5,
            vx,
            vy,
            age: 0,
            life,
            owner,
        }
    }

    pub fn pixel(&self) -> (i32, i32) {
        (subpixel(self.x), subpixel(self.y))
    }
}

/// Fragment positions are in 1/`SUBPIXEL` px, and a fragment's velocity per
/// axis is `Random(SUBPIXEL) - Random(SUBPIXEL)`.
pub const SUBPIXEL: i32 = 32;

/// Subpixel to pixel, rounding half away from zero. Flooring instead would let
/// a left/up fragment step into the next cell a frame before a right/down one,
/// reproducing the original's up/left clearing bias.
fn subpixel(v: i32) -> i32 {
    if v >= 0 {
        (v + SUBPIXEL / 2) / SUBPIXEL
    } else {
        -((-v + SUBPIXEL / 2) / SUBPIXEL)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_way_distance_truncates_the_euclidean_length() {
        assert_eq!(distance(3, 0), 3);
        assert_eq!(distance(2, 2), 2);
        assert_eq!(distance(3, 3), 4);
        assert_eq!(distance(4, 3), 5);
        assert_eq!(distance(-4, 0), 4);
    }

    /// A fragment at the spawn pixel stays there until it has moved half a
    /// pixel either way, so the two sides clear the same cells.
    #[test]
    fn subpixel_positions_round_symmetrically() {
        assert_eq!(subpixel(0), 0);
        assert_eq!(subpixel(15), 0);
        assert_eq!(subpixel(-15), 0);
        assert_eq!(subpixel(16), 1);
        assert_eq!(subpixel(-16), -1);
        assert_eq!(subpixel(31), 1);
        assert_eq!(subpixel(-31), -1);
    }
}
