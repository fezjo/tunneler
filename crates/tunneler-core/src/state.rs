use std::collections::VecDeque;

use crate::map;
use crate::mine::{Mine, Pickup};
use crate::projectile::{Bullet, Particle};
use crate::rng::Pcg32;
use crate::shape::Dir;
use crate::sim::{ring_index, Match, Paint, TankPose, MAX_LAG_TICKS};
use crate::tank::{NoClip, Stats, Tank, SPEED_MAX, SPEED_MIN};
use crate::world::{Terrain, World};

type Fail = &'static str;

pub(crate) fn write_tank(w: &mut Writer, t: &Tank) {
    w.u8(t.team);
    w.i32(t.x);
    w.i32(t.y);
    w.dir(t.dir);
    w.bool(t.alive);
    w.i32(t.energy);
    w.i32(t.shield);
    w.i32(t.speed);
    w.u8(t.buttons);
    w.opt_dir(t.requested);
    w.u32(t.turn_grace);
    w.i32(t.move_acc);
    w.u32(t.fire_cooldown);
    w.bool(t.has_mine);
    w.bool(t.mine_base.is_some());
    if let Some((x, y)) = t.mine_base {
        w.i32(x);
        w.i32(y);
    }
    w.i32(t.spawn.0);
    w.i32(t.spawn.1);
    w.u32(t.respawn_timer);
    w.u32(t.invulnerable_ticks);
    w.u32(t.camp);
    w.u32(t.away);
    w.u32(t.camp_cleared);
    w.i32(t.static_timer);
    w.bool(t.god);
    w.u8(t.no_clip.code());
    w.bool(t.unlimited_mines);
    w.bool(t.reveal_mines);
    w.bool(t.rainbow);
    w.bool(t.visited_enemy_base);
    w.stats(&t.stats);
    let raw = t.input_raw();
    w.u32(raw.len() as u32);
    for &state in raw {
        w.opt_dir(state);
    }
}

fn read_tank(r: &mut Reader, t: &mut Tank, teams: usize) -> Result<(), Fail> {
    t.team = r.u8()?;
    if t.team as usize >= teams {
        return Err("bad team");
    }
    t.x = r.i32()?;
    t.y = r.i32()?;
    t.dir = r.dir()?;
    t.alive = r.bool()?;
    t.energy = r.i32()?;
    t.shield = r.i32()?;
    t.speed = r.i32()?;
    if !(SPEED_MIN..=SPEED_MAX).contains(&t.speed) {
        return Err("bad speed");
    }
    t.buttons = r.u8()?;
    t.requested = r.opt_dir()?;
    t.turn_grace = r.u32()?;
    t.move_acc = r.i32()?;
    t.fire_cooldown = r.u32()?;
    t.has_mine = r.bool()?;
    t.mine_base = if r.bool()? {
        Some((r.i32()?, r.i32()?))
    } else {
        None
    };
    t.spawn = (r.i32()?, r.i32()?);
    t.respawn_timer = r.u32()?;
    t.invulnerable_ticks = r.u32()?;
    t.camp = r.u32()?;
    t.away = r.u32()?;
    t.camp_cleared = r.u32()?;
    t.static_timer = r.i32()?;
    t.god = r.bool()?;
    t.no_clip = NoClip::from_code(r.u8()?);
    t.unlimited_mines = r.bool()?;
    t.reveal_mines = r.bool()?;
    t.rainbow = r.bool()?;
    t.visited_enemy_base = r.bool()?;
    t.stats = r.stats()?;
    let mut raw = VecDeque::new();
    for _ in 0..r.u32()? {
        raw.push_back(r.opt_dir()?);
    }
    t.set_input_raw(raw);
    Ok(())
}

fn for_each_set_bit(bits: &[u8], n: usize, mut set: impl FnMut(usize)) {
    for (byte_index, &byte) in bits.iter().enumerate() {
        let mut value = byte;
        while value != 0 {
            let bit = value.trailing_zeros() as usize;
            let index = byte_index * 8 + bit;
            if index < n {
                set(index);
            }
            value &= value - 1;
        }
    }
}

pub fn encode_state(m: &Match) -> Vec<u8> {
    let mut w = Writer { buf: Vec::new() };
    w.u64(m.tick);
    w.u32(m.round);
    w.u32(m.round_end);
    w.bool(m.over);
    w.bool(m.unlimited_shots);
    let (state, inc) = m.rng.state();
    w.u64(state);
    w.u64(inc);
    w.u32(m.base_centers.len() as u32);
    w.u32(m.tanks.len() as u32);
    w.u32s(&m.round_wins);
    w.u32s(&m.respawns_left);

    w.u32(m.painted.len() as u32);
    for paint in &m.painted {
        match *paint {
            Paint::Rect {
                terrain,
                x,
                y,
                w: width,
                h,
            } => {
                w.u8(0);
                w.u8(terrain.code());
                w.i32(x);
                w.i32(y);
                w.i32(width);
                w.i32(h);
            }
            Paint::Line {
                terrain,
                x0,
                y0,
                x1,
                y1,
                width,
            } => {
                w.u8(1);
                w.u8(terrain.code());
                w.i32(x0);
                w.i32(y0);
                w.i32(x1);
                w.i32(y1);
                w.i32(width);
            }
        }
    }

    let n = (m.world.w * m.world.h) as usize;
    let stained = m.world.stained() != 0;
    w.bytes(m.world.empty_bits());
    w.bool(stained);
    let changed = m.world.changed_cells();
    if stained {
        let mut stain_bits = vec![0u8; n.div_ceil(8)];
        let mut stained_cells: Vec<usize> = changed
            .iter()
            .map(|&cell| cell as usize)
            .filter(|&i| m.world.stains()[i] != u8::MAX)
            .collect();
        stained_cells.sort_unstable();
        let mut stain_owners = Vec::new();
        for i in stained_cells {
            stain_bits[i / 8] |= 1 << (i % 8);
            stain_owners.push(m.world.stains()[i]);
        }
        w.bytes(&stain_bits);
        w.u32(stain_owners.len() as u32);
        w.bytes(&stain_owners);
    }
    let mut dug: Vec<(u32, u8)> = changed
        .iter()
        .filter_map(|&cell| {
            let owner = m.world.dug_at(cell as usize);
            (owner != u8::MAX).then_some((cell, owner))
        })
        .collect();
    dug.sort_unstable();
    w.u32(dug.len() as u32);
    for (cell, owner) in dug {
        w.u32(cell);
        w.u8(owner);
    }

    for t in &m.tanks {
        write_tank(&mut w, t);
    }
    w.u32s(&m.damage);
    w.u32s(&m.damage_credit);
    w.u32s(&m.damage_banked);
    for stats in m.round_start.iter().chain(&m.last_round) {
        w.stats(stats);
    }
    for &won in &m.last_round_won {
        w.bool(won);
    }

    w.u32(m.bullets.len() as u32);
    for b in &m.bullets {
        w.u32(b.owner as u32);
        w.i32(b.x);
        w.i32(b.y);
        w.dir(b.dir);
        w.i32(b.steps);
    }

    w.u32(m.particles.len() as u32);
    for p in &m.particles {
        w.i32(p.x);
        w.i32(p.y);
        w.i32(p.vx);
        w.i32(p.vy);
        w.i32(p.age);
        w.i32(p.life);
        w.u8(p.owner);
    }

    w.u32(m.mines.len() as u32);
    for mine in &m.mines {
        w.i32(mine.x);
        w.i32(mine.y);
        w.u8(mine.owner);
        w.u32(mine.owner_slot as u32);
        w.u32(mine.arm);
    }

    w.u32(m.pickups.len() as u32);
    for pickup in &m.pickups {
        w.i32(pickup.x);
        w.i32(pickup.y);
        w.i32(pickup.base.0);
        w.i32(pickup.base.1);
        w.u32(pickup.respawn);
    }

    w.u32(m.history_len as u32);
    for ticks_ago in 1..=m.history_len {
        for ring in &m.history {
            let pose = ring[ring_index(m.tick, ticks_ago)];
            w.i32(pose.x);
            w.i32(pose.y);
            w.dir(pose.dir);
            w.bool(pose.alive);
        }
    }
    w.buf
}

pub fn restore_state(m: &mut Match, bytes: &[u8]) -> Result<(), Fail> {
    restore_state_with_base(m, bytes, None)
}

/// Restore a snapshot, reusing a pristine base world when one is supplied.
/// The base skips map generation; its dimensions must match the match. The
/// match is untouched unless the whole snapshot parses.
pub fn restore_state_with_base(
    m: &mut Match,
    bytes: &[u8],
    base: Option<&World>,
) -> Result<(), Fail> {
    let mut r = Reader { buf: bytes, pos: 0 };
    let tick = r.u64()?;
    let round = r.u32()?;
    let round_end = r.u32()?;
    let over = r.bool()?;
    let unlimited_shots = r.bool()?;
    let rng_state = r.u64()?;
    let rng_inc = r.u64()?;
    let teams = m.base_centers.len();
    if r.u32()? as usize != teams {
        return Err("team count mismatch");
    }
    let count = m.tanks.len();
    if r.u32()? as usize != count {
        return Err("tank count mismatch");
    }
    let round_wins = r.u32s(teams)?;
    let respawns_left = r.u32s(teams)?;

    let (w, h) = (m.config.rules.world_w, m.config.rules.world_h);
    let n = (w * h) as usize;
    let mut painted = Vec::new();
    for _ in 0..r.u32()? {
        let tag = r.u8()?;
        let terrain = Terrain::from_code(r.u8()?).ok_or("bad painted terrain")?;
        painted.push(match tag {
            0 => Paint::Rect {
                terrain,
                x: r.i32()?,
                y: r.i32()?,
                w: r.i32()?,
                h: r.i32()?,
            },
            1 => Paint::Line {
                terrain,
                x0: r.i32()?,
                y0: r.i32()?,
                x1: r.i32()?,
                y1: r.i32()?,
                width: r.i32()?,
            },
            _ => return Err("bad paint kind"),
        });
    }
    let empty_bitmap = r.take(n.div_ceil(8))?;
    let stain = if r.bool()? {
        let bits = r.take(n.div_ceil(8))?;
        let count = r.u32()? as usize;
        let owners = r.take(count)?;
        let mut set = 0;
        for_each_set_bit(bits, n, |_| set += 1);
        if set != count {
            return Err("truncated stains");
        }
        Some((bits, owners))
    } else {
        None
    };
    let mut dug = Vec::new();
    for _ in 0..r.u32()? {
        let cell = r.u32()? as usize;
        let owner = r.u8()?;
        if owner == u8::MAX || cell >= n {
            return Err("bad dug cell");
        }
        dug.push((cell, owner));
    }

    let mut tanks = m.tanks.clone();
    for tank in &mut tanks {
        read_tank(&mut r, tank, teams)?;
    }
    let damage = r.u32s(count * count)?;
    let damage_credit = r.u32s(count * count)?;
    let damage_banked = r.u32s(count * count)?;
    let round_start = r.stats_list(count)?;
    let last_round = r.stats_list(count)?;
    let mut last_round_won = Vec::new();
    for _ in 0..count {
        last_round_won.push(r.bool()?);
    }

    let mut bullets = Vec::new();
    for _ in 0..r.u32()? {
        let owner = r.u32()? as usize;
        if owner >= count {
            return Err("bad bullet owner");
        }
        bullets.push(Bullet {
            owner,
            x: r.i32()?,
            y: r.i32()?,
            dir: r.dir()?,
            steps: r.i32()?,
        });
    }

    let mut particles = Vec::new();
    for _ in 0..r.u32()? {
        particles.push(Particle {
            x: r.i32()?,
            y: r.i32()?,
            vx: r.i32()?,
            vy: r.i32()?,
            age: r.i32()?,
            life: r.i32()?,
            owner: r.u8()?,
        });
    }

    let mut mines = Vec::new();
    for _ in 0..r.u32()? {
        let mine = Mine {
            x: r.i32()?,
            y: r.i32()?,
            owner: r.u8()?,
            owner_slot: r.u32()? as usize,
            arm: r.u32()?,
        };
        if mine.owner_slot >= count || mine.owner as usize >= teams {
            return Err("bad mine owner");
        }
        if mine.arm > crate::mine::ARM_SECONDS * m.tuning.ticks_per_second {
            return Err("bad mine arm");
        }
        mines.push(mine);
    }

    let mut pickups = Vec::new();
    for _ in 0..r.u32()? {
        pickups.push(Pickup {
            x: r.i32()?,
            y: r.i32()?,
            base: (r.i32()?, r.i32()?),
            respawn: r.u32()?,
        });
    }

    let history_len = r.u32()? as usize;
    if history_len > MAX_LAG_TICKS || history_len as u64 > tick {
        return Err("bad history length");
    }
    let mut history = Vec::new();
    for _ in 0..history_len * count {
        history.push(TankPose {
            x: r.i32()?,
            y: r.i32()?,
            dir: r.dir()?,
            alive: r.bool()?,
        });
    }

    let mut world = match base {
        Some(base)
            if base.w == m.config.rules.world_w
                && base.h == m.config.rules.world_h
                && base.layout_id == m.world.layout_id
                && m.world.w == base.w
                && m.world.h == base.h =>
        {
            let mut world = std::mem::replace(&mut m.world, World::new(0, 0, Terrain::Empty));
            world.reset_from_base(base);
            world
        }
        _ => {
            let layout = map::generate(&m.config, &mut Pcg32::new(m.config.rules.seed));
            m.base_centers = layout.base_centers;
            m.spawn_dirs = layout.spawn_dirs;
            m.egg = layout.egg;
            m.bridge_landings = layout.bridge_landings;
            layout.world
        }
    };
    for paint in &painted {
        paint.apply(&mut world);
    }
    for_each_set_bit(empty_bitmap, n, |i| {
        world.set_index(i, Terrain::Empty);
    });
    if let Some((bits, owners)) = stain {
        let mut oi = 0;
        for_each_set_bit(bits, n, |i| {
            world.set_stain_index(i, owners[oi]);
            oi += 1;
        });
    }
    for (cell, owner) in dug {
        let (x, y) = ((cell % w as usize) as i32, (cell / w as usize) as i32);
        world.set_dug(x, y, owner);
    }

    m.tick = tick;
    m.round = round;
    m.round_end = round_end;
    m.over = over;
    m.unlimited_shots = unlimited_shots;
    m.round_wins = round_wins;
    m.respawns_left = respawns_left;
    m.rng.set_state(rng_state, rng_inc);
    m.world = world;
    m.painted = painted;
    m.terrain_revision += 1;
    m.config.team_of_tank = tanks.iter().map(|t| t.team).collect();
    m.tanks = tanks;
    m.damage = damage;
    m.damage_credit = damage_credit;
    m.damage_banked = damage_banked;
    m.round_start = round_start;
    m.last_round = last_round;
    m.last_round_won = last_round_won;
    m.bullets = bullets;
    m.particles = particles;
    m.mines = mines;
    m.pickups = pickups;
    m.kill_events.clear();
    m.rebuild_fragments();
    m.history_len = history_len;
    for (i, &pose) in history.iter().enumerate() {
        let ticks_ago = i / count + 1;
        m.history[i % count][ring_index(tick, ticks_ago)] = pose;
    }
    Ok(())
}

pub(crate) struct Writer {
    pub(crate) buf: Vec<u8>,
}

impl Writer {
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn bool(&mut self, v: bool) {
        self.u8(v as u8);
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn bytes(&mut self, v: &[u8]) {
        self.buf.extend_from_slice(v);
    }
    fn dir(&mut self, d: Dir) {
        self.u8(d as u8);
    }
    fn opt_dir(&mut self, d: Option<Dir>) {
        self.u8(d.map_or(NO_DIR, |d| d as u8));
    }
    fn u32s(&mut self, values: &[u32]) {
        for &v in values {
            self.u32(v);
        }
    }
    fn stats(&mut self, s: &Stats) {
        self.u32s(&s.0);
    }
}

const NO_DIR: u8 = u8::MAX;

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Fail> {
        let end = self.pos.checked_add(n).ok_or("truncated state")?;
        let slice = self.buf.get(self.pos..end).ok_or("truncated state")?;
        self.pos = end;
        Ok(slice)
    }
    fn u8(&mut self) -> Result<u8, Fail> {
        Ok(self.take(1)?[0])
    }
    fn bool(&mut self) -> Result<bool, Fail> {
        Ok(self.u8()? != 0)
    }
    fn u32(&mut self) -> Result<u32, Fail> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, Fail> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, Fail> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn dir(&mut self) -> Result<Dir, Fail> {
        Dir::from_index(self.u8()?).ok_or("bad direction")
    }
    fn opt_dir(&mut self) -> Result<Option<Dir>, Fail> {
        match self.u8()? {
            NO_DIR => Ok(None),
            b => Dir::from_index(b).map(Some).ok_or("bad direction"),
        }
    }
    fn u32s(&mut self, len: usize) -> Result<Vec<u32>, Fail> {
        (0..len).map(|_| self.u32()).collect()
    }
    fn stats(&mut self) -> Result<Stats, Fail> {
        let mut stats = Stats::default();
        for v in &mut stats.0 {
            *v = self.u32()?;
        }
        Ok(stats)
    }
    fn stats_list(&mut self, len: usize) -> Result<Vec<Stats>, Fail> {
        (0..len).map(|_| self.stats()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GameConfig, StainMode};
    use crate::input::{BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP};
    use crate::sim::{KillEvent, MAX_LAG_TICKS};
    use crate::tank::Stat;
    use crate::world::Terrain;

    fn buttons(rng: &mut u64) -> u8 {
        *rng = rng
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let dirs = [BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT];
        let mut b = dirs[(*rng >> 33) as usize % 4];
        if (*rng >> 5) & 1 == 1 {
            b |= BTN_FIRE;
        }
        b
    }

    fn match_pair() -> (Match, Match) {
        let config = GameConfig::faithful_original(11);
        (Match::new(config.clone()), Match::new(config))
    }

    fn apply(m: &mut Match, a: u8, b: u8) {
        m.set_input(0, a);
        m.set_input(1, b);
        m.step();
    }

    #[test]
    fn state_round_trips() {
        let (mut a, mut b) = match_pair();
        let mut rng = 12345;
        for _ in 0..200 {
            let (x, y) = (buttons(&mut rng), buttons(&mut rng));
            apply(&mut a, x, y);
        }
        a.set_speed(0, 5);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.tick, b.tick);
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn a_snapshot_naming_a_missing_tank_or_team_is_rejected() {
        let (mut a, mut b) = match_pair();
        a.bullets.push(Bullet {
            owner: 200,
            x: 10,
            y: 10,
            dir: Dir::E,
            steps: 0,
        });
        assert!(restore_state(&mut b, &encode_state(&a)).is_err());

        a.bullets.clear();
        a.mines.push(Mine {
            x: 10,
            y: 10,
            owner: 0,
            owner_slot: 99,
            arm: 0,
        });
        assert!(restore_state(&mut b, &encode_state(&a)).is_err());

        a.mines[0].owner_slot = 0;
        a.mines[0].arm = u32::MAX;
        assert!(restore_state(&mut b, &encode_state(&a)).is_err());

        a.mines.clear();
        a.tanks[0].team = 200;
        assert!(restore_state(&mut b, &encode_state(&a)).is_err());
    }

    #[test]
    fn a_rejected_snapshot_leaves_the_match_untouched() {
        let (mut a, mut b) = match_pair();
        for _ in 0..50 {
            apply(&mut a, BTN_UP, BTN_DOWN);
        }
        let mut bytes = encode_state(&a);
        bytes.truncate(bytes.len() - 1);
        let before = b.hash();
        assert!(restore_state(&mut b, &bytes).is_err());
        assert_eq!(b.hash(), before);
    }

    #[test]
    fn a_pristine_base_world_restores_the_same_state() {
        let (mut a, source) = match_pair();
        for _ in 0..80 {
            apply(&mut a, 8, 4);
        }
        let state = encode_state(&a);
        let base = source.world.clone();

        let mut cached = Match::new(a.config.clone());
        for _ in 0..20 {
            apply(&mut cached, 0, 8);
        }
        restore_state_with_base(&mut cached, &state, Some(&base)).unwrap();

        let mut generated = Match::new(a.config.clone());
        for _ in 0..20 {
            apply(&mut generated, 0, 8);
        }
        restore_state(&mut generated, &state).unwrap();

        assert_eq!(a.hash(), cached.hash());
        assert_eq!(generated.hash(), cached.hash());
        assert_eq!(a.egg, cached.egg);
        assert_eq!(a.bridge_landings, cached.bridge_landings);
        assert_eq!(a.base_centers, cached.base_centers);
    }

    #[test]
    fn damage_toward_an_assist_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.damage[0] = 12_345;
        a.tanks[0].stats[Stat::Assists] = 3;
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.damage, b.damage);
        assert_eq!(b.tanks[0].stats[Stat::Assists], 3);
    }

    #[test]
    fn a_visited_enemy_base_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.tanks[0].visited_enemy_base = true;
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert!(b.tanks[0].visited_enemy_base);
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn the_first_clearer_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.world.set_dug(10, 10, 1);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.world.dug(10, 10), 1);
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn damage_credit_and_banked_damage_survive_a_restore() {
        let (mut a, mut b) = match_pair();
        a.damage_credit[1] = 12_345;
        a.damage_banked[0] = 54_321;
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.damage_credit, b.damage_credit);
        assert_eq!(a.damage_banked, b.damage_banked);
        assert_eq!(a.hash(), b.hash());
    }

    /// A cached-base restore resets the cells the live world changed, including
    /// stains and the cosmetic dug marks, before applying the snapshot.
    #[test]
    fn a_cached_base_restore_clears_stale_changes() {
        let (mut a, source) = match_pair();
        a.world.set(10, 10, Terrain::Rock);
        a.world.set_stain(10, 10, 1);
        a.world.set(11, 11, Terrain::Empty);
        a.world.set_stain(12, 12, 0);
        a.world.set_dug(13, 13, 2);
        let state = encode_state(&a);
        let base = source.world.clone();

        let mut target = Match::new(a.config.clone());
        target.world.set(10, 10, Terrain::Empty);
        target.world.set(11, 11, Terrain::DirtLight);
        target.world.set(12, 12, Terrain::Rock);
        target.world.set_stain(10, 10, 0);
        target.world.set_stain(12, 12, 1);
        target.world.set_dug(11, 11, 0);
        target.world.set_dug(13, 13, 0);
        restore_state_with_base(&mut target, &state, Some(&base)).unwrap();

        let mut fresh = Match::new(a.config.clone());
        restore_state(&mut fresh, &state).unwrap();
        assert_eq!(target.world.tiles(), fresh.world.tiles());
        assert_eq!(target.world.stains(), fresh.world.stains());
        for (x, y) in [(10, 10), (11, 11), (12, 12), (13, 13)] {
            assert_eq!(target.world.dug(x, y), fresh.world.dug(x, y));
            assert_eq!(target.world.stain(x, y), fresh.world.stain(x, y));
        }
        assert_eq!(a.hash(), target.hash());
    }

    #[test]
    fn regenerating_on_restore_refreshes_the_bases() {
        let source = Match::new(GameConfig::faithful_original(2));
        let state = encode_state(&source);
        let mut target = Match::new(GameConfig::faithful_original(1));
        target.config.rules.seed = 2;
        restore_state(&mut target, &state).unwrap();
        assert_eq!(target.base_centers, source.base_centers);
        assert_eq!(target.spawn_dirs, source.spawn_dirs);
    }

    #[test]
    fn a_base_from_another_map_regenerates_instead_of_mixing() {
        let config = GameConfig::faithful_original(1);
        let mut a = Match::new(config.clone());
        for _ in 0..40 {
            apply(&mut a, 8, 4);
        }
        let state = encode_state(&a);
        let wrong = Match::new(GameConfig::faithful_original(2)).world.clone();

        let mut b = Match::new(config.clone());
        restore_state_with_base(&mut b, &state, Some(&wrong)).unwrap();
        let mut fresh = Match::new(config);
        restore_state(&mut fresh, &state).unwrap();
        assert_eq!(a.hash(), b.hash());
        assert_eq!(b.hash(), fresh.hash());
        assert_eq!(b.world.tiles(), fresh.world.tiles());
    }

    /// A snapshot has to carry owned stains from the world.
    #[test]
    fn a_stained_world_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.world.set_stain(10, 10, 1);
        a.world.set_stain(12, 11, 0);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.world.stain(10, 10), 1);
        assert_eq!(b.world.stain(12, 11), 0);
    }

    /// Cheat painting adds terrain the generator does not produce at that cell.
    /// A snapshot that only carries the empty mask would lose it.
    #[test]
    fn a_painted_world_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.paint_rect(Terrain::WaterLake, 100, 100, 20, 20);
        a.paint_line(Terrain::Rock, 200, 200, 240, 220, 3);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert!(b.world.get(110, 110).is_water());
        assert_eq!(a.painted, b.painted);
        assert_eq!(a.hash(), b.hash());
        let mut c = match_pair().1;
        restore_state(&mut c, &encode_state(&b)).unwrap();
        assert_eq!(a.world.tiles(), c.world.tiles());
    }

    #[test]
    fn later_paint_wins_after_a_restore() {
        let (mut a, mut b) = match_pair();
        a.paint_rect(Terrain::WaterLake, 100, 100, 10, 10);
        a.paint_rect(Terrain::Rock, 105, 105, 10, 10);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.world.get(107, 107), Terrain::Rock);
    }

    /// A tank digging through painted dirt turns it into an empty cell. The
    /// paint replay must not put the dirt back.
    #[test]
    fn a_dug_painted_cell_restores_empty() {
        let (mut a, mut b) = match_pair();
        a.paint_rect(Terrain::DirtLight, 100, 100, 10, 10);
        a.world.set(105, 105, Terrain::Empty);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.world.get(105, 105), Terrain::Empty);
        assert_eq!(a.hash(), b.hash());
    }

    /// The rainbow is cosmetic but part of the deterministic state: a snapshot
    /// that drops it would hand the tank back its old tracks after a reconnect.
    #[test]
    fn a_found_word_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.tanks[0].rainbow = true;
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert!(b.tanks[0].rainbow);
        assert_eq!(a.hash(), b.hash());
    }

    /// A mid-round respawn has to survive the codec: the pending timer, the
    /// spawn point and the teams' respawn pools all drive the ticks that follow.
    #[test]
    fn a_pending_respawn_survives_a_restore() {
        let mut config = GameConfig::faithful_original(1);
        config.rules.respawns_per_team = 2;
        let mut a = Match::new(config.clone());
        a.kill_slot(0);
        a.step();
        let mut b = Match::new(config);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.hash(), b.hash());
        for _ in 0..=a.tuning.respawn_ticks {
            a.step();
            b.step();
        }
        assert!(b.tanks[0].alive, "the restored timer brings the tank back");
        assert_eq!(a.hash(), b.hash());
    }

    /// A restored match is a snapshot of the ticks it carries, so it must not
    /// report kills that happened before the snapshot: the replay recorder reads
    /// `kill_events` as a running log.
    #[test]
    fn a_restored_match_reports_no_kills_before_the_snapshot() {
        let mut config = GameConfig::faithful_original(11);
        config.rules.mines = true;
        let mut a = Match::new(config.clone());
        a.kill_events.push(KillEvent {
            tick: 5,
            killer: 0,
            victim: 1,
            mine: false,
        });
        let mut b = Match::new(config);
        b.kill_events.push(KillEvent {
            tick: 3,
            killer: 1,
            victim: 0,
            mine: false,
        });
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert!(b.kill_events.is_empty());
    }

    #[test]
    fn a_no_clip_tank_survives_a_restore() {
        let (mut a, mut b) = match_pair();
        a.set_no_clip(0, NoClip::Ghost);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.no_clip(0), NoClip::Ghost);
        for _ in 0..120 {
            apply(&mut a, BTN_RIGHT, 0);
            apply(&mut b, BTN_RIGHT, 0);
        }
        assert_eq!(a.hash(), b.hash());
    }

    /// The camp meter and away timer drive the ticks that follow, so a snapshot
    /// has to carry both.
    #[test]
    fn a_homebase_camp_meter_survives_a_restore() {
        let mut config = GameConfig::faithful_original(3);
        config.rules.homebase_damage = true;
        let mut a = Match::new(config.clone());
        a.step();
        a.step();
        let mut b = Match::new(config);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.tanks[0].camp, 2);
        assert_eq!(b.tanks[0].camp, 2);
        assert_eq!(a.hash(), b.hash());
    }

    /// `hash` carries the world, tanks, mines, pickups and `over`, but not the
    /// round books (`round_end`, `round_start`, `last_round`, `last_round_won`,
    /// `round_wins`). A codec that drops one of those still hashes equal until
    /// the wind-down resets the round, so compare them directly.
    #[test]
    fn the_round_books_and_mines_survive_a_restore() {
        let mut config = GameConfig::faithful_original(7);
        config.rules.mines = true;
        config.rules.rounds_to_win = 1;
        let mut a = Match::new(config.clone());
        a.set_unlimited_shots(true);
        a.set_unlimited_mines(0, true);
        a.set_reveal_mines(1, true);
        a.kill_slot(1);
        a.step();
        assert!(a.round_end > 0, "the round is winding down");
        assert!(a.over, "the deciding win ends the match");
        assert_eq!(a.round_wins, vec![1, 0]);
        a.tanks[0].has_mine = true;
        a.tanks[0].mine_base = Some(a.base_centers[0]);
        a.tanks[0].stats[Stat::MinesPlanted] = 2;
        a.tanks[0].stats[Stat::MineHits] = 3;
        a.tanks[0].stats[Stat::MineTriggers] = 4;
        a.last_round[0][Stat::MinesPlanted] = 5;
        a.last_round[0][Stat::MineHits] = 6;
        a.last_round[0][Stat::MineTriggers] = 7;
        a.mines.push(Mine {
            x: 500,
            y: 300,
            owner: 0,
            owner_slot: 0,
            arm: 40,
        });
        a.pickups[0].respawn = 9;

        let mut b = Match::new(config);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(a.round_end, b.round_end);
        assert_eq!(a.over, b.over);
        assert_eq!(a.unlimited_shots, b.unlimited_shots);
        assert_eq!(a.unlimited_mines(0), b.unlimited_mines(0));
        assert!(!b.reveal_mines(0));
        assert!(b.reveal_mines(1));
        assert_eq!(a.round_wins, b.round_wins);
        assert_eq!(a.round_start, b.round_start);
        assert_eq!(a.last_round, b.last_round);
        assert_eq!(a.last_round_won, b.last_round_won);
        assert!(b.tanks[0].has_mine);
        assert_eq!(b.tanks[0].mine_base, a.tanks[0].mine_base);
        assert_eq!(b.tanks[0].stats[Stat::MinesPlanted], 2);
        assert_eq!(b.tanks[0].stats[Stat::MineHits], 3);
        assert_eq!(b.tanks[0].stats[Stat::MineTriggers], 4);
        assert_eq!(b.pickups[0].respawn, 9);
        assert_eq!(a.hash(), b.hash());

        for _ in 0..a.tuning.round_end_ticks + 2 {
            a.step();
            b.step();
        }
        assert_eq!(a.hash(), b.hash());
    }

    /// Any field left out of the codec makes the restored match diverge here.
    #[test]
    fn restored_match_continues_identically() {
        let (mut a, mut b) = match_pair();
        let mut rng = 999;
        for _ in 0..150 {
            let (x, y) = (buttons(&mut rng), buttons(&mut rng));
            apply(&mut a, x, y);
        }
        restore_state(&mut b, &encode_state(&a)).unwrap();
        for _ in 0..300 {
            let (x, y) = (buttons(&mut rng), buttons(&mut rng));
            apply(&mut a, x, y);
            apply(&mut b, x, y);
        }
        assert_eq!(a.hash(), b.hash());
    }

    #[test]
    fn restore_keeps_config_teams_in_step_with_the_tanks() {
        let (mut a, mut b) = match_pair();
        a.set_team(0, 1);
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(b.config.team_of_tank, a.config.team_of_tank);
    }

    #[test]
    fn a_restored_match_encodes_to_the_same_bytes() {
        let (mut a, mut b) = match_pair();
        let mut rng = 999;
        for _ in 0..150 {
            let (x, y) = (buttons(&mut rng), buttons(&mut rng));
            apply(&mut a, x, y);
        }
        restore_state(&mut b, &encode_state(&a)).unwrap();
        assert_eq!(encode_state(&a), encode_state(&b));
    }

    #[test]
    fn a_restored_match_with_lag_and_stains_continues_byte_for_byte() {
        for seed in 0..8 {
            let mut config = GameConfig::faithful_original(seed);
            config.rules.mines = true;
            config.rules.stain_mode = StainMode::Player;
            let mut a = Match::new(config.clone());
            let mut b = Match::new(config);
            let mut rng = seed + 1;
            for slot in 0..2 {
                let lag = 1 + (seed as usize + slot * 5) % MAX_LAG_TICKS;
                a.set_lag(slot, lag as u8);
                b.set_lag(slot, lag as u8);
            }
            a.give_mine(0, true);
            let (x, y) = (a.tanks[0].x, a.tanks[0].y);
            for (cx, cy) in (x - 10..x + 80).flat_map(|cx| (y - 25..y + 25).map(move |cy| (cx, cy)))
            {
                a.world.set(cx, cy, Terrain::Empty);
            }
            a.tanks[1].x = x + 40;
            a.tanks[1].y = y;
            for _ in 0..200 {
                let (x, y) = (buttons(&mut rng), buttons(&mut rng));
                apply(&mut a, x, y);
            }
            restore_state(&mut b, &encode_state(&a)).unwrap();
            for tick in 0..300 {
                let (x, y) = (buttons(&mut rng), buttons(&mut rng));
                apply(&mut a, x, y);
                apply(&mut b, x, y);
                assert!(
                    encode_state(&a) == encode_state(&b),
                    "seed {seed} diverged {tick} ticks after the restore"
                );
            }
        }
    }

    #[test]
    fn equal_hashes_mean_equal_futures() {
        type Cheat = (&'static str, fn(&mut Match));
        let cheats: [Cheat; 5] = [
            ("god", |m| m.set_god(0, true)),
            ("spawn", |m| m.tanks[0].spawn.0 += 40),
            ("no_clip", |m| m.set_no_clip(0, NoClip::Ghost)),
            ("camp", |m| m.set_homebase_camp(0, true)),
            ("give_mine", |m| m.give_mine(0, true)),
        ];
        let mut missed = Vec::new();
        for (name, cheat) in cheats {
            let (mut a, mut b) = match_pair();
            let mut rng = 77;
            for _ in 0..50 {
                let (x, y) = (buttons(&mut rng), buttons(&mut rng));
                apply(&mut a, x, y);
            }
            a.set_respawns(0, 2);
            a.kill_slot(0);
            restore_state(&mut b, &encode_state(&a)).unwrap();
            cheat(&mut b);
            if a.hash() != b.hash() {
                continue;
            }
            for _ in 0..a.tuning.respawn_ticks + 10 {
                let (x, y) = (buttons(&mut rng), buttons(&mut rng));
                apply(&mut a, x, y);
                apply(&mut b, x, y);
                if a.hash() != b.hash() {
                    missed.push(name);
                    break;
                }
            }
        }
        assert!(missed.is_empty(), "the hash misses: {missed:?}");
    }
}
