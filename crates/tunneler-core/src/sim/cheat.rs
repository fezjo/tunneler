use super::*;

impl Match {
    pub fn refill(&mut self) {
        for tank in &mut self.tanks {
            tank.refill();
        }
    }
    pub fn refill_slot(&mut self, slot: usize) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.refill();
        }
    }
    pub fn set_energy(&mut self, slot: usize, value: i32) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.energy = value.clamp(0, ENERGY_MAX);
        }
    }
    pub fn set_shield(&mut self, slot: usize, value: i32) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.shield = value.clamp(0, SHIELD_MAX);
        }
    }
    pub fn set_god(&mut self, slot: usize, on: bool) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.god = on;
        }
    }
    pub fn god(&self, slot: usize) -> bool {
        self.tanks.get(slot).is_some_and(|tank| tank.god)
    }
    pub fn set_no_clip(&mut self, slot: usize, mode: NoClip) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.no_clip = mode;
        }
    }
    pub fn no_clip(&self, slot: usize) -> NoClip {
        self.tanks
            .get(slot)
            .map_or(NoClip::Off, |tank| tank.no_clip)
    }
    /// Cheat: put the tank in the camp state it would reach after a full grace
    /// sitting in its base, or back to a clean meter as if it had been away long
    /// enough.
    pub fn set_homebase_camp(&mut self, slot: usize, camping: bool) {
        let tuning = self.tuning;
        let Some(tank) = self.tanks.get_mut(slot) else {
            return;
        };
        if camping {
            tank.camp = tuning.homebase_grace_ticks;
            tank.away = 0;
        } else {
            if tank.camp > 0 {
                tank.camp_cleared = tuning.homebase_cleared_ticks;
            }
            tank.camp = 0;
            tank.away = tuning.homebase_reset_ticks;
        }
    }
    pub fn homebase_camped(&self, slot: usize) -> bool {
        self.config.rules.homebase_damage
            && self
                .tanks
                .get(slot)
                .is_some_and(|tank| !tank.god && tank.camp >= self.tuning.homebase_grace_ticks)
    }
    pub fn set_dir(&mut self, slot: usize, dir: Dir) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.dir = dir;
        }
    }
    pub fn respawn_slot(&mut self, slot: usize) {
        if self.tanks.get(slot).is_none_or(|tank| tank.alive) {
            return;
        }
        self.revive_at_spawn(slot);
    }
    pub fn set_respawns(&mut self, team: usize, value: u32) {
        if let Some(left) = self.respawns_left.get_mut(team) {
            *left = value;
        }
    }
    pub fn force_shot(&mut self, slot: usize) {
        if self.tanks.get(slot).is_some_and(|tank| tank.alive) {
            self.spawn_bullet(slot);
        }
    }
    pub fn give_mine(&mut self, slot: usize, on: bool) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.has_mine = on;
            tank.mine_base = None;
        }
    }
    pub fn has_mine(&self, slot: usize) -> bool {
        self.tanks.get(slot).is_some_and(|tank| tank.has_mine)
    }
    pub fn clear_entities(&mut self) {
        self.bullets.clear();
        self.particles.clear();
        self.mines.clear();
        self.pickups.clear();
        self.rebuild_fragments();
    }
    pub fn set_unlimited_shots(&mut self, on: bool) {
        self.unlimited_shots = on;
    }
    pub fn unlimited_shots(&self) -> bool {
        self.unlimited_shots
    }
    pub fn set_unlimited_mines(&mut self, slot: usize, on: bool) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.unlimited_mines = on;
        }
    }
    pub fn unlimited_mines(&self, slot: usize) -> bool {
        self.tanks
            .get(slot)
            .is_some_and(|tank| tank.unlimited_mines)
    }
    pub fn set_reveal_mines(&mut self, slot: usize, on: bool) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.reveal_mines = on;
        }
    }
    pub fn reveal_mines(&self, slot: usize) -> bool {
        self.tanks.get(slot).is_some_and(|tank| tank.reveal_mines)
    }
    pub fn set_speed(&mut self, slot: usize, speed: i32) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.speed = speed.clamp(SPEED_MIN, SPEED_MAX);
        }
    }
    pub fn speed(&self, slot: usize) -> i32 {
        self.tanks.get(slot).map_or(SPEED_MIN, |tank| tank.speed)
    }
    pub fn clear_stains(&mut self) {
        self.world.clear_stains();
    }
    pub fn kill_slot(&mut self, slot: usize) {
        if slot < self.tanks.len() {
            self.kill(slot);
        }
    }
    pub fn teleport(&mut self, slot: usize, x: i32, y: i32) {
        if let Some(tank) = self.tanks.get_mut(slot) {
            tank.x = x;
            tank.y = y;
        }
    }
    /// The nearest spot to `target` where tank `slot` fits without touching
    /// solid terrain or another tank.
    pub fn landing_near(&self, slot: usize, target: usize) -> Option<(i32, i32)> {
        let tank = self.tanks.get(slot)?;
        let target = self.tanks.get(target)?;
        const REACH: i32 = 48;
        (1..=REACH).find_map(|r| {
            (-r..=r)
                .flat_map(|dy| (-r..=r).map(move |dx| (dx, dy)))
                .filter(|&(dx, dy)| dx.abs().max(dy.abs()) == r)
                .map(|(dx, dy)| (target.x + dx, target.y + dy))
                .find(|&(x, y)| !self.spot_blocked(slot, x, y, tank.dir))
        })
    }
    pub fn win_match(&mut self, team: usize) {
        if let Some(wins) = self.round_wins.get_mut(team) {
            *wins = self.config.rules.rounds_to_win;
        }
        self.over = true;
    }
    pub fn win_round(&mut self, team: usize) {
        if self.over || self.round_end > 0 || team >= self.round_wins.len() {
            return;
        }
        self.award_round(1 << team);
    }
    pub fn clear_dirt(&mut self) {
        for y in 0..self.world.h {
            for x in 0..self.world.w {
                if self.world.get(x, y).is_dirt() {
                    self.world.set(x, y, Terrain::Empty);
                }
            }
        }
        self.terrain_revision += 1;
    }
    pub fn paint_rect(&mut self, terrain: Terrain, x: i32, y: i32, w: i32, h: i32) {
        if matches!(terrain, Terrain::Border | Terrain::BaseWall(_)) {
            return;
        }
        let x0 = x.clamp(0, self.world.w);
        let y0 = y.clamp(0, self.world.h);
        let x1 = x.saturating_add(w.max(0)).clamp(0, self.world.w);
        let y1 = y.saturating_add(h.max(0)).clamp(0, self.world.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let paint = Paint::Rect {
            terrain,
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
        self.painted.push(paint);
        paint.apply(&mut self.world);
        self.terrain_revision += 1;
    }
    pub fn paint_line(&mut self, terrain: Terrain, x0: i32, y0: i32, x1: i32, y1: i32, width: i32) {
        if matches!(terrain, Terrain::Border | Terrain::BaseWall(_)) || width < 1 {
            return;
        }
        if paint::clip_line(self.world.w, self.world.h, x0, y0, x1, y1).is_none() {
            return;
        }
        let paint = Paint::Line {
            terrain,
            x0,
            y0,
            x1,
            y1,
            width: width.min(paint::BRUSH_MAX),
        };
        self.painted.push(paint);
        paint.apply(&mut self.world);
        self.terrain_revision += 1;
    }
    /// A line of `terrain` from a tank's muzzle, `length` pixels along its
    /// facing, `width` pixels thick.
    pub fn paint_from_turret(&mut self, terrain: Terrain, slot: usize, length: i32, width: i32) {
        let Some(tank) = self.tanks.get(slot) else {
            return;
        };
        if length < 1 || width < 1 {
            return;
        }
        let width = width.clamp(1, paint::BRUSH_MAX);
        let lo = (width - 1) / 2;
        let hi = width - 1 - lo;
        let (dx, dy) = tank.dir.delta();
        let lead = if dx <= 0 && dy <= 0 { hi + 1 } else { lo + 1 };
        let length = length.min(self.world.w.max(self.world.h));
        let (mx, my) = shape(tank.dir).muzzle;
        let (x, y) = (tank.x + mx + dx * lead, tank.y + my + dy * lead);
        let tail = (length - lead).max(0);
        self.paint_line(terrain, x, y, x + dx * tail, y + dy * tail, width);
    }
    pub fn explode_at(&mut self, x: i32, y: i32) {
        let x = x.clamp(0, self.world.w - 1);
        let y = y.clamp(0, self.world.h - 1);
        self.death_burst(u8::MAX, x, y);
        self.song.effect(sound::DEATH, 0, &mut self.rng);
    }
    /// A tile a little past the hidden word where a whole tank fits in the
    /// dirt, so a cheat teleport to the word never drops it in stone or on the
    /// plaque.
    pub fn egg_landing(&self) -> Option<(i32, i32)> {
        let (ex, ey) = self.egg?;
        let x = ex + map::EGG_W / 2;
        let step = if ey < self.world.h / 2 { 1 } else { -1 };
        let frame = map::EGG_H - 1 + map::EGG_OUTER;
        let half = shape(Dir::E).pixels.iter().map(|p| p.1.abs()).max()?;
        (frame + half + 1..self.world.h / 2)
            .map(|d| (x, ey + step * d))
            .find(|&(x, y)| {
                shape(Dir::E)
                    .pixels
                    .iter()
                    .all(|&(dx, dy, _)| self.world.get(x + dx, y + dy).is_dirt())
            })
    }
}
