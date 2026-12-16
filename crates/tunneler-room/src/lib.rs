//! Room and lobby state machine for the authoritative server. The match
//! simulation is deterministic and the layer never touches sockets, so it is
//! unit-testable; room codes, team shuffles and default seeds come from the
//! wall clock, tokens from the OS. The IO layer in `server.rs` drives it.

use std::collections::HashMap;

use tunneler_core::bot::{BotOverlay, Bots, Factory};
use tunneler_core::config::{
    Darkness, Driver, FriendlyFire, GameConfig, MapFamily, Rules, StainMode, Symmetry,
};
use tunneler_core::input::{BTN_FIRE, BTN_PLAYER};
use tunneler_core::rng::Pcg32;
use tunneler_core::shape::Dir;
use tunneler_core::sim::Match;
use tunneler_core::tank::NoClip;
use tunneler_core::tuning::TICKS_PER_SECOND;
use tunneler_core::world::Terrain;
use tunneler_proto::pb;

mod cheat;
mod import;
mod match_loop;
mod options;
mod roster;
mod sim_cheat;
#[cfg(test)]
mod tests;
mod token;
mod wire;
pub use import::import_error;
pub use sim_cheat::apply_cheat;
pub use wire::{deflate_snapshot, error, is_match_traffic, is_periodic_snapshot, kicked};

pub const MAX_TANKS: usize = 16;
/// Longest player name, in characters.
pub const MAX_NAME: usize = 12;
pub const MIN_TANKS: usize = 2;
/// The debug speed multiplier is carried in millionths, so ratios like 1/200
/// need no float on the wire.
pub const SPEED_SCALE: u32 = 1_000_000;
pub const MIN_SPEED: u32 = 5_000;
pub const MAX_SPEED: u32 = 64 * SPEED_SCALE;
/// A slot with no latency report.
pub const LATENCY_UNKNOWN: u32 = u32::MAX;
/// A tank that has not picked a colour: the client draws it from the team
/// palette. It is outside the palette the client knows.
pub const AUTO_COLOR: u32 = 0xff;
const HASH_INTERVAL: u64 = TICKS_PER_SECOND as u64;
const SNAPSHOT_EVERY: u64 = 5 * TICKS_PER_SECOND as u64;
/// How often the room tells the host every player's last reported latency.
const LATENCY_INTERVAL: u64 = TICKS_PER_SECOND as u64;
/// A client that has not reported for this long counts as not responding.
const LATENCY_STALE_MS: u64 = 3_000;
/// The between-round page holds the next round for 15 s, matching a local
/// match; a fire press from any player cuts a second off it.
pub const ROUND_HOLD_TICKS: u32 = 15 * TICKS_PER_SECOND;
const ROUND_SKIP_TICKS: u32 = TICKS_PER_SECOND;
const FIRE_BIT: u32 = BTN_FIRE as u32;
const LOBBY_GRACE_MS: u64 = 60_000;

pub use token::{normalize_code, now_nanos, random_room_code};

const WORLD_W: std::ops::RangeInclusive<i32> = 512..=2048;
const WORLD_H: std::ops::RangeInclusive<i32> = 384..=2048;

pub(crate) fn clamp_world(config: &mut GameConfig) {
    config.rules.world_w = config.rules.world_w.clamp(*WORLD_W.start(), *WORLD_W.end());
    config.rules.world_h = config.rules.world_h.clamp(*WORLD_H.start(), *WORLD_H.end());
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Lobby,
    Running,
}

#[derive(Clone)]
pub struct Player {
    pub id: u32,
    /// Name of each local tank, in local slot order.
    pub names: Vec<String>,
    pub ready: bool,
    pub connected: bool,
    pub token: String,
    /// Local tanks this client drives, claiming consecutive slots.
    pub locals: u32,
    /// Team of each local tank.
    pub teams: Vec<u32>,
    /// Render palette index of each local tank.
    pub colors: Vec<u32>,
    /// Stepped out of the running match to the lobby. It keeps its tanks, which
    /// stand still, and receives no match traffic until it rejoins.
    pub detached: bool,
    /// When a lobby player's socket dropped. Its seat is held until the grace
    /// period ends.
    gone_at: Option<u64>,
    /// The match ended while this player's socket was down.
    missed_match_end: bool,
}

/// One computer tank's seat: the team it plays for, the colour its owner picked
/// in the same palette encoding a player tank uses, and its name. An external
/// seat runs outside the room; any other seat is an in-process bot.
#[derive(Clone)]
struct Seat {
    team: u32,
    color: u32,
    name: String,
    driver: Driver,
    /// The catalog entry an external seat came from; empty for an in-process bot.
    source: String,
}

/// Who gets a message: the player the operation concerns, every connected
/// player, or one named player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recipients {
    Acting,
    All,
    One(u32),
}

#[derive(Default)]
pub struct Outcome(pub Vec<(Recipients, pb::ServerMessage)>);

impl Outcome {
    fn direct(msgs: Vec<pb::ServerMessage>) -> Self {
        Outcome(msgs.into_iter().map(|m| (Recipients::Acting, m)).collect())
    }

    fn broadcast_to_all(msg: pb::ServerMessage) -> Self {
        Outcome(vec![(Recipients::All, msg)])
    }

    fn acting(&mut self, msg: pb::ServerMessage) {
        self.0.push((Recipients::Acting, msg));
    }

    fn all(&mut self, msg: pb::ServerMessage) {
        self.0.push((Recipients::All, msg));
    }

    fn one(&mut self, id: u32, msg: pb::ServerMessage) {
        self.0.push((Recipients::One(id), msg));
    }
}

#[cfg(test)]
impl Outcome {
    fn to(&self, recipients: Recipients) -> Vec<&pb::ServerMessage> {
        self.0
            .iter()
            .filter(|(r, _)| *r == recipients)
            .map(|(_, m)| m)
            .collect()
    }

    pub(crate) fn to_acting(&self) -> Vec<&pb::ServerMessage> {
        self.to(Recipients::Acting)
    }

    pub(crate) fn to_all(&self) -> Vec<&pb::ServerMessage> {
        self.to(Recipients::All)
    }

    pub(crate) fn to_one(&self, id: u32) -> Vec<&pb::ServerMessage> {
        self.to(Recipients::One(id))
    }
}

/// What the running match tracks for one tank. The vector of these always has
/// one entry per tank in the sim.
#[derive(Clone, Default)]
struct SlotState {
    desired: u32,
    /// Stamped inputs waiting for their tick, sorted by tick.
    scheduled: Vec<(u64, u32)>,
    /// Fire state on the previous hold tick, so a held trigger skips once
    /// instead of every tick.
    held_fire: bool,
}

/// A player's reported latency in milliseconds, and when it arrived.
#[derive(Clone, Copy)]
struct Latency {
    ms: u32,
    interp: u32,
    jitter: u32,
    at: u64,
}

/// Everything that exists only while a match runs; ending the match drops it.
struct Running {
    sim: Match,
    ai: Bots,
    slots: Vec<SlotState>,
    paused: bool,
    /// A paused match whose pause overlay stays hidden.
    pause_silent: bool,
    /// Ticks left on the between-round page. The sim stands still while it
    /// counts; a client's fire press cuts a second off it.
    hold_ticks: u32,
    /// Debug simulation speed multiplier, in millionths.
    speed: u32,
    /// Debug switch: the AI tanks get no input while set.
    bots_frozen: bool,
    /// Team count frozen when the match started. A live join or bot add must
    /// stay inside the bases the map already has.
    teams: u32,
    /// Each player's latest reported game latency and when it arrived, by
    /// player id.
    latencies: HashMap<u32, Latency>,
    /// The latest overlay each outside seat asked the debug view to show.
    external_overlays: Vec<BotOverlay>,
}

impl Running {
    fn new(sim: Match, ai: Bots, teams: u32) -> Self {
        Running {
            slots: vec![SlotState::default(); sim.tanks.len()],
            sim,
            ai,
            paused: false,
            pause_silent: false,
            hold_ticks: 0,
            speed: SPEED_SCALE,
            bots_frozen: false,
            teams,
            latencies: HashMap::new(),
            external_overlays: Vec::new(),
        }
    }

    fn buttons(&self) -> Vec<u32> {
        self.slots.iter().map(|state| state.desired).collect()
    }

    fn insert_tank(&mut self, slot: usize, team: u8, color: u8) {
        self.slots.insert(slot, SlotState::default());
        self.sim.insert_tank(slot, team, color);
    }

    fn remove_tank(&mut self, slot: usize) {
        self.sim.remove_tank(slot);
        self.slots.remove(slot);
    }
}

pub struct Room {
    pub code: String,
    config: GameConfig,
    players: Vec<Player>,
    next_id: u32,
    running: Option<Running>,
    /// In-process AI tanks, in slot order. They follow every human tank.
    bots: Vec<Seat>,
    /// Tanks run outside the room, after the in-process ones. The server spawns
    /// them and feeds their inputs; the room only seats them.
    entrants: Vec<Seat>,
    /// Matches started so far, so a late message can tell it belongs to an
    /// earlier one.
    match_serial: u32,
    /// Host-chosen team count. `None` means one team per tank (free-for-all).
    teams: Option<u32>,
    /// Player id of the current host.
    host_id: Option<u32>,
    /// Token of a host that left, so it becomes host again when it returns.
    previous_host_token: Option<String>,
    /// Creates the in-process AI tanks; without it the room offers none.
    factory: Option<Factory>,
    /// Debug switch: broadcast the bots' plans about 9 times a second.
    bot_debug: bool,
    proboj: bool,
}

impl Room {
    pub fn new(code: String, config: GameConfig) -> Self {
        Self::with_proboj(code, config, false)
    }

    pub fn new_proboj(code: String, config: GameConfig) -> Self {
        Self::with_proboj(code, config, true)
    }

    fn with_proboj(code: String, config: GameConfig, proboj: bool) -> Self {
        Room {
            code,
            config,
            players: Vec::new(),
            next_id: 1,
            running: None,
            bots: Vec::new(),
            entrants: Vec::new(),
            match_serial: 0,
            teams: None,
            host_id: None,
            previous_host_token: None,
            factory: None,
            bot_debug: false,
            proboj,
        }
    }

    pub fn with_ai(mut self, factory: Option<Factory>) -> Self {
        self.factory = factory;
        self
    }

    pub fn phase(&self) -> Phase {
        if self.running.is_some() {
            Phase::Running
        } else {
            Phase::Lobby
        }
    }

    pub fn is_advancing(&self) -> bool {
        self.running
            .as_ref()
            .is_some_and(|run| !run.paused && (run.sim.over || run.hold_ticks == 0))
    }

    fn drivers(&self) -> Vec<Driver> {
        let humans = vec![Driver::Human; self.human_slots()];
        let seats = self
            .bots
            .iter()
            .chain(&self.entrants)
            .map(|seat| seat.driver);
        humans.into_iter().chain(seats).collect()
    }

    fn refresh_bots(&mut self) {
        let drivers = self.drivers();
        if let Some(run) = self.running.as_mut() {
            run.sim.config.drivers = drivers;
            run.ai = Bots::from_config(run.sim.config(), &run.sim, self.factory);
        }
    }

    /// The running match's debug speed multiplier, in millionths.
    pub fn speed(&self) -> u32 {
        self.running.as_ref().map_or(SPEED_SCALE, |run| run.speed)
    }

    pub fn players(&self) -> &[Player] {
        &self.players
    }

    pub fn is_empty(&self) -> bool {
        self.players.iter().all(|p| !p.connected)
    }

    /// Human tanks in the room, across every player.
    fn human_slots(&self) -> usize {
        self.players.iter().map(|p| p.locals as usize).sum()
    }

    /// Tanks that would take part if the match started now.
    fn live_slots(&self) -> usize {
        let humans: usize = self
            .players
            .iter()
            .filter(|p| p.connected)
            .map(|p| p.locals as usize)
            .sum();
        humans + self.bots.len() + self.entrants.len()
    }

    /// Total tanks in the room, human and computer, including seats held for a
    /// reconnect.
    pub fn slot_count(&self) -> usize {
        self.human_slots() + self.bots.len() + self.entrants.len()
    }

    /// The in-process AI slots.
    pub fn bot_slots(&self) -> Vec<u8> {
        let first = self.human_slots();
        (first..first + self.bots.len()).map(|s| s as u8).collect()
    }

    /// The outside seats as (slot, name, catalog source), in seat order.
    pub fn external_seats(&self) -> Vec<(usize, String, String)> {
        let first = self.human_slots() + self.bots.len();
        self.entrants
            .iter()
            .enumerate()
            .map(|(index, seat)| (first + index, seat.name.clone(), seat.source.clone()))
            .collect()
    }

    /// The catalog source of each outside seat, in seat order.
    pub fn external_sources(&self) -> Vec<String> {
        self.entrants
            .iter()
            .map(|seat| seat.source.clone())
            .collect()
    }

    /// Every tank's name in slot order: players, then built-in bots, then outside
    /// entrants.
    pub fn slot_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .players
            .iter()
            .flat_map(|player| player.names.iter().cloned())
            .collect();
        names.extend(self.bots.iter().map(|seat| seat.name.clone()));
        names.extend(self.entrants.iter().map(|seat| seat.name.clone()));
        names
    }

    pub fn match_serial(&self) -> u32 {
        self.match_serial
    }

    pub fn sim(&self) -> Option<&Match> {
        self.running.as_ref().map(|run| &run.sim)
    }

    /// Whether the next tick starts a new outside-bot turn. The caller sends one
    /// view per seat and applies the replies for the following ticks.
    pub fn external_turn_due(&self, ticks_per_turn: u32) -> bool {
        self.running.as_ref().is_some_and(|run| {
            !run.paused && !run.bots_frozen && Self::outside_turn_due(run, ticks_per_turn)
        })
    }

    /// [`Room::external_turn_due`] while the host steps a paused match.
    pub fn external_step_due(&self, ticks_per_turn: u32) -> bool {
        self.running
            .as_ref()
            .is_some_and(|run| !run.bots_frozen && Self::outside_turn_due(run, ticks_per_turn))
    }

    fn outside_turn_due(run: &Running, ticks_per_turn: u32) -> bool {
        run.hold_ticks == 0
            && run.sim.round_end == 0
            && run.sim.tick.is_multiple_of(ticks_per_turn.max(1) as u64)
    }

    /// The buttons an outside seat holds for the coming turn.
    pub fn set_external_input(&mut self, index: usize, buttons: u8) {
        let slot = self.human_slots() + self.bots.len() + index;
        if let Some(state) = self
            .running
            .as_mut()
            .and_then(|run| run.slots.get_mut(slot))
        {
            state.desired = buttons as u32;
        }
    }

    /// The overlay an outside seat wants the debug view to show, in its
    /// base-relative frame.
    pub fn set_external_overlay(&mut self, index: usize, overlay: BotOverlay) {
        let Some(run) = self.running.as_mut() else {
            return;
        };
        if run.external_overlays.len() <= index {
            run.external_overlays
                .resize_with(index + 1, BotOverlay::default);
        }
        run.external_overlays[index] = overlay;
    }

    /// How many teams the match is split into: the host's choice, or one per
    /// tank (a free-for-all) until the host picks.
    pub fn team_count(&self) -> u32 {
        self.teams
            .unwrap_or_else(|| self.live_slots() as u32)
            .max(MIN_TANKS as u32)
    }

    fn can_start(&self) -> bool {
        self.live_slots() >= MIN_TANKS && self.team_count() as usize <= self.live_slots()
    }

    /// The team count a running match uses. It stays frozen until the match
    /// ends, so a live join cannot ask for a base the map never carved.
    fn active_teams(&self) -> u32 {
        self.running
            .as_ref()
            .map_or_else(|| self.team_count(), |run| run.teams)
    }

    fn active_join_teams(&self) -> Option<u32> {
        match &self.running {
            Some(run) => Some(run.teams),
            None => self.teams,
        }
    }

    fn end_match(&mut self) {
        self.running = None;
        self.match_serial += 1;
    }

    /// The first slot and tank count owned by `id`.
    fn slots_of(&self, id: u32) -> Option<(usize, usize)> {
        let mut slot = 0;
        for p in &self.players {
            if p.id == id {
                return Some((slot, p.locals as usize));
            }
            slot += p.locals as usize;
        }
        None
    }

    /// Record a player's measured game latency. `LATENCY_UNKNOWN` clears it.
    fn report_latency(&mut self, id: u32, ms: u32, interp: u32, jitter: u32) {
        let Some(run) = self.running.as_mut() else {
            return;
        };
        if ms == LATENCY_UNKNOWN {
            run.latencies.remove(&id);
        } else {
            let at = now_nanos();
            run.latencies.insert(
                id,
                Latency {
                    ms,
                    interp,
                    jitter,
                    at,
                },
            );
        }
    }

    /// Route one client message to the room operation it names.
    pub fn handle(&mut self, id: u32, msg: &pb::ClientMessage) -> Outcome {
        match &msg.kind {
            Some(pb::client_message::Kind::Ready(r)) => self.set_ready(id, r.ready),
            Some(pb::client_message::Kind::Configure(c)) => {
                self.configure(id, c.player, &c.teams, &c.colors)
            }
            Some(pb::client_message::Kind::SetTeams(t)) => self.set_team_count(id, t.teams),
            Some(pb::client_message::Kind::SetBots(b)) => self.set_bots(id, b.bots),
            Some(pb::client_message::Kind::ConfigureBot(c)) => {
                self.configure_bot(id, c.index, c.team, c.color)
            }
            Some(pb::client_message::Kind::RandomizeTeams(_)) => self.randomize_teams(id),
            Some(pb::client_message::Kind::SetOptions(o)) => o
                .options
                .as_ref()
                .map_or_else(Outcome::default, |o| self.set_options(id, o)),
            Some(pb::client_message::Kind::SetLocals(l)) => self.set_locals(id, l.locals),
            Some(pb::client_message::Kind::SetName(n)) => {
                self.set_name(id, n.player, n.slot, &n.name)
            }
            Some(pb::client_message::Kind::SetHost(h)) => self.set_host(id, h.id),
            Some(pb::client_message::Kind::StartMatch(_)) => self.start_match(id),
            Some(pb::client_message::Kind::Input(i)) => {
                self.set_input_at(id, &i.buttons, i.tick);
                Outcome::default()
            }
            Some(pb::client_message::Kind::LatencyReport(r)) => {
                self.report_latency(id, r.ms, r.interp, r.jitter);
                Outcome::default()
            }
            Some(pb::client_message::Kind::Resync(_)) => self.resync(id),
            Some(pb::client_message::Kind::Pause(p)) => self.set_paused(id, p.paused, p.silent),
            Some(pb::client_message::Kind::Cheat(c)) => self.cheat(id, c),
            Some(pb::client_message::Kind::SetMatch(m)) => self.set_match(id, m.in_match),
            Some(pb::client_message::Kind::StopMatch(_)) => self.stop_match(id),
            Some(pb::client_message::Kind::SkipHold(_)) => self.skip_hold(id),
            // A browser-hosted room has no catalog, so every requested seat is
            // one of the in-process bots.
            Some(pb::client_message::Kind::SetEntrants(e)) => {
                let goodboy = e.names.iter().filter(|name| *name == "goodboy").count() as u32;
                self.set_seats(id, goodboy, &[])
            }
            Some(pb::client_message::Kind::RoomMoved(m)) => self.room_moved(id, m),
            _ => Outcome::default(),
        }
    }

    /// The current host: chosen on the first join, reassigned when a host
    /// leaves, reclaimed when it returns, and appointable by the host.
    pub fn host(&self) -> Option<u32> {
        self.host_id
    }

    /// Whether `id` is the host and the room is in the lobby: the gate most
    /// host-only lobby edits share.
    fn host_in_lobby(&self, id: u32) -> bool {
        self.running.is_none() && self.host() == Some(id)
    }

    /// The outcome every lobby edit ends with: start the match if everyone is
    /// ready, and show the updated lobby to all.
    fn lobby_update(&mut self) -> Outcome {
        let mut out = self.ready_check();
        out.all(self.lobby_message());
        out
    }
}
