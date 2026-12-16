use crate::map::BASE_HALF;

/// Edge length of a planted mine's sprite.
pub const MINE_SIZE: i32 = 5;
/// Edge length of the cell block that detonates it.
pub const MINE_HITBOX: i32 = 3;
/// A mine must be planted this far from the base it was taken from: that
/// base's radius plus five times the mine's size.
pub const PLANT_ORIGIN_CLEARANCE: i32 = BASE_HALF + 5 * MINE_SIZE;
/// A mine may not be planted inside any other base either: its walls alone.
pub const PLANT_BASE_CLEARANCE: i32 = BASE_HALF;
/// A taken pickup reappears this long after it was picked up.
pub const PICKUP_RESPAWN_SECONDS: u32 = 20;
/// A planted mine becomes armed and hidden this long after it is planted.
pub const ARM_SECONDS: u32 = 4;
/// An armed mine briefly reappears to its team this often.
pub const BLINK_SECONDS: u32 = 7;

/// A loose mine waiting in a base corner for someone to drive over it.
#[derive(Clone)]
pub struct Pickup {
    pub x: i32,
    pub y: i32,
    /// The base whose corner it sits in, which it cannot be planted near.
    pub base: (i32, i32),
    /// Ticks until it reappears; 0 while it is there to be taken.
    pub respawn: u32,
}

impl Pickup {
    pub fn present(&self) -> bool {
        self.respawn == 0
    }
}

/// A mine planted in the dirt. It stays visible, shrinking, until it is armed;
/// an armed mine is hidden except for a blink its team sees, and detonates
/// under the first tank to touch it.
#[derive(Clone)]
pub struct Mine {
    pub x: i32,
    pub y: i32,
    pub owner: u8,
    pub owner_slot: usize,
    /// Ticks left before it arms and vanishes; 0 is armed.
    pub arm: u32,
}

impl Mine {
    pub fn armed(&self) -> bool {
        self.arm == 0
    }

    /// The sprite's edge length at this point in the burying animation, 0 once
    /// armed and hidden.
    pub fn visible_size(&self, arm_ticks: u32) -> i32 {
        if self.armed() {
            return 0;
        }
        (MINE_SIZE as u32 * self.arm).div_ceil(arm_ticks) as i32
    }

    /// Whether this mine is in its quarter-second blink for its team. The
    /// position spreads nearby mines out of phase without storing a timer.
    pub fn blinking(&self, tick: u64, ticks_per_second: u32) -> bool {
        let period = BLINK_SECONDS as u64 * ticks_per_second as u64;
        let hash = (self.x as u32 as u64 * 73_856_093)
            ^ (self.y as u32 as u64 * 19_349_663)
            ^ (self.owner_slot as u32 as u64 * 83_492_791);
        let phase = hash % period;
        self.armed() && (tick + phase) % period < (ticks_per_second / 4) as u64
    }
}

/// Whether the cell (x, y) lies in the Chebyshev square of radius `r` around
/// (cx, cy).
pub fn within_radius(cx: i32, cy: i32, r: i32, x: i32, y: i32) -> bool {
    (x - cx).abs() <= r && (y - cy).abs() <= r
}

/// The cell a tank occupies over a `side`x`side` square centred on (x, y).
pub fn within(x: i32, y: i32, side: i32, cell: (i32, i32)) -> bool {
    within_radius(x, y, side / 2, cell.0, cell.1)
}

/// The base's up-left interior corner, where its pickup mine waits.
pub fn pickup_spot(cx: i32, cy: i32) -> (i32, i32) {
    (cx - (BASE_HALF - 5), cy - (BASE_HALF - 5))
}
