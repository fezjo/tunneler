use crate::config::{FriendlyFire, GameConfig, Rules, StainMode};
use crate::input::BTN_FIRE;
use crate::map;
use crate::mine::{self, Mine, Pickup};
use crate::projectile::{distance, Bullet, Particle, FIXED};
use crate::rng::Pcg32;
use crate::shape::{overlaps, shape, Dir, Pixel};
use crate::sound::{self, Song};
use crate::tank::{NoClip, Stat, Stats, Tank, SPEED_MAX, SPEED_MIN, TURN_GRACE_TICKS};
use crate::tuning::*;
use crate::world::{Terrain, World};

mod cheat;
mod combat;
mod effects;
mod energy;
mod mines;
mod movement;
mod options;
mod paint;
mod predict;
mod roster;
mod round;
mod snapshot;

/// DOS recharges within `distance < 0xf` (`DC_FINDINGS` → Base recharge), which
/// for these offsets is the Chebyshev square `max(|dx|, |dy|) <= 14` — 2 px
/// inside the base interior. The wall half-size is separate (`map::BASE_HALF`).
pub const BASE_RECHARGE_RADIUS: i32 = 14;
/// Camping counts within a Chebyshev ±19 square, 2 px past the wall. Only
/// `BASE_RECHARGE_RADIUS` recharges, so the ±15..19 ring gets the worst of both:
/// no recharge, and the camp meter still fills.
pub const BASE_CAMP_RADIUS: i32 = 19;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Idle,
    Moved,
    Dug,
}

pub use paint::Paint;

/// A credited kill in the current round, for the client-side replay recorder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KillEvent {
    pub tick: u64,
    pub killer: usize,
    pub victim: usize,
    pub mine: bool,
}

#[derive(Clone, Copy)]
pub struct TankPose {
    pub x: i32,
    pub y: i32,
    pub dir: Dir,
    pub alive: bool,
}

impl TankPose {
    fn of(tank: &Tank) -> Self {
        TankPose {
            x: tank.x,
            y: tank.y,
            dir: tank.dir,
            alive: tank.alive,
        }
    }

    fn ring(tank: &Tank) -> [TankPose; MAX_LAG_TICKS] {
        [TankPose::of(tank); MAX_LAG_TICKS]
    }
}

/// The longest rewind the server keeps for lag compensation. At 72 Hz this is
/// about 0.22 s.
pub const MAX_LAG_TICKS: usize = 16;

pub(crate) fn ring_index(tick: u64, ticks_ago: usize) -> usize {
    ((tick - ticks_ago as u64) % MAX_LAG_TICKS as u64) as usize
}

#[derive(Clone)]
pub struct Match {
    pub config: GameConfig,
    pub world: World,
    pub base_centers: Vec<(i32, i32)>,
    pub spawn_dirs: Vec<Dir>,
    /// Top-left of the hidden word in the dirt, when the map has one.
    pub egg: Option<(i32, i32)>,
    /// The cells where each painted bridge meets its banks.
    pub bridge_landings: Vec<(i32, i32)>,
    /// Cheat-painted terrain, replayed over the generated map on restore.
    pub(crate) painted: Vec<Paint>,
    /// Bumped whenever the terrain the bots' clearance masks are built from
    /// changes: a remap, a cheat paint or a restored snapshot. Digging only
    /// turns dirt to empty, so it never bumps this.
    pub(crate) terrain_revision: u32,
    /// Every dirt-to-empty cell since the match began, oldest first. A consumer
    /// keeps its own cursor into this list and resets it when
    /// `terrain_revision` changes.
    pub(crate) dug_cells: Vec<(i32, i32)>,
    /// Per tank, its pose at the end of each of the last ticks, for lag
    /// compensation. The pose of tick `t` lives at `t % MAX_LAG_TICKS`.
    pub(crate) history: Vec<[TankPose; MAX_LAG_TICKS]>,
    /// How many of the latest ticks the history holds.
    pub(crate) history_len: usize,
    /// How many ticks of history each shooter's hit check rewinds.
    lag: Vec<u8>,
    pub tanks: Vec<Tank>,
    pub bullets: Vec<Bullet>,
    pub particles: Vec<Particle>,
    /// Loose mines waiting in the base corners.
    pub pickups: Vec<Pickup>,
    /// Mines planted in the dirt.
    pub mines: Vec<Mine>,
    /// How many live fragments sit on each world cell, so the footprint reads a
    /// cell in one step instead of scanning the whole fragment list per pixel.
    fragment_count: Vec<u16>,
    /// Whether the fragment mask changed since the last predicted-copy sync.
    pub(crate) fragments_dirty: bool,
    pub rng: Pcg32,
    pub tuning: Tuning,
    pub tick: u64,
    pub round: u32,
    pub round_wins: Vec<u32>,
    /// Respawns each team may still spend this round, indexed by team.
    pub respawns_left: Vec<u32>,
    pub round_end: u32,
    pub over: bool,
    pub unlimited_shots: bool,
    pub song: Song,
    /// Cumulative counters snapshotted when the current round started, so the
    /// finished round's totals are `tank - round_start`.
    pub(crate) round_start: Vec<Stats>,
    /// The round just finished, frozen at `end_round`.
    pub last_round: Vec<Stats>,
    /// Whether each tank's team won the round just finished, frozen with it.
    pub(crate) last_round_won: Vec<bool>,
    /// Credited kills since the current round began.
    pub kill_events: Vec<KillEvent>,
    /// Shield damage each tank dealt to each other tank this life, indexed by
    /// `attacker * tanks.len() + victim`.
    pub(crate) damage: Vec<u32>,
    /// Capped shield damage credited to each attacker per victim this life,
    /// indexed like `damage`.
    pub damage_credit: Vec<u32>,
    /// Credited damage banked by earlier respawns and rounds, indexed like
    /// `damage`.
    pub damage_banked: Vec<u32>,
    /// Last tick a shot removed shield.
    pub last_shot_tick: u64,
}

impl Match {
    pub fn new(mut config: GameConfig) -> Self {
        config.teams = config.teams.clamp(1, crate::world::MAX_TEAMS as u32);
        if !config.team_of_tank.is_empty() {
            let last = config.teams as u8 - 1;
            for team in &mut config.team_of_tank {
                *team = (*team).min(last);
            }
        }
        let mut rng = Pcg32::new(config.rules.seed);
        let layout = map::generate(&config, &mut rng);
        let teams: Vec<u8> = if config.team_of_tank.is_empty() {
            (0..config.teams as u8).collect()
        } else {
            config.team_of_tank.clone()
        };
        config.team_of_tank = teams.clone();
        config.colors.resize(teams.len(), 0);
        let tanks: Vec<Tank> = teams.into_iter().map(Tank::new).collect();
        let n = tanks.len();
        let mut m = Match {
            rng,
            round_wins: vec![0; config.teams as usize],
            respawns_left: vec![0; config.teams as usize],
            config,
            world: layout.world,
            base_centers: layout.base_centers,
            spawn_dirs: layout.spawn_dirs,
            egg: layout.egg,
            bridge_landings: layout.bridge_landings,
            painted: Vec::new(),
            terrain_revision: 0,
            dug_cells: Vec::new(),
            history: tanks.iter().map(TankPose::ring).collect(),
            history_len: 0,
            lag: vec![0; n],
            tanks,
            bullets: Vec::new(),
            particles: Vec::new(),
            pickups: Vec::new(),
            mines: Vec::new(),
            fragment_count: Vec::new(),
            fragments_dirty: false,
            tuning: Tuning::default(),
            tick: 0,
            round: 0,
            round_end: 0,
            over: false,
            unlimited_shots: false,
            song: Song::new(),
            round_start: vec![Stats::default(); n],
            last_round: vec![Stats::default(); n],
            last_round_won: vec![false; n],
            kill_events: Vec::new(),
            damage: vec![0; n * n],
            damage_credit: vec![0; n * n],
            damage_banked: vec![0; n * n],
            last_shot_tick: 0,
        };
        m.reset_round();
        m
    }

    pub fn set_input(&mut self, slot: usize, buttons: u8) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.set_buttons(buttons);
        }
    }

    /// Set how many ticks this shooter's hit checks rewind. The server derives
    /// it from the shooter's reported latency; local play leaves it at zero. A
    /// predicted client copy keeps the lag of the confirmed state it follows.
    pub fn set_lag(&mut self, slot: usize, ticks: u8) {
        if let Some(lag) = self.lag.get_mut(slot) {
            *lag = ticks.min(MAX_LAG_TICKS as u8);
        }
    }

    pub fn lag_ticks(&self, slot: usize) -> u8 {
        self.lag[slot]
    }

    pub(crate) fn clear_history(&mut self) {
        self.history_len = 0;
    }

    fn push_history(&mut self) {
        let slot = ring_index(self.tick, 0);
        for (ring, tank) in self.history.iter_mut().zip(&self.tanks) {
            ring[slot] = TankPose::of(tank);
        }
        self.history_len = (self.history_len + 1).min(MAX_LAG_TICKS);
    }

    /// How many ticks this shooter's hit check rewinds, when it has a rewind.
    fn rewind_of(&self, owner: usize) -> Option<usize> {
        let lag = self.lag[owner] as usize;
        (lag != 0 && lag <= self.history_len).then_some(lag)
    }

    /// Tank `j` as it was `rewind` ticks ago.
    fn pose_at(&self, j: usize, rewind: Option<usize>) -> Option<&TankPose> {
        let slot = ring_index(self.tick, rewind?);
        self.history.get(j).map(|ring| &ring[slot])
    }

    /// Input from a script or bot, which bypasses the DOS key filter so a
    /// decision applies on the tick it is sent.
    pub fn set_input_direct(&mut self, slot: usize, buttons: u8) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.set_buttons_direct(buttons);
        }
    }

    pub fn config(&self) -> &GameConfig {
        &self.config
    }

    pub fn dug_cells(&self) -> &[(i32, i32)] {
        &self.dug_cells
    }

    pub fn terrain_revision(&self) -> u32 {
        self.terrain_revision
    }

    pub fn damage_credit(&self, attacker: usize, victim: usize) -> u32 {
        self.damage_credit[attacker * self.tanks.len() + victim]
    }

    pub fn damage_score(&self, attacker: usize, victim: usize) -> u32 {
        let cell = attacker * self.tanks.len() + victim;
        self.damage_banked[cell] + self.damage_credit[cell]
    }

    /// Whether the tank's sprite clears terrain and every other tank it does
    /// not already overlap while facing `dir` at its current cell, so it may
    /// turn in place.
    pub fn can_face(&self, slot: usize, dir: Dir) -> bool {
        self.fits(slot, dir)
    }

    /// Whether one step along `dir` keeps the tank's sprite clear of terrain
    /// and every other tank it does not already overlap.
    pub fn can_step(&self, slot: usize, dir: Dir) -> bool {
        let (dx, dy) = dir.delta();
        let tank = &self.tanks[slot];
        !self.movement_blocked(slot, tank.x + dx, tank.y + dy, dir)
    }

    pub fn step(&mut self) {
        self.song.events.clear();
        if self.over && self.round_end == 0 {
            return;
        }
        let ending = self.round_end > 0;
        let dos_frame = self.dos_frame_due();
        if !ending {
            self.tick_respawns();
        }
        for i in 0..self.tanks.len() {
            if !self.tanks[i].alive {
                continue;
            }
            let action = self.tick_tank(i, dos_frame);
            if self.apply_energy(i, action) {
                self.kill(i);
            } else {
                self.tick_fire(i);
            }
            self.tick_static(i, dos_frame);
        }
        self.tick_bullets();
        self.tick_fragments(dos_frame);
        self.tick_mines();
        self.song
            .tick(1_000_000 / self.tuning.ticks_per_second as u64);
        self.push_history();
        self.tick += 1;
        if ending {
            self.round_end -= 1;
            if self.round_end == 0 && !self.over {
                self.reset_round();
            }
        } else if self.round_decided() {
            self.end_round();
        }
    }

    /// A round is decided once someone is out and at most one team still counts.
    /// A team counts while it has a live tank or a respawn on the way, so a
    /// death that a respawn answers does not end the round.
    fn round_decided(&self) -> bool {
        self.tanks.iter().any(|t| !t.alive) && self.contending_teams().count_ones() <= 1
    }

    /// Teams still in the round: one with a live tank, or with a dead tank whose
    /// respawn is pending.
    fn contending_teams(&self) -> u32 {
        self.tanks.iter().fold(0, |mask, t| {
            if t.alive || t.respawn_timer > 0 {
                mask | (1 << t.team)
            } else {
                mask
            }
        })
    }

    /// Whether a DOS frame boundary falls on this tick, so the fragment pool
    /// advances `DOS_FRAMES_PER_SECOND` times a second, not once per sim tick.
    fn dos_frame_due(&self) -> bool {
        let ticks = self.tick;
        let dos = self.tuning.dos_frames_per_second as u64;
        let tps = self.tuning.ticks_per_second as u64;
        ticks * dos / tps != (ticks + 1) * dos / tps
    }
}

#[cfg(test)]
mod tests;
