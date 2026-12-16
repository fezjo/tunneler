use std::{collections::BTreeMap, sync::Arc};

use tunneler_core::bot::{Bots, Factory};
use tunneler_core::config::GameConfig;
use tunneler_core::input::{BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP};
use tunneler_core::map::BASE_HALF;
use tunneler_core::mine::MINE_SIZE;
use tunneler_core::projectile::SUBPIXEL;
use tunneler_core::shape::{shape, Dir};
use tunneler_core::sim::{Match, BASE_CAMP_RADIUS, BASE_RECHARGE_RADIUS};
use tunneler_core::sound::SoundEvent;
use tunneler_core::tank::Stats;
use tunneler_core::tuning::{
    Tuning, BULLET_PX_PER_DOS_FRAME, DEATH_LIVES, DOS_FRAMES_PER_SECOND, ENERGY_MAX,
    HOMEBASE_DRAIN_SECONDS, HOMEBASE_ENERGY_FLOOR, HOMEBASE_SHIELD_FLOOR, IMPACT_FRAGMENTS,
    IMPACT_LIFE, MAX_SHOTS, MOVE_PX_PER_SECOND, SHIELD_MAX, SHOT_DAMAGE, TICKS_PER_SECOND,
};
use tunneler_core::world::{Terrain, World, BASE_CODE};
use tunneler_proto::{
    config_from_bytes, decode_cheat, decode_client, decode_config, encode, pb, rules_from_bytes,
};
use tunneler_room::{
    deflate_snapshot, is_match_traffic, is_periodic_snapshot, Outcome, Recipients, Room,
    AUTO_COLOR, LATENCY_UNKNOWN, MAX_NAME, MAX_SPEED, MAX_TANKS, MIN_SPEED, ROUND_HOLD_TICKS,
    SPEED_SCALE,
};
use wasm_bindgen::prelude::*;

#[cfg(feature = "ai")]
const AI: Option<Factory> = Some(tunneler_goodboy::brain);
#[cfg(not(feature = "ai"))]
const AI: Option<Factory> = None;

#[cfg(target_arch = "wasm32")]
thread_local! {
    static PERFORMANCE: std::cell::RefCell<Option<(JsValue, js_sys::Function)>> =
        const { std::cell::RefCell::new(None) };
}

#[cfg(target_arch = "wasm32")]
fn now_us() -> u64 {
    PERFORMANCE.with_borrow_mut(|slot| {
        if slot.is_none() {
            let performance = js_sys::Reflect::get(&js_sys::global(), &"performance".into()).ok();
            let now = performance
                .as_ref()
                .and_then(|performance| js_sys::Reflect::get(performance, &"now".into()).ok())
                .and_then(|now| now.dyn_into().ok());
            if let (Some(performance), Some(now)) = (performance, now) {
                *slot = Some((performance, now));
            }
        }
        let Some((performance, now)) = slot.as_ref() else {
            return 0;
        };
        now.call0(performance)
            .ok()
            .and_then(|value| value.as_f64())
            .map_or(0, |ms| (ms * 1000.0) as u64)
    })
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
fn install_clock() {
    tunneler_core::clock::set_clock(now_us);
}

fn map_differs(a: &GameConfig, b: &GameConfig) -> bool {
    a.teams != b.teams || a.rules.map_differs(&b.rules)
}

/// Why a wire `Config` cannot start a match, or nothing when it can.
#[wasm_bindgen]
pub fn import_error(config: &[u8]) -> Option<String> {
    match decode_config(config) {
        Ok(config) => tunneler_room::import_error(&config).map(str::to_string),
        Err(e) => Some(e.to_string()),
    }
}

fn flat<const N: usize>(rows: impl IntoIterator<Item = [i32; N]>) -> Vec<i32> {
    rows.into_iter().flatten().collect()
}

/// The wire layouts and the core constants the client reads, as JSON.
#[wasm_bindgen]
pub fn layout() -> String {
    let tank = ["x", "y", "dir", "team", "alive", "energy", "shield"];
    let terrain = [
        ("empty", Terrain::Empty),
        ("dirtLight", Terrain::DirtLight),
        ("dirtDark", Terrain::DirtDark),
        ("rock", Terrain::Rock),
        ("border", Terrain::Border),
        ("waterPuddle", Terrain::WaterPuddle),
        ("waterLake", Terrain::WaterLake),
        ("waterRiver", Terrain::WaterRiver),
        ("lavaPuddle", Terrain::LavaPuddle),
        ("lavaLake", Terrain::LavaLake),
        ("lavaRiver", Terrain::LavaRiver),
    ]
    .map(|(name, terrain)| (name, terrain.code()));
    let tuning = Tuning::default();
    let sim = [
        ("ticksPerSecond", i64::from(TICKS_PER_SECOND)),
        ("dosFramesPerSecond", i64::from(DOS_FRAMES_PER_SECOND)),
        ("energyMax", i64::from(ENERGY_MAX)),
        ("shieldMax", i64::from(SHIELD_MAX)),
        ("shotDamage", i64::from(SHOT_DAMAGE)),
        ("energyRechargeOwn", i64::from(tuning.energy_recharge_own)),
        ("energyDrainIdle", i64::from(tuning.energy_drain_idle)),
        ("homebaseGraceTicks", i64::from(tuning.homebase_grace_ticks)),
        ("homebaseWarnTicks", i64::from(tuning.homebase_warn_ticks)),
        ("homebaseResetTicks", i64::from(tuning.homebase_reset_ticks)),
        (
            "homebaseDrainTicks",
            i64::from(HOMEBASE_DRAIN_SECONDS * tuning.ticks_per_second),
        ),
        ("homebaseShieldFloor", i64::from(HOMEBASE_SHIELD_FLOOR)),
        ("homebaseEnergyFloor", i64::from(HOMEBASE_ENERGY_FLOOR)),
        ("movePxPerSecond", i64::from(MOVE_PX_PER_SECOND)),
        ("bulletPxPerDosFrame", i64::from(BULLET_PX_PER_DOS_FRAME)),
        ("baseRechargeRadius", i64::from(BASE_RECHARGE_RADIUS)),
        ("baseCampRadius", i64::from(BASE_CAMP_RADIUS)),
        ("maxShots", MAX_SHOTS as i64),
        ("subpixel", i64::from(SUBPIXEL)),
        ("impactFragments", IMPACT_FRAGMENTS as i64),
        ("impactLife", i64::from(IMPACT_LIFE)),
        ("maxTanks", MAX_TANKS as i64),
        ("minSpeed", i64::from(MIN_SPEED)),
        ("maxSpeed", i64::from(MAX_SPEED)),
        ("speedScale", i64::from(SPEED_SCALE)),
        ("autoColor", i64::from(AUTO_COLOR)),
        ("latencyUnknown", i64::from(LATENCY_UNKNOWN)),
        ("maxName", MAX_NAME as i64),
        ("roundHoldTicks", i64::from(ROUND_HOLD_TICKS)),
        ("mineSize", i64::from(MINE_SIZE)),
        ("baseHalf", i64::from(BASE_HALF)),
    ];
    let buttons = [
        ("up", BTN_UP),
        ("down", BTN_DOWN),
        ("left", BTN_LEFT),
        ("right", BTN_RIGHT),
        ("fire", BTN_FIRE),
    ]
    .map(|(name, bit)| (name, i64::from(bit)));
    serde_json::json!({
        "buttons": buttons.into_iter().collect::<BTreeMap<_, _>>(),
        "tank": tank.iter().zip(0..).collect::<BTreeMap<_, _>>(),
        "tankStride": tank.len(),
        "stats": Stats::NAMES,
        "terrain": terrain.into_iter().collect::<BTreeMap<_, _>>(),
        "baseCode": BASE_CODE,
        "solid": (0..=u8::MAX)
            .filter_map(Terrain::from_code)
            .filter(|t| t.is_solid())
            .map(Terrain::code)
            .collect::<Vec<_>>(),
        "deathLives": DEATH_LIVES,
        "sim": sim.into_iter().collect::<BTreeMap<_, _>>(),
    })
    .to_string()
}

/// Flat `[dx, dy, kind]` triples for the given facing.
#[wasm_bindgen]
pub fn footprint(dir: u8) -> Vec<i32> {
    let d = Dir::from_index(dir).unwrap_or(Dir::E);
    flat(
        shape(d)
            .pixels
            .iter()
            .map(|&(x, y, kind)| [x, y, kind.code()]),
    )
}

/// Fingerprint of the shared simulation sources this wasm was built from. The
/// server sends its own in `Welcome`, so a stale page can warn about it.
#[wasm_bindgen]
pub fn sim_build() -> String {
    tunneler_proto::SIM_BUILD.to_string()
}

#[wasm_bindgen]
pub fn has_ai() -> bool {
    AI.is_some()
}

/// The lobby's starting rules as wire `MatchRules`.
#[wasm_bindgen]
pub fn default_rules(seed: u32) -> Vec<u8> {
    encode(&pb::MatchRules::from(
        &GameConfig::default_match(seed as u64).rules,
    ))
}

/// The original DOS rules as wire `MatchRules`, for the classic 1v1.
#[wasm_bindgen]
pub fn faithful_rules(seed: u32) -> Vec<u8> {
    encode(&pb::MatchRules::from(
        &GameConfig::faithful_original(seed as u64).rules,
    ))
}

#[wasm_bindgen]
pub struct Game {
    m: Match,
    bots: Bots,
    tones: Vec<u16>,
    /// The map before any digging, shared by predicted copies, so a snapshot
    /// restore does not regenerate it.
    base: Option<Arc<World>>,
}

#[wasm_bindgen]
impl Game {
    pub fn step(&mut self) {
        self.m.step();
        for event in &self.m.song.events {
            if let SoundEvent::Tone { hz, gap_ms } = event {
                self.tones.push(*hz);
                self.tones.push(*gap_ms);
            }
        }
    }

    /// One byte per tank: the buttons this tick used, after `run_bots`.
    pub fn inputs(&self) -> Vec<u8> {
        self.m.tanks.iter().map(|t| t.buttons).collect()
    }

    pub fn step_inputs(&mut self, inputs: &[u8]) {
        for (slot, &buttons) in inputs.iter().enumerate() {
            self.m.set_input(slot, buttons);
        }
        self.step();
    }

    /// Sets the AI slots' inputs from the current state. A local match calls
    /// this before `step`; an online match takes the server's inputs instead.
    pub fn run_bots(&mut self) {
        self.bots.apply(&mut self.m);
    }

    /// Updates the bots' view without steering, so a frozen bot still notices
    /// mines planted near it.
    pub fn observe_bots(&mut self) {
        self.bots.observe(&mut self.m);
    }

    /// The real AI debug overlay as a wire `BotDebug` message.
    pub fn bot_debug(&self) -> Vec<u8> {
        let bots = self
            .bots
            .debug()
            .into_iter()
            .map(|(slot, overlay)| pb::BotPlan::from_overlay(slot, &overlay, (0, 0)))
            .collect();
        encode(&pb::BotDebug {
            enabled: true,
            bots,
            tick: self.m.tick,
        })
    }

    /// Builds a match from the wire `Config` (protobuf bytes). This is exactly
    /// what the server's start message carries, so client and server agree.
    pub fn from_config(config: &[u8]) -> Result<Game, JsError> {
        let core = config_from_bytes(config).map_err(|e| JsError::new(&e.to_string()))?;
        let m = Match::new(core);
        let bots = Bots::from_config(m.config(), &m, AI);
        let base = Some(Arc::new(m.world.clone()));
        Ok(Game {
            m,
            bots,
            tones: Vec::new(),
            base,
        })
    }

    /// Low 32 bits of the state hash, comparable against the server's.
    pub fn hash32(&self) -> f64 {
        self.m.hash() as u32 as f64
    }

    /// The full match state, to heal a peer that diverged.
    pub fn save_state(&self) -> Vec<u8> {
        tunneler_core::state::encode_state(&self.m)
    }

    /// An independent copy, for a client that draws a predicted sim.
    pub fn dupe(&self) -> Game {
        Game {
            m: self.m.clone(),
            bots: self.bots.clone(),
            tones: Vec::new(),
            base: self.base.clone(),
        }
    }

    /// Record the cells this sim changes, for a predicted copy's delta sync.
    pub fn track_terrain(&mut self, on: bool) {
        self.m.track_terrain(on);
    }

    /// Rebuild a predicted copy without cloning the world.
    pub fn rebase_predicted_from(&mut self, other: &mut Game) {
        self.m.rebase_predicted_from(&mut other.m);
        self.tones.clear();
    }

    /// The live config, including any cheat that changed it.
    pub fn config_bytes(&self) -> Vec<u8> {
        encode(&pb::Config::from(self.m.config()))
    }

    /// Takes the rules a running match may change from wire `MatchRules`.
    pub fn apply_options(&mut self, rules: &[u8]) -> Result<(), JsError> {
        let rules = rules_from_bytes(rules).map_err(|e| JsError::new(&e))?;
        let before = self.m.config.clone();
        self.m.apply_rules(&rules);
        if map_differs(&before, &self.m.config) {
            self.refresh_base();
        }
        Ok(())
    }

    /// Replaces config fields from the wire bytes without touching the tanks.
    /// A snapshot uses this so live rule changes reach a running match; a
    /// changed bot roster rebuilds the AI.
    pub fn set_config(&mut self, config: &[u8]) -> Result<(), JsError> {
        let core = config_from_bytes(config).map_err(|e| JsError::new(&e.to_string()))?;
        let map_changed = map_differs(&core, &self.m.config);
        if map_changed {
            self.base = None;
        }
        if core.drivers != self.m.config.drivers {
            self.bots = Bots::from_config(&core, &self.m, AI);
        }
        self.m.config = core;
        Ok(())
    }

    /// Applies a wire `Cheat` to the simulation, the way the room does.
    pub fn apply_cheat(&mut self, cheat: &[u8]) -> Result<(), JsError> {
        let cheat = decode_cheat(cheat).map_err(|e| JsError::new(&e.to_string()))?;
        let before = self.m.config.clone();
        tunneler_room::apply_cheat(&mut self.m, &cheat);
        if map_differs(&before, &self.m.config) {
            self.refresh_base();
        }
        Ok(())
    }

    /// The tones the sequencer sounded since the last call, as
    /// `[hz, gap_ms, ...]` pairs. `hz` is 0 when the step is silent.
    pub fn take_sounds(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.tones)
    }

    pub fn set_input(&mut self, slot: u32, buttons: u32) {
        self.m.set_input(slot as usize, buttons as u8);
    }

    pub fn set_input_direct(&mut self, slot: u32, buttons: u32) {
        self.m.set_input_direct(slot as usize, buttons as u8);
    }

    /// How many ticks this slot's hit checks rewind, from the server.
    pub fn set_lag(&mut self, slot: u32, ticks: u32) {
        self.m.set_lag(slot as usize, ticks as u8);
    }

    pub fn lag_ticks(&self, slot: u32) -> u32 {
        self.m.lag_ticks(slot as usize) as u32
    }

    /// Slots whose recorded inputs bypass the DOS key filter.
    pub fn bot_mask(&self) -> u32 {
        self.m.config.bot_mask()
    }

    pub fn is_god(&self, slot: u32) -> bool {
        self.m.god(slot as usize)
    }

    pub fn no_clip(&self, slot: u32) -> u32 {
        self.m.no_clip(slot as usize).code() as u32
    }

    pub fn homebase_camped(&self, slot: u32) -> bool {
        self.m.homebase_camped(slot as usize)
    }

    pub fn unlimited_shots(&self) -> bool {
        self.m.unlimited_shots()
    }

    pub fn unlimited_mines(&self, slot: u32) -> bool {
        self.m.unlimited_mines(slot as usize)
    }

    pub fn reveal_mines(&self, slot: u32) -> bool {
        self.m.reveal_mines(slot as usize)
    }

    pub fn speed(&self, slot: u32) -> i32 {
        self.m.speed(slot as usize)
    }

    pub fn has_mine(&self, slot: u32) -> bool {
        self.m.has_mine(slot as usize)
    }

    /// One byte per world cell: `255` when unstained, else the stain owner.
    pub fn stains(&self) -> Vec<u8> {
        self.m.world.stains().to_vec()
    }

    fn refresh_base(&mut self) {
        self.base = Some(Arc::new(self.m.world.clone()));
    }

    /// Two integers per base: x, y.
    pub fn base_centers(&self) -> Vec<i32> {
        flat(self.m.base_centers.iter().map(|&(x, y)| [x, y]))
    }

    pub fn tick(&self) -> f64 {
        self.m.tick as f64
    }

    pub fn world_w(&self) -> i32 {
        self.m.world.w
    }

    pub fn world_h(&self) -> i32 {
        self.m.world.h
    }

    pub fn energy_max(&self) -> f64 {
        ENERGY_MAX as f64
    }

    pub fn shield_max(&self) -> f64 {
        SHIELD_MAX as f64
    }

    pub fn terrain(&self) -> Vec<u8> {
        self.m.world.tiles().iter().map(|t| t.code()).collect()
    }

    /// `w * h` terrain codes starting at `(x, y)`, row-major. Out-of-bounds cells
    /// read as border, matching `World::get`.
    pub fn terrain_region(&self, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
        let mut out = Vec::with_capacity((w.max(0) * h.max(0)) as usize);
        for ly in 0..h {
            for lx in 0..w {
                out.push(self.m.world.get(x + lx, y + ly).code());
            }
        }
        out
    }

    /// `w * h` stain owners starting at `(x, y)`, row-major, matching `stains`.
    pub fn stains_region(&self, x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
        let mut out = Vec::with_capacity((w.max(0) * h.max(0)) as usize);
        for ly in 0..h {
            for lx in 0..w {
                out.push(self.m.world.stain(x + lx, y + ly));
            }
        }
        out
    }

    /// Three integers per bullet: x, y, facing.
    pub fn bullet_data(&self) -> Vec<i32> {
        flat(self.m.bullets.iter().map(|b| {
            let (x, y) = b.pixel();
            [x, y, b.dir as i32]
        }))
    }

    /// Two integers per particle: x, y.
    pub fn particle_data(&self) -> Vec<i32> {
        flat(self.m.particles.iter().map(|p| {
            let (x, y) = p.pixel();
            [x, y]
        }))
    }

    /// Five integers per planted mine: x, y, sprite size, owner team, and 1
    /// while it blinks for that team. A mine still burying has its size; an
    /// armed one has size 0 and the renderer pings its team with a marker.
    pub fn mine_data(&self) -> Vec<i32> {
        let arm = tunneler_core::mine::ARM_SECONDS * self.m.tuning.ticks_per_second;
        let hints = self.m.config.rules.mine_hints;
        flat(self.m.mines.iter().map(|m| {
            [
                m.x,
                m.y,
                m.visible_size(arm),
                m.owner as i32,
                i32::from(hints && m.blinking(self.m.tick, self.m.tuning.ticks_per_second)),
            ]
        }))
    }

    /// Two integers per loose pickup mine: x, y.
    pub fn pickup_data(&self) -> Vec<i32> {
        flat(
            self.m
                .pickups
                .iter()
                .filter(|p| p.present())
                .map(|p| [p.x, p.y]),
        )
    }

    /// `round`, `over`, then one round-win count per team.
    pub fn match_state(&self) -> Vec<i32> {
        let mut out = vec![self.m.round as i32, self.m.over as i32];
        out.extend(self.m.round_wins.iter().map(|w| *w as i32));
        out
    }

    /// Respawns each team has left this round, indexed by team.
    pub fn respawns_left(&self) -> Vec<u32> {
        self.m.respawns_left.clone()
    }

    /// Kills credited to any tank so far this round.
    pub fn kills_this_round(&self) -> u32 {
        self.m.kills_this_round()
    }

    /// Whether a dead tank on this team is on its way back this round.
    pub fn respawn_pending(&self, team: u32) -> bool {
        self.m
            .tanks
            .iter()
            .any(|t| u32::from(t.team) == team && !t.alive && t.respawn_timer > 0)
    }

    /// Ten integers per tank: shots fired, shots hit, tunnel pixels, distance,
    /// kills, assists, deaths, mines planted, mine hits, mine triggers. These
    /// never reset during a match.
    pub fn stats(&self) -> Vec<i32> {
        flat(self.m.tanks.iter().map(|t| t.stats.values()))
    }

    /// Four integers per credited kill this round: tick, killer slot, victim
    /// slot, and 1 for a mine. Cleared when the round resets.
    pub fn kill_events(&self) -> Vec<i32> {
        flat(self.m.kill_events.iter().map(|e| {
            [
                e.tick as i32,
                e.killer as i32,
                e.victim as i32,
                i32::from(e.mine),
            ]
        }))
    }

    /// Eleven integers per tank for the round just finished: the same ten as
    /// `stats`, plus whether the tank's team won that round. All zero until the
    /// first round ends.
    pub fn round_stats(&self) -> Vec<i32> {
        let mut values = Vec::with_capacity(self.m.last_round.len() * 11);
        for (i, stats) in self.m.last_round.iter().enumerate() {
            values.extend(stats.values());
            values.push(i32::from(self.m.won_last_round(i)));
        }
        values
    }

    /// Ticks left in the wind-down after a round ends, 0 while playing.
    pub fn round_end(&self) -> u32 {
        self.m.round_end
    }

    pub fn tank_count(&self) -> u32 {
        self.m.tanks.len() as u32
    }

    /// `tankStride` integers per tank, in the order `layout()` names under `tank`.
    pub fn tank_data(&self) -> Vec<i32> {
        flat(self.m.tanks.iter().map(|t| {
            [
                t.x,
                t.y,
                t.dir as i32,
                t.team as i32,
                t.alive as i32,
                t.energy,
                t.shield,
            ]
        }))
    }

    /// Two floats per tank: the position between ticks, including the banked
    /// fraction toward the next clear pixel, for drawing other players.
    pub fn tank_draw_positions(&self) -> Vec<f32> {
        self.m
            .tanks
            .iter()
            .enumerate()
            .flat_map(|(i, _)| {
                let (x, y) = self.m.draw_position(i);
                [x, y]
            })
            .collect()
    }

    /// One byte per tank: 1 when that tank's viewport shows low-energy static,
    /// so the renderer covers that pane with noise (`FUN_1000_0404`).
    pub fn static_flags(&self) -> Vec<u8> {
        self.m
            .tanks
            .iter()
            .map(|t| u8::from(t.static_timer > 0))
            .collect()
    }

    /// One byte per tank: 0 no cue, 1 the homebase-damage warning is lit, 2 the
    /// cleared flash is lit, so the renderer overlays white.
    pub fn homebase_flags(&self) -> Vec<u8> {
        (0..self.m.tanks.len())
            .map(|i| self.m.homebase_flag(i))
            .collect()
    }

    /// One byte per tank: 1 when that tank found the hidden word in the dirt,
    /// so the renderer gives its tracks and score card a rainbow.
    pub fn rainbow_flags(&self) -> Vec<u8> {
        self.m.tanks.iter().map(|t| u8::from(t.rainbow)).collect()
    }

    /// A tile just past the hidden word where a whole tank fits in the dirt, as
    /// `[x, y]`, or empty when the map has no such tile. The cheat turns it into
    /// the coordinates it teleports to, so every client in an online match lands
    /// on the tile the host picked.
    pub fn egg_landing(&self) -> Vec<i32> {
        self.m
            .egg_landing()
            .map_or_else(Vec::new, |(x, y)| vec![x, y])
    }

    /// The nearest spot to tank `target` where tank `slot` fits clear of solid
    /// terrain and other tanks, as `[x, y]`, or empty when there is none.
    pub fn landing_near(&self, slot: u32, target: u32) -> Vec<i32> {
        self.m
            .landing_near(slot as usize, target as usize)
            .map_or_else(Vec::new, |(x, y)| vec![x, y])
    }

    pub fn restore_state(&mut self, bytes: &[u8]) -> Result<(), JsError> {
        tunneler_core::state::restore_state_with_base(&mut self.m, bytes, self.base.as_deref())
            .map_err(JsError::new)
    }
}

const DIRECT: u8 = 0;
const BROADCAST: u8 = 1;
const TARGETED: u8 = 2;
const BROADCAST_MATCH: u8 = 3;

/// The authoritative room, run in the browser by whoever hosts a peer match.
/// Every method returns a batch of `ServerMessage`s the host routes to its own
/// client and to its peers. A batch is a run of entries: a tag byte, an id for
/// `DIRECT`/`TARGETED` (little-endian `u32`), a `u32` length, then the encoded
/// message. `BROADCAST` and `BROADCAST_MATCH` (match traffic, withheld from
/// detached players) carry no id.
#[wasm_bindgen]
pub struct RoomHost {
    room: Room,
}

#[wasm_bindgen]
impl RoomHost {
    #[wasm_bindgen(constructor)]
    pub fn new(code: &str, seed: u32, proboj: bool) -> RoomHost {
        let config = if proboj {
            GameConfig::proboj_match(seed as u64)
        } else {
            GameConfig::default_match(seed as u64)
        };
        RoomHost {
            room: if proboj {
                Room::new_proboj(code.to_string(), config)
            } else {
                Room::new(code.to_string(), config)
            }
            .with_ai(AI),
        }
    }

    /// The new player's `DIRECT` batch (its `Welcome` carries the id), or an
    /// `Error` when the room refuses the join.
    pub fn join(&mut self, token: Option<String>) -> Vec<u8> {
        self.join_as(token, 1)
    }

    /// Join with a chosen number of local tanks; zero sits the client out as a
    /// spectator.
    pub fn join_as(&mut self, token: Option<String>, locals: u32) -> Vec<u8> {
        match self.room.join_as(token.as_deref(), locals) {
            Ok((id, outcome)) => encode_outcome(&outcome, id),
            Err(message) => error(&message),
        }
    }

    pub fn leave(&mut self, id: u32) -> Vec<u8> {
        encode_outcome(&self.room.leave(id), id)
    }

    /// One tick of the authoritative loop: the match's inputs and any lobby
    /// change, to be fanned out to every client.
    pub fn tick(&mut self) -> Vec<u8> {
        encode_outcome(&self.room.tick(), 0)
    }

    /// The running match's debug speed multiplier, in millionths.
    pub fn speed(&self) -> u32 {
        self.room.speed()
    }

    /// A raw `ClientMessage` from `id`, dispatched exactly as the server does.
    pub fn client(&mut self, id: u32, msg: &[u8]) -> Vec<u8> {
        let Ok(client) = decode_client(msg) else {
            return Vec::new();
        };
        encode_outcome(&self.room.handle(id, &client), id)
    }

    pub fn is_detached(&self, id: u32) -> bool {
        self.room.is_detached(id)
    }

    /// The running match's tick, for tests that compare a client against the room.
    pub fn sim_tick(&self) -> Option<f64> {
        self.room.sim().map(|m| m.tick as f64)
    }

    pub fn match_serial(&self) -> u32 {
        self.room.match_serial()
    }

    pub fn sim_hash32(&self) -> Option<f64> {
        self.room.sim().map(|m| m.hash() as u32 as f64)
    }

    pub fn sim_state(&self) -> Option<Vec<u8>> {
        self.room.sim().map(tunneler_core::state::encode_state)
    }
}

/// Routes one server message to a client id, or to everyone.
fn encode_outcome(outcome: &Outcome, acting: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for (to, msg) in &outcome.0 {
        let deflated;
        let msg = if matches!(msg.kind, Some(pb::server_message::Kind::Snapshot(_))) {
            deflated = deflate_snapshot(msg.clone(), if is_periodic_snapshot(msg) { 1 } else { 6 });
            &deflated
        } else {
            msg
        };
        match to {
            Recipients::Acting => push(&mut out, DIRECT, acting, msg),
            Recipients::All if is_match_traffic(msg) => push(&mut out, BROADCAST_MATCH, 0, msg),
            Recipients::All => push(&mut out, BROADCAST, 0, msg),
            Recipients::One(id) => push(&mut out, TARGETED, *id, msg),
        }
    }
    out
}

fn push(out: &mut Vec<u8>, tag: u8, id: u32, msg: &pb::ServerMessage) {
    out.push(tag);
    if tag != BROADCAST && tag != BROADCAST_MATCH {
        out.extend_from_slice(&id.to_le_bytes());
    }
    let bytes = encode(msg);
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&bytes);
}

fn error(message: &str) -> Vec<u8> {
    let mut out = Vec::new();
    push(
        &mut out,
        DIRECT,
        0,
        &pb::ServerMessage {
            kind: Some(pb::server_message::Kind::Error(pb::Error {
                message: message.into(),
            })),
        },
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tunneler_core::config::{Driver, GameConfig};
    use tunneler_core::tank::Stat;

    fn game() -> Game {
        let m = Match::new(GameConfig::faithful_original(3));
        let base = Some(Arc::new(m.world.clone()));
        Game {
            bots: Bots::from_config(m.config(), &m, AI),
            m,
            tones: Vec::new(),
            base,
        }
    }

    #[test]
    fn a_live_config_change_updates_the_bot_mask() {
        let mut game = game();
        let mut config = GameConfig::faithful_original(3);
        config.drivers = vec![Driver::Human, Driver::Goodboy];
        game.set_config(&encode(&pb::Config::from(&config)))
            .unwrap();
        assert_eq!(game.bot_mask(), 2);
        config.drivers.clear();
        game.set_config(&encode(&pb::Config::from(&config)))
            .unwrap();
        assert_eq!(game.bot_mask(), 0);
    }

    #[test]
    fn a_map_change_refreshes_the_base() {
        let mut game = game();
        let old = game.base.clone().unwrap();
        game.apply_cheat(&encode(&pb::Cheat {
            op: pb::CheatOp::MapSeed as i32,
            seed: 99,
            ..Default::default()
        }))
        .unwrap();
        let base = game.base.clone().unwrap();
        assert!(!Arc::ptr_eq(&old, &base));
        let fresh = Game::from_config(&game.config_bytes()).unwrap();
        assert_eq!(base.tiles(), fresh.base.unwrap().tiles());
    }

    #[test]
    fn a_map_change_in_a_snapshot_drops_the_base() {
        let mut game = game();
        let mut config = GameConfig::faithful_original(3);
        config.rules.seed = 99;
        game.set_config(&encode(&pb::Config::from(&config)))
            .unwrap();
        assert!(game.base.is_none());
    }

    #[test]
    fn a_terrain_region_matches_the_map() {
        let g = game();
        let w = g.world_w();
        let full = g.terrain();
        let (x, y, rw, rh) = (37, 61, 19, 11);
        let region = g.terrain_region(x, y, rw, rh);
        for ly in 0..rh {
            for lx in 0..rw {
                let i = (ly * rw + lx) as usize;
                let j = ((y + ly) * w + x + lx) as usize;
                assert_eq!(region[i], full[j], "cell {lx},{ly}");
            }
        }
    }

    #[test]
    fn a_stains_region_matches_the_map() {
        let mut g = game();
        g.m.world.set_stain(12, 8, 1);
        let w = g.world_w();
        let full = g.stains();
        let (rw, rh) = (40, 23);
        let region = g.stains_region(0, 0, rw, rh);
        for ly in 0..rh {
            for lx in 0..rw {
                let i = (ly * rw + lx) as usize;
                let j = (ly * w + lx) as usize;
                assert_eq!(region[i], full[j], "cell {lx},{ly}");
            }
        }
    }

    #[test]
    fn the_round_kill_counter_reads_credited_kills() {
        let mut g = game();
        assert_eq!(g.kills_this_round(), 0);
        g.m.tanks[0].stats[Stat::Kills] = 2;
        assert_eq!(g.kills_this_round(), 2);
    }

    #[test]
    fn a_dead_tank_with_a_respawn_counts_as_pending() {
        let mut g = game();
        let team = u32::from(g.m.tanks[0].team);
        let other = u32::from(g.m.tanks[1].team);
        g.m.tanks[0].alive = false;
        g.m.tanks[0].respawn_timer = 3;
        assert!(g.respawn_pending(team));
        assert!(!g.respawn_pending(other));
        g.m.tanks[0].respawn_timer = 0;
        assert!(!g.respawn_pending(team));
    }

    #[test]
    fn an_armed_mine_blinks_for_its_team() {
        use tunneler_core::mine::{Mine, BLINK_SECONDS};
        use tunneler_core::tuning::TICKS_PER_SECOND;

        let mut g = game();
        g.m.mines.push(Mine {
            x: 10,
            y: 20,
            owner: 1,
            owner_slot: 1,
            arm: 0,
        });
        let period = BLINK_SECONDS as u64 * TICKS_PER_SECOND as u64;
        let on = (0..period)
            .find(|&tick| {
                g.m.tick = tick;
                g.mine_data()[4] == 1
            })
            .expect("the mine blinks");
        g.m.tick = on;
        assert_eq!(g.mine_data(), vec![10, 20, 0, 1, 1]);
        g.m.config.rules.mine_hints = false;
        assert_eq!(g.mine_data(), vec![10, 20, 0, 1, 0]);
        g.m.config.rules.mine_hints = true;
        g.m.tick = (on + period / 2) % period;
        assert_eq!(g.mine_data(), vec![10, 20, 0, 1, 0]);
    }

    #[test]
    fn armed_mines_blink_out_of_step() {
        use tunneler_core::mine::{Mine, BLINK_SECONDS};
        use tunneler_core::tuning::TICKS_PER_SECOND;

        let mut g = game();
        for (x, y) in [(10, 20), (20, 20)] {
            g.m.mines.push(Mine {
                x,
                y,
                owner: 0,
                owner_slot: 0,
                arm: 0,
            });
        }
        let period = BLINK_SECONDS as u64 * TICKS_PER_SECOND as u64;
        assert!(
            (0..period).any(|tick| {
                g.m.tick = tick;
                let data = g.mine_data();
                data[4] != data[9]
            }),
            "two mines never blink apart"
        );
    }

    fn batch_entries(bytes: &[u8]) -> Vec<(u8, Option<u32>, Vec<u8>)> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let tag = bytes[i];
            i += 1;
            let id = if tag == BROADCAST {
                None
            } else {
                let id = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap());
                i += 4;
                Some(id)
            };
            let len = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
            i += 4;
            out.push((tag, id, bytes[i..i + len].to_vec()));
            i += len;
        }
        out
    }

    #[test]
    fn a_join_batch_routes_a_welcome_to_the_new_player() {
        let mut host = RoomHost::new("test", 7, false);
        let entries = batch_entries(&host.join(None));
        let (_, id, msg) = entries
            .iter()
            .find(|(tag, _, _)| *tag == DIRECT)
            .expect("a direct message");
        match tunneler_proto::decode_server(msg).unwrap().kind {
            Some(pb::server_message::Kind::Welcome(w)) => assert_eq!(Some(w.id), *id),
            other => panic!("expected a welcome, got {other:?}"),
        }
        assert!(
            entries.iter().any(|(tag, _, _)| *tag == BROADCAST),
            "the lobby goes to everyone"
        );
    }
}
