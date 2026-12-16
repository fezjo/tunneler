mod geometry;

pub use geometry::View;
use geometry::{
    block_mines, block_tanks, burns, chebyshev, danger_cells, digs_ahead, exposed, fits_any_facing,
    move_buttons, muzzle, ray_hits, route_shapes, step_dir, step_out, tidy, turn_distance, Cell,
    Cells, Drain, Footing, MOVING, WINDOW_RADIUS,
};
use tunneler_core::bot::{BotOverlay, Brain};
use tunneler_core::clock::Clock;
use tunneler_core::config::FriendlyFire;
use tunneler_core::input::BTN_FIRE;
use tunneler_core::mine;
use tunneler_core::overlay::RECENT_DECISIONS;
use tunneler_core::projectile::{distance, FIXED};
use tunneler_core::shape::{overlaps, shape, Dir};
use tunneler_core::sim::{Match, BASE_RECHARGE_RADIUS};
use tunneler_core::tuning::{
    Tuning, BOT_TURN_TICKS, ENERGY_MAX as FULL_ENERGY, MAX_SHOTS, MOVE_DIG_STEPS,
    SHIELD_MAX as FULL_SHIELD, SHOT_DAMAGE as FULL_SHOT_DAMAGE, TICKS_PER_SECOND,
};
use tunneler_core::world::Terrain;
use tunneler_route::{Dump, Follow, HomeField, Planner};

/// A goodboy brain for one slot of a match.
pub fn brain(slot: usize, m: &Match) -> Box<dyn Brain> {
    Box::new(GoodboyBot::new(slot, m))
}

pub const ENERGY_MAX: i32 = 1000;
pub const SHIELD_MAX: i32 = 1000;
pub const SHOT_DAMAGE: i32 = FULL_SHOT_DAMAGE * ENERGY_MAX / FULL_SHIELD;

pub fn can_step(view: &dyn View, o: &Obs, slot: usize, dir: Dir) -> bool {
    let Some(t) = o.tanks.get(slot) else {
        return false;
    };
    let (dx, dy) = dir.delta();
    fits_space(view, o, slot, t.x + dx, t.y + dy, dir)
}

pub fn can_face(view: &dyn View, o: &Obs, slot: usize, dir: Dir) -> bool {
    let Some(t) = o.tanks.get(slot) else {
        return false;
    };
    fits_space(view, o, slot, t.x, t.y, dir)
}

fn fits_space(view: &dyn View, o: &Obs, slot: usize, x: i32, y: i32, dir: Dir) -> bool {
    let t = &o.tanks[slot];
    let own = shape(t.dir);
    let s = shape(dir);
    let blocked = o.tanks.iter().any(|other| {
        other.slot != slot
            && other.alive
            && !overlaps(own, t.x, t.y, shape(other.dir), other.x, other.y)
            && overlaps(s, x, y, shape(other.dir), other.x, other.y)
    });
    !blocked
        && s.pixels
            .iter()
            .all(|&(px, py, _)| !view.terrain(x + px, y + py).is_solid())
}

#[derive(Clone, Copy)]
pub struct Rules {
    pub move_step: i32,
    pub energy_drain_idle: i32,
    pub homebase_grace_turns: u32,
    pub homebase_warn_turns: u32,
    pub respawn_invulnerable_turns: u32,
    pub bullet_step_turns: i32,
    pub dig_turns: i32,
}

impl Rules {
    pub fn from_tuning(t: &Tuning) -> Self {
        Rules {
            move_step: t.move_step,
            energy_drain_idle: t.energy_drain_idle,
            homebase_grace_turns: t.homebase_grace_ticks / BOT_TURN_TICKS,
            homebase_warn_turns: t.homebase_warn_ticks / BOT_TURN_TICKS,
            respawn_invulnerable_turns: t.respawn_invulnerable_ticks / BOT_TURN_TICKS,
            bullet_step_turns: t.bullet_step * BOT_TURN_TICKS as i32 / FIXED,
            dig_turns: MOVE_DIG_STEPS + 1,
        }
    }

    fn drain(&self) -> Drain {
        Drain {
            move_step: self.move_step,
            idle: self.energy_drain_idle,
        }
    }
}

const WINDOW_TURNS: u64 = 1;
const ROUTE_DECIDE_TURNS: u32 = 4;
const MIN_GOAL_DISTANCE: i32 = 8;
const ARRIVE_RADIUS: i32 = 2;
const EVADE_RADIUS: i32 = 28;
const EVADE_TURNS: i32 = 7;
const MINE_WARN_TURNS: u32 = 5 * TICKS_PER_SECOND / BOT_TURN_TICKS;
const RETREAT_RESERVE: i32 = ENERGY_MAX / 10;
const RETREAT_ENERGY: i32 = ENERGY_MAX / 5;
const RETREAT_SHIELD: i32 = SHIELD_MAX / 2;
const PUNISH_SHIELD: i32 = SHIELD_MAX / 4;
const HOME_HEAL_RADIUS: i32 = 256;
const CLOSE_ENEMY: i32 = 32;
const REVERSE_AFTER: u32 = 5;
const REVERSE_SLOT: u32 = 2;
const LATE_TURNS: u32 = 90 * TICKS_PER_SECOND / BOT_TURN_TICKS;
const LONG_REUSE_FAR: i32 = 16;
const LONG_REUSE_NEAR: i32 = 2;
const LONG_REJOIN: i32 = 16;
const BALANCED_PRICE: u64 = 2;
const FREE_PRICE: u64 = 1000;
const AIM_TURNS: i32 = 12;
const PREDICT_FIRE_TURNS: i32 = 3;
enum Escape {
    Stop,
    Dir(Dir),
}

#[derive(Clone, Copy)]
pub struct TankObs {
    pub slot: usize,
    pub team: u8,
    pub x: i32,
    pub y: i32,
    pub dir: Dir,
    pub energy: i32,
    pub shield: i32,
    pub alive: bool,
    pub requested: Option<Dir>,
    pub bullets_available: u32,
    pub turn_grace: u32,
    pub protected: bool,
    pub camp_turns: u32,
}

#[derive(Clone, Copy)]
pub struct BulletObs {
    pub x: i32,
    pub y: i32,
    pub dir: Dir,
    pub team: u8,
}

#[derive(Clone, Copy)]
pub struct MineObs {
    pub x: i32,
    pub y: i32,
    pub arm: u32,
}

#[derive(Clone)]
pub struct Obs {
    pub turn: u32,
    pub round: u32,
    pub me: TankObs,
    pub tanks: Vec<TankObs>,
    pub bullets: Vec<BulletObs>,
    pub mines: Vec<MineObs>,
    pub bases: Vec<(i32, i32)>,
    pub friendly_fire_passes: bool,
    pub homebase_damage: bool,
    pub team: u8,
    pub rules: Rules,
}

impl Obs {
    pub fn empty() -> Obs {
        let me = TankObs {
            slot: 0,
            team: 0,
            x: 0,
            y: 0,
            dir: Dir::N,
            energy: 0,
            shield: 0,
            alive: false,
            requested: None,
            bullets_available: 0,
            turn_grace: 0,
            protected: false,
            camp_turns: 0,
        };
        Obs {
            turn: 0,
            round: 0,
            me,
            tanks: Vec::new(),
            bullets: Vec::new(),
            mines: Vec::new(),
            bases: Vec::new(),
            friendly_fire_passes: true,
            homebase_damage: false,
            team: 0,
            rules: Rules::from_tuning(&Tuning::default()),
        }
    }

    pub fn fill(&mut self, m: &Match, slot: usize) {
        self.turn = (m.tick / u64::from(BOT_TURN_TICKS)) as u32;
        self.round = m.round;
        self.tanks.clear();
        self.bullets.clear();
        self.mines.clear();
        self.bases.clear();
        self.team = m.tanks[slot].team;
        self.friendly_fire_passes = m.config.rules.friendly_fire == FriendlyFire::Pass;
        self.homebase_damage = m.config.rules.homebase_damage;
        self.rules = Rules::from_tuning(&m.tuning);
        self.bases.extend_from_slice(&m.base_centers);
        for (i, t) in m.tanks.iter().enumerate() {
            let obs = TankObs {
                slot: i,
                team: t.team,
                x: t.x,
                y: t.y,
                dir: t.dir,
                energy: t.energy * ENERGY_MAX / FULL_ENERGY,
                shield: t.shield * SHIELD_MAX / FULL_SHIELD,
                alive: t.alive,
                requested: t.requested,
                bullets_available: MAX_SHOTS
                    .saturating_sub(m.bullets.iter().filter(|b| b.owner == i).count())
                    as u32,
                turn_grace: t.turn_grace / BOT_TURN_TICKS,
                protected: t.protected(),
                camp_turns: t.camp / BOT_TURN_TICKS,
            };
            if i == slot {
                self.me = obs;
            }
            self.tanks.push(obs);
        }
        for b in &m.bullets {
            self.bullets.push(BulletObs {
                x: b.x,
                y: b.y,
                dir: b.dir,
                team: m.tanks[b.owner].team,
            });
        }
        for mine in &m.mines {
            self.mines.push(MineObs {
                x: mine.x,
                y: mine.y,
                arm: mine.arm / BOT_TURN_TICKS,
            });
        }
    }

    fn pos(&self) -> Cell {
        (self.me.x, self.me.y)
    }

    fn enemy(&self, slot: usize) -> Option<&TankObs> {
        self.tanks.get(slot)
    }

    fn enemies(&self) -> impl Iterator<Item = &TankObs> + Clone {
        self.tanks
            .iter()
            .filter(move |t| t.alive && t.team != self.team)
    }

    fn shooters(&self) -> impl Iterator<Item = (Cell, Dir)> + Clone + '_ {
        self.enemies().map(|t| ((t.x, t.y), t.dir))
    }

    fn shots(&self) -> impl Iterator<Item = (Cell, Dir)> + '_ {
        self.bullets
            .iter()
            .filter(|b| b.team != self.team)
            .map(|b| ((b.x, b.y), b.dir))
    }

    fn mine_cells(&self) -> impl Iterator<Item = Cell> + Clone + '_ {
        self.mines.iter().map(|mine| (mine.x, mine.y))
    }
}

/// The last [`RECENT_DECISIONS`] times of one stage, for the overlay's rolling
/// maximum.
#[derive(Clone)]
struct Recent {
    samples: [u32; RECENT_DECISIONS],
    at: usize,
    len: usize,
}

impl Recent {
    fn new() -> Self {
        Recent {
            samples: [0; RECENT_DECISIONS],
            at: 0,
            len: 0,
        }
    }

    fn record(&mut self, us: u32) {
        self.samples[self.at] = us;
        self.at = (self.at + 1) % RECENT_DECISIONS;
        self.len = (self.len + 1).min(RECENT_DECISIONS);
    }

    fn max(&self) -> u32 {
        self.samples[..self.len].iter().copied().max().unwrap_or(0)
    }
}

#[derive(Clone)]
struct Timings {
    observe: Recent,
    home: Recent,
    plan: Recent,
    window: Recent,
    combat: Recent,
    evade: Recent,
    steer: Recent,
    terrain: Recent,
}

impl Timings {
    fn new() -> Timings {
        Timings {
            observe: Recent::new(),
            home: Recent::new(),
            plan: Recent::new(),
            window: Recent::new(),
            combat: Recent::new(),
            evade: Recent::new(),
            steer: Recent::new(),
            terrain: Recent::new(),
        }
    }

    fn record(&mut self, us: [u32; 8]) {
        self.observe.record(us[0]);
        self.home.record(us[1]);
        self.plan.record(us[2]);
        self.window.record(us[3]);
        self.combat.record(us[4]);
        self.evade.record(us[5]);
        self.steer.record(us[6]);
        self.terrain.record(us[7]);
    }
}

#[derive(Clone)]
struct Field {
    planner: Planner,
    tiles: Vec<u8>,
    w: usize,
    h: usize,
    revision: u32,
    dug_read: usize,
}

impl Field {
    fn new(m: &Match, start: Cell, goal: Cell) -> Field {
        Field::from_tiles(
            m.world.w as usize,
            m.world.h as usize,
            route_tiles(m),
            start,
            goal,
            m.terrain_revision(),
            m.dug_cells().len(),
        )
    }

    fn from_tiles(
        w: usize,
        h: usize,
        tiles: Vec<u8>,
        start: Cell,
        goal: Cell,
        revision: u32,
        dug_read: usize,
    ) -> Field {
        let dump = Dump {
            w,
            h,
            start,
            goal,
            tiles: tiles.clone(),
            shapes: route_shapes(),
        };
        let mut planner = Planner::new(dump);
        planner.set_max_prices(3);
        Field {
            planner,
            tiles,
            w,
            h,
            revision,
            dug_read,
        }
    }

    fn apply(&mut self, changes: &[(i32, i32, u8)]) -> bool {
        let mut dug = Vec::new();
        let mut stone = Vec::new();
        let mut rebuild = false;
        let mut changed = false;
        for &(x, y, code) in changes {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
                continue;
            }
            let i = (y as usize) * self.w + x as usize;
            let old = self.tiles[i];
            if old == code {
                continue;
            }
            changed = true;
            let old_t = Terrain::from_code(old);
            let new_t = Terrain::from_code(code);
            let was_dirt = old_t.is_some_and(Terrain::is_dirt);
            let is_dirt = new_t.is_some_and(Terrain::is_dirt);
            let was_solid = old_t.is_some_and(Terrain::is_solid);
            let is_solid = new_t.is_some_and(Terrain::is_solid);
            let open = code == 0;
            if open && was_dirt {
                dug.push((x, y));
            } else if is_dirt {
                if !was_dirt {
                    rebuild = true;
                }
            } else if is_solid && !was_solid {
                if old_t.is_some_and(Terrain::is_lava) {
                    rebuild = true;
                } else {
                    stone.push((x, y));
                }
            } else if was_solid || open || new_t.is_some_and(Terrain::is_lava) {
                rebuild = true;
            }
            self.tiles[i] = code;
        }
        if rebuild {
            let tiles = self.tiles.clone();
            *self = Field::from_tiles(self.w, self.h, tiles, (0, 0), (0, 0), 0, 0);
            return true;
        }
        if !dug.is_empty() {
            self.planner
                .update_terrain_dig_keep_blocks(&dug)
                .expect("dirt update");
        }
        if !stone.is_empty() {
            self.planner
                .update_terrain_stone(&stone)
                .expect("stone update");
        }
        changed
    }

    fn sync(&mut self, m: &Match, start: Cell, goal: Cell) -> bool {
        if self.revision != m.terrain_revision() {
            *self = Field::new(m, start, goal);
            return true;
        }
        let log = m.dug_cells();
        let mut opened = Vec::new();
        for &(x, y) in &log[self.dug_read..] {
            let i = (y * m.world.w + x) as usize;
            if !Terrain::from_code(self.tiles[i]).is_some_and(Terrain::is_dirt) {
                *self = Field::new(m, start, goal);
                return true;
            }
            self.tiles[i] = Terrain::Empty.code();
            opened.push((x, y));
        }
        self.dug_read = log.len();
        if !opened.is_empty() {
            self.planner
                .update_terrain_dig_keep_blocks(&opened)
                .expect("dirt update");
        }
        false
    }
}

#[derive(Clone)]
pub struct GoodboyBot {
    slot: usize,
    field: Field,
    follow: Follow,
    path: Vec<Cell>,
    goal: Cell,
    goal_price: u64,
    plan_at: u32,
    decide_at: u32,
    held: u8,
    heal: bool,
    blocked: u32,
    last: Cell,
    home: Option<HomeField>,
    obs: Obs,
    debug_price: u64,
    debug_target: Option<usize>,
    round: u32,
    round_start: u32,
    timings: Timings,
    part_us: [u32; 8],
    pending_terrain: u32,
}

impl GoodboyBot {
    pub fn new(slot: usize, m: &Match) -> Self {
        let t = &m.tanks[slot];
        let start = (t.x, t.y);
        let goal = other_base(&m.base_centers, t.team, start);
        Self::with_field(slot, Field::new(m, start, goal), start, goal)
    }

    pub fn from_parts(
        slot: usize,
        w: i32,
        h: i32,
        tiles: Vec<u8>,
        start: Cell,
        goal: Cell,
    ) -> Self {
        let field = Field::from_tiles(w as usize, h as usize, tiles, start, goal, 0, 0);
        Self::with_field(slot, field, start, goal)
    }

    fn with_field(slot: usize, field: Field, start: Cell, goal: Cell) -> Self {
        let mut follow = Follow::new(WINDOW_RADIUS, WINDOW_TURNS);
        follow.set_min_goal_distance(MIN_GOAL_DISTANCE);
        GoodboyBot {
            slot,
            field,
            follow,
            path: Vec::new(),
            goal,
            goal_price: BALANCED_PRICE,
            plan_at: 0,
            decide_at: 0,
            held: 0,
            heal: false,
            blocked: 0,
            last: start,
            home: None,
            obs: Obs::empty(),
            debug_price: BALANCED_PRICE,
            debug_target: None,
            round: 0,
            round_start: 0,
            timings: Timings::new(),
            part_us: [0; 8],
            pending_terrain: 0,
        }
    }

    pub fn apply_terrain(&mut self, changes: &[(i32, i32, u8)]) {
        let clock = Clock::now();
        if self.field.apply(changes) {
            self.home = None;
            self.follow.set_long(Vec::new());
            self.plan_at = 0;
        }
        self.pending_terrain = self.pending_terrain.saturating_add(clock.us());
    }

    pub fn turn(&mut self, view: &dyn View, obs: Obs) -> u8 {
        if !obs.me.alive {
            return self.idle();
        }
        if !self.ready(obs.turn) {
            return self.held;
        }
        self.part_us = [0; 8];
        let clock = Clock::now();
        self.obs = obs;
        self.part_us[0] = clock.us();
        self.decide_now(view)
    }

    fn idle(&mut self) -> u8 {
        self.held = 0;
        self.decide_at = 0;
        self.pending_terrain = 0;
        0
    }

    fn ready(&self, turn: u32) -> bool {
        turn >= self.decide_at
    }

    fn decide_now(&mut self, view: &dyn View) -> u8 {
        let pos = (self.obs.me.x, self.obs.me.y);
        if pos == self.last {
            self.blocked += 1;
        } else {
            self.blocked = 0;
            self.last = pos;
        }
        self.part_us[7] = self.part_us[7].saturating_add(self.pending_terrain);
        self.pending_terrain = 0;
        let turn = self.obs.turn;
        let obs = std::mem::replace(&mut self.obs, Obs::empty());
        self.held = self.decide(view, &obs);
        self.obs = obs;
        self.timings.record(self.part_us);
        self.decide_at = turn + 1;
        self.held
    }

    fn decide(&mut self, m: &dyn View, o: &Obs) -> u8 {
        let t = o.me;
        if o.round != self.round {
            self.round = o.round;
            self.round_start = o.turn;
        }
        let late = o.turn.saturating_sub(self.round_start) > LATE_TURNS;
        let home = o.bases[t.team as usize];
        let in_base = mine::within_radius(home.0, home.1, BASE_RECHARGE_RADIUS, t.x, t.y);
        let rested_enough = t.energy >= ENERGY_MAX * 9 / 10 && t.shield >= SHIELD_MAX * 9 / 10;
        let home_energy = if rested_enough {
            0
        } else {
            let clock = Clock::now();
            let energy = self.home_energy(m, o, home);
            self.part_us[1] = clock.us();
            energy
        };
        let camp_hot = o.homebase_damage
            && t.camp_turns + o.rules.homebase_warn_turns >= o.rules.homebase_grace_turns;
        let punish = self.home_advantage(o, home);
        let enemy = o
            .enemies()
            .min_by_key(|e| chebyshev((t.x, t.y), (e.x, e.y)));
        let finishing = enemy.is_some_and(|e| !e.protected && e.shield < SHOT_DAMAGE);
        let leading = enemy.is_some_and(|e| t.shield > e.shield + SHOT_DAMAGE);
        let behind = enemy.is_some_and(|e| e.shield > t.shield + SHOT_DAMAGE);
        let home_dist = chebyshev((t.x, t.y), home);
        let enemy_close = enemy.is_some_and(|e| chebyshev((t.x, t.y), (e.x, e.y)) <= CLOSE_ENEMY);
        let near_home = home_dist < HOME_HEAL_RADIUS;
        let near_line = RETREAT_SHIELD
            + (SHIELD_MAX - RETREAT_SHIELD) * (HOME_HEAL_RADIUS - home_dist) / HOME_HEAL_RADIUS;
        let shield_line = if enemy_close {
            PUNISH_SHIELD
        } else if near_home {
            near_line
        } else if finishing || leading || punish {
            PUNISH_SHIELD
        } else if behind {
            SHIELD_MAX * 2 / 3
        } else {
            RETREAT_SHIELD
        };
        let low = !camp_hot
            && !late
            && (t.energy < (home_energy + RETREAT_RESERVE).max(RETREAT_ENERGY)
                || (t.shield < shield_line && !finishing));
        let rested = camp_hot || (t.energy >= ENERGY_MAX && t.shield >= SHIELD_MAX);
        if late && self.heal {
            self.heal = false;
            self.plan_at = 0;
        }
        if low && !self.heal {
            self.heal = true;
            self.plan_at = 0;
            self.goal = home;
        } else if self.heal && (rested || (finishing && t.shield > PUNISH_SHIELD)) {
            self.heal = false;
            self.plan_at = 0;
        }

        let goal = if self.heal { home } else { self.goal(o) };
        let clock = Clock::now();
        let immediate = self.immediate_shot(m, o, t);
        let shot = self.best_shot(m, o, t);
        let nearest = o
            .enemies()
            .min_by_key(|e| chebyshev((t.x, t.y), (e.x, e.y)));
        let aimed_at = nearest.is_some_and(|e| aims_at(m, e, (t.x, t.y)));
        let distance = nearest.map_or(i32::MAX, |e| chebyshev((t.x, t.y), (e.x, e.y)));
        self.part_us[4] = clock.us();
        let mut travel = self.travel(m, o, goal, !self.heal, home_energy);
        if let Some(d) = geometry::escape_mine(&Walk::new(m, o, false), o.pos(), o.mine_cells()) {
            travel = move_buttons(d);
        }
        let travel_dir = dir_of_buttons(travel & MOVING);
        let mut evaded = false;
        let clock = Clock::now();
        let escape = self.evade(m, o, goal, travel_dir);
        self.part_us[5] = clock.us();
        if let Some(escape) = escape {
            evaded = true;
            travel = match escape {
                Escape::Stop => 0,
                Escape::Dir(d) => move_buttons(d),
            };
        }
        if !self.heal && !evaded && distance <= 48 {
            if let Some(d) = immediate {
                let trade_ok =
                    !aimed_at || nearest.is_some_and(|e| t.shield + SHOT_DAMAGE >= e.shield);
                if trade_ok {
                    return if d == t.dir {
                        BTN_FIRE
                    } else {
                        move_buttons(d) | BTN_FIRE
                    };
                }
            } else if aimed_at {
                if let Some(d) = self.break_line_step(m, o, nearest.unwrap()) {
                    travel = move_buttons(d);
                    evaded = true;
                }
            }
        }
        if !self.heal && !evaded && immediate.is_none() {
            if let Some(enemy) = nearest {
                if distance <= 40 {
                    travel = self
                        .line_step(m, o, enemy)
                        .map(move_buttons)
                        .unwrap_or(travel);
                }
            }
        }
        if self.heal {
            if in_base {
                if let Some(d) = immediate {
                    return if d == t.dir {
                        BTN_FIRE
                    } else {
                        move_buttons(d)
                    };
                }
            }
            if let Some(d) = immediate {
                if d == t.dir && travel & MOVING == move_buttons(d) {
                    return travel | BTN_FIRE;
                }
            }
            return travel;
        }

        let enemy = self.debug_target.and_then(|slot| o.enemy(slot));
        let finishing = enemy.is_some_and(|e| !e.protected && e.shield < SHOT_DAMAGE);
        let winning = enemy.is_some_and(|e| e.shield < t.shield - SHOT_DAMAGE * 2);
        let close = chebyshev((t.x, t.y), goal) <= EVADE_RADIUS;
        if let Some(d) = immediate {
            if travel & MOVING == move_buttons(d) {
                return travel | BTN_FIRE;
            }
            if d == t.dir && travel == 0 {
                return BTN_FIRE;
            }
            if travel == 0 || finishing || winning || close {
                return if d == t.dir {
                    BTN_FIRE
                } else {
                    move_buttons(d) | BTN_FIRE
                };
            }
        }
        let in_flight = MAX_SHOTS.saturating_sub(t.bullets_available as usize);
        let Some((d, _, turns)) = shot else {
            return travel;
        };
        if turns > PREDICT_FIRE_TURNS || in_flight >= 4 {
            return travel;
        }
        if travel & MOVING == move_buttons(d) || (d == t.dir && travel == 0) {
            return travel | BTN_FIRE;
        }
        if d == t.dir {
            BTN_FIRE
        } else {
            move_buttons(d) | BTN_FIRE
        }
    }

    fn home_advantage(&self, o: &Obs, home: Cell) -> bool {
        let Some(e) = o
            .enemies()
            .min_by_key(|e| chebyshev((o.me.x, o.me.y), (e.x, e.y)))
        else {
            return false;
        };
        let enemy_home = o.bases.get(e.team as usize).copied().unwrap_or(home);
        chebyshev((o.me.x, o.me.y), home) + 32 < chebyshev((e.x, e.y), enemy_home)
    }

    fn goal(&mut self, o: &Obs) -> Cell {
        let mut best: Option<(usize, i32, Cell)> = None;
        for e in o.enemies() {
            let d = chebyshev((o.me.x, o.me.y), (e.x, e.y));
            if best.is_none_or(|(_, bd, _)| d < bd) {
                best = Some((e.slot, d, (e.x, e.y)));
            }
        }
        match best {
            Some((slot, _, cell)) => {
                self.debug_target = Some(slot);
                cell
            }
            None => {
                self.debug_target = None;
                other_base(&o.bases, o.me.team, (o.me.x, o.me.y))
            }
        }
    }

    fn predict(&self, m: &dyn View, o: &Obs, e: &TankObs, turns: i32) -> Cell {
        let Some(d) = e.requested else {
            return (e.x, e.y);
        };
        if e.turn_grace > 0 && e.dir != d {
            return (e.x, e.y);
        }
        let (dx, dy) = d.delta();
        let mut left = turns;
        let mut x = e.x;
        let mut y = e.y;
        while left > 0 {
            let q = (x + dx, y + dy);
            if m.terrain(q.0, q.1).is_solid() || occupied(o, q, Some(e.slot)) {
                break;
            }
            let cost = if m.terrain(q.0, q.1).is_dirt() {
                o.rules.dig_turns.max(1)
            } else {
                1
            };
            if cost > left {
                break;
            }
            x = q.0;
            y = q.1;
            left -= cost;
        }
        (x, y)
    }

    fn immediate_shot(&self, m: &dyn View, o: &Obs, me: TankObs) -> Option<Dir> {
        let mut best: Option<(i32, Dir)> = None;
        for d in Dir::ALL {
            if d != me.dir && !can_face(m, o, self.slot, d) {
                continue;
            }
            let (mx, my) = shape(d).muzzle;
            let (dx, dy) = d.delta();
            let (mut x, mut y) = (me.x + mx, me.y + my);
            loop {
                x += dx;
                y += dy;
                if m.terrain(x, y).blocks_shots() {
                    break;
                }
                let hit = o
                    .enemies()
                    .find(|e| !e.protected && hits(e, e.x, e.y, x, y));
                let blocked = blocker(o, x, y, self.slot);
                let friendly_block = blocked.is_some_and(|j| o.tanks[j].team == o.team);
                if friendly_block {
                    break;
                }
                if let Some(enemy) = hit {
                    if enemy.shield > 0 {
                        let turn = turn_distance(me.dir, d);
                        if best.is_none_or(|(bt, _)| turn < bt) {
                            best = Some((turn, d));
                        }
                    }
                    break;
                }
                if blocked.is_some() {
                    break;
                }
            }
        }
        best.map(|(_, d)| d)
    }

    fn break_line_step(&self, m: &dyn View, o: &Obs, enemy: &TankObs) -> Option<Dir> {
        let t = o.me;
        let mut best: Option<((i32, i32, i32), Dir)> = None;
        for d in Dir::ALL {
            if !can_step(m, o, self.slot, d) || burns(m, o.pos(), d) {
                continue;
            }
            let (dx, dy) = d.delta();
            let q = (t.x + dx, t.y + dy);
            if !mine_ok(o, (t.x, t.y), q) || o.enemies().any(|e| aims_at(m, e, q)) {
                continue;
            }
            let key = (
                i32::from(!shot_from(m, o, q, d, enemy, self.slot)),
                i32::from(dangerous(m, o, q)),
                chebyshev(q, (enemy.x, enemy.y)),
            );
            if best.is_none_or(|(bk, _)| key < bk) {
                best = Some((key, d));
            }
        }
        best.map(|(_, d)| d)
    }

    fn line_step(&self, m: &dyn View, o: &Obs, enemy: &TankObs) -> Option<Dir> {
        let t = o.me;
        let mut best: Option<((i32, i32, i32), Dir)> = None;
        for d in Dir::ALL {
            if !can_step(m, o, self.slot, d) || burns(m, o.pos(), d) {
                continue;
            }
            let (dx, dy) = d.delta();
            let q = (t.x + dx, t.y + dy);
            if !mine_ok(o, (t.x, t.y), q)
                || !fits_at(m, o, q, d, self.slot)
                || !shot_from(m, o, q, d, enemy, self.slot)
            {
                continue;
            }
            let key = (
                i32::from(dangerous(m, o, q)),
                chebyshev(q, (enemy.x, enemy.y)),
                turn_distance(t.dir, d),
            );
            if best.is_none_or(|(bk, _)| key < bk) {
                best = Some((key, d));
            }
        }
        best.map(|(_, d)| d)
    }

    fn best_shot(&self, m: &dyn View, o: &Obs, me: TankObs) -> Option<(Dir, i32, i32)> {
        let mut best: Option<(i32, Dir, i32)> = None;
        for d in Dir::ALL {
            if d != me.dir && !can_face(m, o, self.slot, d) {
                continue;
            }
            let (mx, my) = shape(d).muzzle;
            let (dx, dy) = d.delta();
            let mut bx = me.x + mx;
            let mut by = me.y + my;
            let mut hit: Option<(usize, i32)> = None;
            let step = o.rules.bullet_step_turns.max(1);
            'aim: for turns in 1..=AIM_TURNS {
                for _ in 0..step {
                    bx += dx;
                    by += dy;
                    if m.terrain(bx, by).blocks_shots() {
                        break 'aim;
                    }
                    let blocked = blocker(o, bx, by, self.slot);
                    if blocked.is_some_and(|j| o.tanks[j].team == o.team) {
                        break 'aim;
                    }
                    for e in o.enemies() {
                        if e.protected {
                            continue;
                        }
                        let (ex, ey) = self.predict(m, o, e, turns);
                        if hits(e, ex, ey, bx, by) {
                            hit = Some((e.slot, turns));
                            break;
                        }
                    }
                    if hit.is_some() || blocked.is_some() {
                        break 'aim;
                    }
                }
            }
            let Some((slot, turns)) = hit else {
                continue;
            };
            let e = o.enemy(slot).expect("hit enemy");
            let mut score = SHOT_DAMAGE * 100 / (10 + turns * 4);
            if e.shield <= SHOT_DAMAGE {
                score += SHOT_DAMAGE * 10;
            }
            if best.is_none_or(|(bs, _, _)| score > bs) {
                best = Some((score, d, turns));
            }
        }
        best.map(|(score, d, turns)| (d, score, turns))
    }

    fn travel(&mut self, m: &dyn View, o: &Obs, goal: Cell, attack: bool, home_energy: i32) -> u8 {
        let pos = (o.me.x, o.me.y);
        if chebyshev(pos, goal) <= ARRIVE_RADIUS {
            return 0;
        }
        let price = self.price(o, home_energy, attack);
        self.debug_price = price;
        self.follow.advance(pos);
        if o.turn >= self.plan_at {
            let goal_changed = chebyshev(self.goal, goal) > 4 || self.goal_price != price;
            if goal_changed || !self.long_usable(pos, goal) {
                self.plan(m, o, goal, price);
                self.follow.set_long(self.path.clone());
                self.goal = goal;
                self.goal_price = price;
            }
            self.plan_at = o.turn + ROUTE_DECIDE_TURNS;
        }
        if self.follow.window_due(u64::from(o.turn)) {
            let clock = Clock::now();
            let costs = avoid_cells(m, o, pos);
            let planner = &mut self.field.planner;
            self.follow
                .replan_window(planner, u64::from(o.turn), pos, price, &costs);
            self.part_us[3] = clock.us();
        }
        let clock = Clock::now();
        let path = self.follow.path();
        let reverse_ok = self.blocked >= REVERSE_AFTER + self.slot as u32 * REVERSE_SLOT;
        let step = if path.len() > 1 {
            let priced = self.follow.window().len() > 1;
            step_dir(&Walk::new(m, o, true), pos, path, reverse_ok, priced)
        } else {
            step_out(&Walk::new(m, o, true), pos, goal)
        };
        self.part_us[6] = clock.us();
        let Some(d) = step else {
            return 0;
        };
        let mut b = move_buttons(d);
        if attack && digs_ahead(m, o.pos(), o.me.dir) {
            b |= BTN_FIRE;
        }
        b
    }

    fn long_usable(&self, pos: Cell, goal: Cell) -> bool {
        let long = self.follow.long();
        let Some(&end) = long.last() else {
            return false;
        };
        let remaining = long.len().saturating_sub(1);
        let allow = if remaining > WINDOW_RADIUS as usize {
            LONG_REUSE_FAR
        } else {
            LONG_REUSE_NEAR
        };
        chebyshev(end, goal) <= allow && long.iter().any(|&c| chebyshev(c, pos) <= LONG_REJOIN)
    }

    fn sync_match(&mut self, m: &Match) {
        let start = (m.tanks[self.slot].x, m.tanks[self.slot].y);
        let clock = Clock::now();
        if self.field.sync(m, start, self.goal) {
            self.home = None;
            self.follow.set_long(Vec::new());
        }
        self.part_us[7] = self.part_us[7].saturating_add(clock.us());
    }

    fn plan(&mut self, m: &dyn View, o: &Obs, goal: Cell, price: u64) {
        let start = (o.me.x, o.me.y);
        self.path.clear();
        self.path.push(start);
        let goal = clear_goal(m, o, goal);
        if start == goal {
            return;
        }
        let clock = Clock::now();
        if let Some(route) = self.field.planner.route(start, goal, price) {
            self.path = route.path;
            self.part_us[2] += clock.us();
            return;
        }
        if chebyshev(start, goal) <= WINDOW_RADIUS {
            let costs = avoid_cells(m, o, start);
            if let Some(window) =
                self.field
                    .planner
                    .window_to_costs(start, price, goal, WINDOW_RADIUS, &costs)
            {
                self.path = window.path;
            }
        }
        self.part_us[2] += clock.us();
    }

    fn price(&self, o: &Obs, home_energy: i32, attack: bool) -> u64 {
        if !attack || o.me.energy - home_energy - RETREAT_RESERVE <= 0 {
            FREE_PRICE
        } else {
            BALANCED_PRICE
        }
    }

    fn home_energy(&mut self, m: &dyn View, o: &Obs, home: Cell) -> i32 {
        let pos = (o.me.x, o.me.y);
        let planner = &mut self.field.planner;
        let field = self
            .home
            .get_or_insert_with(|| planner.home_field(home, FREE_PRICE));
        let Some(path) = field.path(&mut self.field.planner, pos) else {
            return 0;
        };
        let drain = o.rules.drain();
        let full_energy = path.iter().map(|&c| drain.cell(m, c)).sum::<i32>()
            + chebyshev(*path.last().unwrap_or(&home), home) * drain.dig();
        full_energy * ENERGY_MAX / FULL_ENERGY
    }

    fn evade(&self, m: &dyn View, o: &Obs, goal: Cell, travel: Option<Dir>) -> Option<Escape> {
        if !self.threatened(m, o, travel) {
            return None;
        }
        if !self.threatened(m, o, None) {
            return Some(Escape::Stop);
        }
        let mut best: Option<(i32, Dir)> = None;
        for d in Dir::ALL {
            let (dx, dy) = d.delta();
            let q = (o.me.x + dx, o.me.y + dy);
            if !can_step(m, o, self.slot, d)
                || burns(m, o.pos(), d)
                || !mine_ok(o, (o.me.x, o.me.y), q)
                || self.threatened(m, o, Some(d))
            {
                continue;
            }
            let key = chebyshev(q, goal);
            if best.is_none_or(|(bk, _)| key < bk) {
                best = Some((key, d));
            }
        }
        best.map(|(_, d)| Escape::Dir(d))
    }

    fn threatened(&self, m: &dyn View, o: &Obs, dir: Option<Dir>) -> bool {
        let (dx, dy) = dir.map_or((0, 0), Dir::delta);
        let (mut x, mut y) = (o.me.x, o.me.y);
        let mut bullets: Vec<(i32, i32, Dir, bool)> = o
            .bullets
            .iter()
            .filter(|b| b.team != o.team)
            .map(|b| (b.x, b.y, b.dir, true))
            .collect();
        let turn_delay = i32::from(dir.is_some_and(|d| d != o.me.dir));
        let step = o.rules.bullet_step_turns.max(1);
        for turn in 1..=EVADE_TURNS + turn_delay {
            for _ in 0..step {
                for b in &mut bullets {
                    if !b.3 {
                        continue;
                    }
                    let (bx, by) = b.2.delta();
                    b.0 += bx;
                    b.1 += by;
                    if m.terrain(b.0, b.1).blocks_shots() {
                        b.3 = false;
                        continue;
                    }
                    if distance(x - b.0, y - b.1) < 4 {
                        return true;
                    }
                }
            }
            if turn > turn_delay {
                let q = (x + dx, y + dy);
                if (dx != 0 || dy != 0)
                    && !m.terrain(q.0, q.1).is_solid()
                    && !occupied(o, q, Some(o.me.slot))
                {
                    x = q.0;
                    y = q.1;
                }
            }
        }
        false
    }
}

impl Brain for GoodboyBot {
    fn decision_due(&self, turn: u32) -> bool {
        self.ready(turn)
    }

    fn observe(&mut self) {
        self.held = 0;
        self.decide_at = 0;
    }

    fn overlay(&self) -> BotOverlay {
        let mut text = vec![
            format!(
                "P{} goodboy {} {}",
                self.slot + 1,
                if self.heal { "heal" } else { "attack" },
                self.debug_price
            ),
            format!("goal {},{}", self.goal.0, self.goal.1),
        ];
        if let Some(slot) = self.debug_target {
            text.push(format!("target P{}", slot + 1));
        }
        let t = &self.timings;
        text.push(format!(
            "gbot max8 obs {:.2} home {:.2} plan {:.2} win {:.2}",
            t.observe.max() as f64 / 1000.0,
            t.home.max() as f64 / 1000.0,
            t.plan.max() as f64 / 1000.0,
            t.window.max() as f64 / 1000.0
        ));
        text.push(format!(
            "gbot fight {:.2} evade {:.2} steer {:.2} terr {:.2}",
            t.combat.max() as f64 / 1000.0,
            t.evade.max() as f64 / 1000.0,
            t.steer.max() as f64 / 1000.0,
            t.terrain.max() as f64 / 1000.0
        ));
        BotOverlay {
            long_route: self.follow.long().to_vec(),
            short_route: self.follow.window().to_vec(),
            target: Some(self.goal),
            points: Vec::new(),
            text,
        }
    }

    fn buttons(&mut self, m: &Match) -> u8 {
        if !m.tanks[self.slot].alive || m.over {
            return self.idle();
        }
        if !self.ready((m.tick / u64::from(BOT_TURN_TICKS)) as u32) {
            return self.held;
        }
        self.part_us = [0; 8];
        let clock = Clock::now();
        self.obs.fill(m, self.slot);
        self.part_us[0] = clock.us();
        self.sync_match(m);
        self.decide_now(m)
    }

    fn clone_box(&self) -> Box<dyn Brain> {
        Box::new(self.clone())
    }
}

fn route_tiles(m: &Match) -> Vec<u8> {
    let mut tiles = Vec::with_capacity((m.world.w * m.world.h) as usize);
    for y in 0..m.world.h {
        for x in 0..m.world.w {
            tiles.push(m.terrain(x, y).code());
        }
    }
    tiles
}

fn other_base(bases: &[Cell], team: u8, at: Cell) -> Cell {
    bases
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != team as usize)
        .min_by_key(|(_, base)| chebyshev(at, **base))
        .map(|(_, base)| *base)
        .unwrap_or(at)
}

fn dir_of_buttons(buttons: u8) -> Option<Dir> {
    Dir::ALL.into_iter().find(|d| move_buttons(*d) == buttons)
}

fn fits_at(m: &dyn View, o: &Obs, pos: Cell, d: Dir, slot: usize) -> bool {
    shape(d)
        .pixels
        .iter()
        .all(|&(px, py, _)| !m.terrain(pos.0 + px, pos.1 + py).is_solid())
        && !o.tanks.iter().any(|t| {
            t.slot != slot && t.alive && overlaps(shape(d), pos.0, pos.1, shape(t.dir), t.x, t.y)
        })
}

fn hits(e: &TankObs, ex: i32, ey: i32, x: i32, y: i32) -> bool {
    shape(e.dir).covers(x - ex, y - ey)
}

fn shot_from(m: &dyn View, o: &Obs, pos: Cell, d: Dir, enemy: &TankObs, slot: usize) -> bool {
    let (mx, my) = shape(d).muzzle;
    let (dx, dy) = d.delta();
    let (mut x, mut y) = (pos.0 + mx, pos.1 + my);
    loop {
        x += dx;
        y += dy;
        if m.terrain(x, y).blocks_shots() {
            return false;
        }
        if hits(enemy, enemy.x, enemy.y, x, y) {
            return true;
        }
        if blocker(o, x, y, slot).is_some() {
            return false;
        }
    }
}

fn blocker(o: &Obs, x: i32, y: i32, shooter: usize) -> Option<usize> {
    let team = o.tanks.get(shooter)?.team;
    o.tanks.iter().position(|t| {
        t.alive
            && t.slot != shooter
            && !(o.friendly_fire_passes && t.team == team)
            && shape(t.dir).covers(x - t.x, y - t.y)
    })
}

fn occupied(o: &Obs, cell: Cell, ignore: Option<usize>) -> bool {
    o.tanks.iter().any(|t| {
        t.alive
            && Some(t.slot) != ignore
            && shape(t.dir)
                .pixels
                .iter()
                .any(|&(px, py, _)| (t.x + px, t.y + py) == cell)
    })
}

fn avoid_cells(m: &dyn View, o: &Obs, pos: Cell) -> Cells {
    let mut costs = Vec::new();
    let others = o
        .tanks
        .iter()
        .filter(|t| t.slot != o.me.slot && t.alive)
        .map(|t| ((t.x, t.y), t.dir));
    block_tanks(&mut costs, pos, others);
    let armed = o.mines.iter().filter(|mine| mine.arm <= MINE_WARN_TURNS);
    block_mines(&mut costs, pos, armed.map(|mine| (mine.x, mine.y)));
    danger_cells(m, &mut costs, pos, o.shooters(), o.shots());
    tidy(costs)
}

fn aims_at(m: &dyn View, enemy: &TankObs, pos: Cell) -> bool {
    ray_hits(m, muzzle((enemy.x, enemy.y), enemy.dir), enemy.dir, pos)
}

fn dangerous(m: &dyn View, o: &Obs, pos: Cell) -> bool {
    exposed(m, pos, o.shooters(), o.shots())
}

fn mine_ok(o: &Obs, from: Cell, to: Cell) -> bool {
    geometry::mine_ok(o.mine_cells(), from, to)
}

fn mine_at(o: &Obs, pos: Cell) -> bool {
    geometry::mine_at(o.mine_cells(), pos)
}

fn clear_goal(m: &dyn View, o: &Obs, goal: Cell) -> Cell {
    geometry::clear_goal(goal, |(x, y)| {
        if x < 0 || y < 0 || x >= m.w() || y >= m.h() {
            return true;
        }
        let tile = m.terrain(x, y);
        tile.is_solid()
            || tile.is_lava()
            || occupied(o, (x, y), Some(o.me.slot))
            || mine_at(o, (x, y))
            || !fits_any_facing(m, x, y)
    })
}

struct Walk<'a> {
    view: &'a dyn View,
    obs: &'a Obs,
    avoid_danger: bool,
}

impl<'a> Walk<'a> {
    fn new(view: &'a dyn View, obs: &'a Obs, avoid_danger: bool) -> Self {
        Walk {
            view,
            obs,
            avoid_danger,
        }
    }
}

impl Footing for Walk<'_> {
    fn can_step(&self, d: Dir) -> bool {
        can_step(self.view, self.obs, self.obs.me.slot, d)
    }

    fn burns(&self, d: Dir) -> bool {
        burns(self.view, self.obs.pos(), d)
    }

    fn mine_ok(&self, from: Cell, to: Cell) -> bool {
        mine_ok(self.obs, from, to)
    }

    fn exposed(&self, cell: Cell) -> bool {
        self.avoid_danger && dangerous(self.view, self.obs, cell)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tunneler_core::bot::Bots;
    use tunneler_core::config::{Driver, GameConfig};

    #[test]
    fn a_lined_shot_counts_the_enemy_as_the_target() {
        let mut m = Match::new(GameConfig::faithful_original(1));
        m.paint_rect(Terrain::Empty, 80, 90, 80, 21);
        m.tanks[0].x = 100;
        m.tanks[0].y = 100;
        m.tanks[0].dir = Dir::E;
        m.tanks[1].x = 130;
        m.tanks[1].y = 100;
        m.tanks[1].dir = Dir::W;
        let bot = GoodboyBot::new(0, &m);
        let mut o = Obs::empty();
        o.fill(&m, 0);
        assert_eq!(bot.immediate_shot(&m, &o, o.me), Some(Dir::E));
        assert!(bot.best_shot(&m, &o, o.me).is_some());
    }

    #[test]
    fn the_overlay_reports_goodboy_part_timings() {
        let m = Match::new(GameConfig::faithful_original(1));
        let bot = GoodboyBot::new(0, &m);
        assert!(bot
            .overlay()
            .text
            .iter()
            .any(|line| line.starts_with("gbot max8")));
    }

    #[test]
    fn a_third_team_has_a_goal() {
        let mut config = GameConfig::faithful_original(1);
        config.teams = 3;
        config.team_of_tank = vec![0, 1, 2];
        let m = Match::new(config);
        let bot = GoodboyBot::new(2, &m);
        assert_ne!(bot.goal, (m.tanks[2].x, m.tanks[2].y));
    }

    #[test]
    fn a_dirt_variant_then_open_does_not_corrupt_the_planner() {
        let m = Match::new(GameConfig::faithful_original(1));
        let mut bot = GoodboyBot::new(0, &m);
        bot.apply_terrain(&[(100, 100, 2)]);
        bot.apply_terrain(&[(100, 100, 0)]);
    }

    #[test]
    fn a_close_enemy_behind_a_wall_does_not_stall_the_chase() {
        for x in [119, 132] {
            let mut m = Match::new(GameConfig::faithful_original(1));
            m.paint_rect(Terrain::Empty, 80, 60, 80, 80);
            m.paint_rect(Terrain::Rock, 115, 95, 1, 15);
            m.tanks[0].x = x;
            m.tanks[0].y = 102;
            m.tanks[0].dir = Dir::E;
            m.tanks[1].x = 100;
            m.tanks[1].y = 99;
            m.tanks[1].dir = Dir::N;
            m.base_centers[1] = (100, 99);
            let mut config = m.config.clone();
            config.drivers = vec![Driver::Human, Driver::Goodboy];
            let mut bots = Bots::from_config(&config, &m, Some(brain));
            for _ in 0..400 {
                m.set_input(0, 0);
                m.step();
                bots.apply(&mut m);
            }
            assert!(
                !m.tanks[0].alive,
                "the chase stalled with the enemy at x={x}"
            );
        }
    }
}
