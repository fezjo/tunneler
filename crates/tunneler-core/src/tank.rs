use std::collections::VecDeque;

use crate::input::{normalize, Reconstructor, BTN_RETIRED};
use crate::shape::{shape, Dir};
use crate::tuning::{ENERGY_MAX, SHIELD_MAX, TICKS_PER_SECOND};

pub const INPUT_FILTER_K: usize = 4;

/// The cheat's movement multiplier range.
pub const SPEED_MIN: i32 = 1;
pub const SPEED_MAX: i32 = 8;

/// Ticks a freshly turned tank holds still before it may move, so a short tap
/// only rotates it. ~67 ms, so it tracks the tick rate.
pub const TURN_GRACE_TICKS: u32 = (67 * TICKS_PER_SECOND + 500) / 1000;

#[derive(Clone)]
pub struct Tank {
    pub team: u8,
    pub x: i32,
    pub y: i32,
    pub dir: Dir,

    pub energy: i32,
    pub shield: i32,
    pub alive: bool,

    pub buttons: u8,
    /// Skip the DOS input filter: bots send whole decisions, not keys.
    direct: bool,
    pub requested: Option<Dir>,
    pub turn_grace: u32,
    /// Fixed-point pixels banked toward the next one-pixel move.
    pub move_acc: i32,

    pub fire_cooldown: u32,
    /// Carrying a pickup mine: the tank cannot shoot until it plants it.
    pub has_mine: bool,
    /// The base the carried mine came from, which it cannot be planted near.
    /// A cheat-given mine has none and goes anywhere.
    pub mine_base: Option<(i32, i32)>,

    /// Where this tank returns when it respawns, fixed when the round places it.
    pub spawn: (i32, i32),
    /// Ticks left until this dead tank respawns, or 0 when it stays down.
    pub respawn_timer: u32,
    /// Ticks left of respawn invulnerability, or 0 when damage lands.
    pub invulnerable_ticks: u32,

    /// Ticks homebase damage has banked while sitting in the tank's own base.
    pub camp: u32,
    /// Ticks spent outside the base since the last tick inside it.
    pub away: u32,
    /// Ticks left of the "camp meter cleared" flash.
    pub camp_cleared: u32,

    /// DOS frames left of the current low-energy static burst.
    pub static_timer: i32,
    /// Found the hidden word: tracks and score card turn rainbow.
    pub rainbow: bool,
    /// Entered an enemy base at least once this match.
    pub visited_enemy_base: bool,

    /// Cheat: the tank never takes damage.
    pub god: bool,
    /// Cheat: how the tank ignores terrain and other tanks.
    pub no_clip: NoClip,
    /// Cheat: fire plants a mine instead of shooting.
    pub unlimited_mines: bool,
    /// Cheat: this tank's pane reveals every mine.
    pub reveal_mines: bool,
    /// Cheat: this tank moves and digs this many times faster.
    pub speed: i32,

    pub stats: Stats,

    filter: Reconstructor,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoClip {
    #[default]
    Off,
    /// Pass through everything and clear the dirt under the tank.
    Dig,
    /// Pass through everything and leave the terrain untouched.
    Ghost,
}

impl NoClip {
    pub fn collides(self) -> bool {
        self == NoClip::Off
    }

    pub fn digs(self) -> bool {
        self != NoClip::Ghost
    }

    pub fn code(self) -> u8 {
        match self {
            NoClip::Off => 0,
            NoClip::Dig => 1,
            NoClip::Ghost => 2,
        }
    }

    pub fn from_code(code: u8) -> NoClip {
        match code {
            1 => NoClip::Dig,
            2 => NoClip::Ghost,
            _ => NoClip::Off,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Stat {
    ShotsFired,
    ShotsHit,
    Tunnel,
    Distance,
    Kills,
    Assists,
    Deaths,
    MinesPlanted,
    MineHits,
    MineTriggers,
}

/// One set of stat counters: cumulative on a tank, or one round's totals.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Stats(pub [u32; Stats::COUNT]);

impl Stats {
    pub const COUNT: usize = 10;

    /// Names of the counters, in `Stat` order.
    pub const NAMES: [&'static str; Stats::COUNT] = [
        "shots",
        "hits",
        "tunnel",
        "moved",
        "kills",
        "assists",
        "deaths",
        "mines",
        "mineHits",
        "mineTriggers",
    ];

    pub fn diff(self, base: Stats) -> Stats {
        Stats(std::array::from_fn(|i| self.0[i] - base.0[i]))
    }

    pub fn values(self) -> [i32; Stats::COUNT] {
        self.0.map(|v| v as i32)
    }
}

impl std::ops::Index<Stat> for Stats {
    type Output = u32;
    fn index(&self, stat: Stat) -> &u32 {
        &self.0[stat as usize]
    }
}

impl std::ops::IndexMut<Stat> for Stats {
    fn index_mut(&mut self, stat: Stat) -> &mut u32 {
        &mut self.0[stat as usize]
    }
}

impl Tank {
    pub fn new(team: u8) -> Self {
        Tank {
            team,
            x: 0,
            y: 0,
            dir: Dir::N,
            energy: ENERGY_MAX,
            shield: SHIELD_MAX,
            alive: true,
            god: false,
            no_clip: NoClip::Off,
            unlimited_mines: false,
            reveal_mines: false,
            speed: 1,
            buttons: 0,
            direct: false,
            fire_cooldown: 0,
            stats: Stats::default(),
            has_mine: false,
            mine_base: None,
            requested: None,
            turn_grace: 0,
            spawn: (0, 0),
            respawn_timer: 0,
            invulnerable_ticks: 0,
            move_acc: 0,
            static_timer: 0,
            camp: 0,
            away: 0,
            camp_cleared: 0,
            rainbow: false,
            visited_enemy_base: false,
            filter: Reconstructor::new(INPUT_FILTER_K),
        }
    }

    pub fn reset(&mut self, x: i32, y: i32, dir: Dir) {
        self.spawn = (x, y);
        self.revive(x, y, dir);
    }

    /// Whether the tank's sprite covers the cell `(x, y)`.
    pub fn covers(&self, x: i32, y: i32) -> bool {
        shape(self.dir).covers(x - self.x, y - self.y)
    }

    /// Brings a full tank back at (x, y) facing `dir`, leaving its respawn point
    /// where the round fixed it.
    pub fn revive(&mut self, x: i32, y: i32, dir: Dir) {
        self.x = x;
        self.y = y;
        self.dir = dir;
        self.energy = ENERGY_MAX;
        self.shield = SHIELD_MAX;
        self.alive = true;
        self.fire_cooldown = 0;
        self.requested = None;
        self.turn_grace = 0;
        self.respawn_timer = 0;
        self.invulnerable_ticks = 0;
        self.move_acc = 0;
        self.static_timer = 0;
        self.has_mine = false;
        self.mine_base = None;
        self.camp = 0;
        self.away = 0;
        self.camp_cleared = 0;
    }

    pub fn set_buttons(&mut self, buttons: u8) {
        self.buttons = buttons;
        self.direct = false;
    }

    pub fn set_buttons_direct(&mut self, buttons: u8) {
        self.buttons = buttons;
        self.direct = true;
    }

    /// Whether the seat driving this tank has left the match.
    pub fn retired(&self) -> bool {
        self.buttons & BTN_RETIRED != 0
    }

    pub fn protected(&self) -> bool {
        self.god || self.invulnerable_ticks > 0
    }

    /// Whether this tank's input skips the DOS key filter, so it gets one bot
    /// frame of turn grace instead of the human tap grace.
    pub(crate) fn direct(&self) -> bool {
        self.direct
    }

    pub fn refill(&mut self) {
        self.energy = ENERGY_MAX;
        self.shield = SHIELD_MAX;
    }

    pub(crate) fn input_raw(&self) -> &VecDeque<Option<Dir>> {
        self.filter.raw()
    }

    pub(crate) fn set_input_raw(&mut self, raw: VecDeque<Option<Dir>>) {
        self.filter.set_raw(raw);
    }

    /// Reconstructed movement direction for this tick, or `None` when stopped.
    pub fn next_dir(&mut self) -> Option<Dir> {
        if self.direct {
            return normalize(self.buttons);
        }
        self.filter.push(normalize(self.buttons))
    }
}
