pub const PAD: usize = 4;
pub const SCALE: u64 = 1000;
/// Ticks in one bot turn.
pub const TICKS_PER_TURN: u64 = 4;
/// Raw energy at a full tank.
pub const ENERGY_MAX: u64 = 114_000;
pub const FREE_TIME: u64 = 4;
pub const DIG_TIME: u64 = 12;
pub const FREE_ENERGY: u64 = 40;
pub const DIG_ENERGY: u64 = 100;
pub const FAST_DIG_ENERGY: u64 = 340;
pub const BLOCK: usize = 64;
pub const STRIDE: usize = 3;
/// Prices whose block rows stay cached by default. Two covers a bot that
/// alternates the free and urgent routes.
pub const DEFAULT_MAX_PRICES: usize = 2;

pub const DIRS: [(i32, i32); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];

pub(crate) type Cost = u32;
pub(crate) const INF: Cost = Cost::MAX / 2;

/// Converts planner ticks to whole bot turns, rounded up.
pub fn turns(ticks: u64) -> u64 {
    ticks.div_ceil(TICKS_PER_TURN)
}

/// Converts raw planner energy to the protocol's `0..1000` scale.
pub fn normalized_energy(energy: u64) -> u64 {
    energy * 1000 / ENERGY_MAX
}

/// Maps a unit step to its index in `DIRS`, or `None` for a non-unit step.
pub fn dir_index(dx: i32, dy: i32) -> Option<usize> {
    Some(match (dx, dy) {
        (0, -1) => 0,
        (1, -1) => 1,
        (1, 0) => 2,
        (1, 1) => 3,
        (0, 1) => 4,
        (-1, 1) => 5,
        (-1, 0) => 6,
        (-1, -1) => 7,
        _ => return None,
    })
}
