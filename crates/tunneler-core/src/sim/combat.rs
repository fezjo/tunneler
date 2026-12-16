use super::*;
use crate::projectile::SUBPIXEL;

impl Match {
    /// The first tank that stops a shot at (x, y). An enemy always stops it; a
    /// teammate stops it unless friendly fire lets shots pass through. The
    /// shooter never stops its own shot. `rewind` picks a lag-compensated tank
    /// history; `None` means the live poses.
    fn shot_blocker_at(
        &self,
        x: i32,
        y: i32,
        shooter: usize,
        rewind: Option<usize>,
    ) -> Option<usize> {
        let team = self.tanks[shooter].team;
        let teammates_stop = self.config.rules.friendly_fire != FriendlyFire::Pass;
        self.tanks
            .iter()
            .enumerate()
            .find(|&(j, other)| {
                j != shooter
                    && (teammates_stop || other.team != team)
                    && self.covers_at(j, x, y, rewind)
            })
            .map(|(j, _)| j)
    }
    /// Whether tank `j` covers `(x, y)` in the lag history, or live when there
    /// is no history.
    fn covers_at(&self, j: usize, x: i32, y: i32, rewind: Option<usize>) -> bool {
        if !self.tanks[j].alive {
            return false;
        }
        match self.pose_at(j, rewind) {
            Some(pose) => pose.alive && shape(pose.dir).covers(x - pose.x, y - pose.y),
            None => self.tanks[j].covers(x, y),
        }
    }
    fn victim_at(&self, shooter: usize, j: usize, rewind: Option<usize>) -> bool {
        if j == shooter || !self.tanks[j].alive {
            return false;
        }
        let alive = match self.pose_at(j, rewind) {
            Some(pose) => pose.alive,
            None => true,
        };
        alive
            && (self.config.rules.friendly_fire == FriendlyFire::On
                || self.tanks[j].team != self.tanks[shooter].team)
    }
    pub(super) fn tick_fire(&mut self, i: usize) {
        if self.tanks[i].unlimited_mines {
            if self.tanks[i].buttons & BTN_FIRE == 0 {
                self.tanks[i].fire_cooldown = 0;
                return;
            }
            if self.tanks[i].fire_cooldown > 0 {
                self.tanks[i].fire_cooldown -= 1;
            }
            if self.tanks[i].fire_cooldown == 0 {
                self.plant_mine(i);
                self.tanks[i].fire_cooldown = self.tuning.fire_cooldown_ticks;
            }
            return;
        }
        if self.tanks[i].has_mine {
            if self.tanks[i].buttons & BTN_FIRE != 0 && self.can_plant_mine(i) {
                self.plant_mine(i);
            }
            return;
        }
        if self.tanks[i].buttons & BTN_FIRE == 0 {
            self.tanks[i].fire_cooldown = 0;
            return;
        }
        if self.tanks[i].fire_cooldown > 0 {
            self.tanks[i].fire_cooldown -= 1;
        }
        if self.tanks[i].fire_cooldown > 0 {
            return;
        }
        if !self.unlimited_shots && self.shots_in_flight(i) >= MAX_SHOTS {
            return;
        }
        self.spawn_bullet(i);
        self.tanks[i].fire_cooldown = self.tuning.fire_cooldown_ticks;
        self.tanks[i].stats[Stat::ShotsFired] += 1;
        self.song.effect(sound::FIRE, i as u8, &mut self.rng);
        if !self.tanks[i].god {
            self.tanks[i].energy -= ENERGY_DRAIN_SHOT;
        }
    }
    pub(super) fn shots_in_flight(&self, owner: usize) -> usize {
        self.bullets.iter().filter(|b| b.owner == owner).count()
    }
    /// `FUN_1000_171a` spawns the bullet at the tank centre, but the DOS frame
    /// advances it its whole 4 px before drawing or resolving, so the first cell
    /// a shot can touch is the muzzle, not the turret. Starting there keeps the
    /// bullet out of the tank and puts the first resolvable cell where DOS has it.
    pub(super) fn spawn_bullet(&mut self, i: usize) {
        let dir = self.tanks[i].dir;
        let (mx, my) = shape(dir).muzzle;
        self.bullets.push(Bullet::new(
            i,
            self.tanks[i].x + mx,
            self.tanks[i].y + my,
            dir,
        ));
    }
    /// `FUN_1000_1981`: step each bullet up to 4 px, resolving the first cell
    /// that is not empty, not another bullet (colour 12) and more than 3 px from
    /// the shooter. A bullet therefore passes through other bullets and
    /// fragments, and stops on terrain or a tank. The shooter's own tank is
    /// transparent to its bullet.
    pub(super) fn tick_bullets(&mut self) {
        let mut i = 0;
        while i < self.bullets.len() {
            let owner = self.bullets[i].owner;
            let dir = self.bullets[i].dir;
            let rewind = self.rewind_of(owner);
            let mut dead = false;
            for _ in 0..self.bullets[i].due_steps(self.tuning.bullet_step) {
                self.bullets[i].step();
                let (x, y) = self.bullets[i].pixel();
                let (sx, sy) = (self.tanks[owner].x, self.tanks[owner].y);
                if distance(x - sx, y - sy) <= 3 {
                    continue;
                }
                let cell = self.world.get(x, y);
                if !cell.blocks_shots() && self.shot_blocker_at(x, y, owner, rewind).is_none() {
                    continue;
                }
                self.bullets.swap_remove(i);
                self.resolve_hit_at(owner, dir, x, y, cell, rewind);
                dead = true;
                break;
            }
            if !dead {
                i += 1;
            }
        }
    }
    /// Applies `amount` shield damage and records the hit and any kill at `at`.
    /// Returns whether the victim died.
    pub(super) fn hurt(
        &mut self,
        attacker: usize,
        victim: usize,
        amount: i32,
        mine: bool,
        at: (i32, i32),
    ) -> bool {
        let protected = self.tanks[victim].protected();
        let before = self.tanks[victim].shield;
        if !protected {
            self.tanks[victim].shield -= amount;
        }
        let dealt = before.max(0) - self.tanks[victim].shield.max(0);
        if dealt > 0 {
            self.record_damage(attacker, victim, dealt);
            if self.tanks[attacker].team != self.tanks[victim].team {
                let n = self.tanks.len();
                let credit = &mut self.damage_credit[attacker * n + victim];
                *credit = (*credit + dealt as u32).min(SHIELD_MAX as u32);
            }
            if !mine {
                self.last_shot_tick = self.tick;
            }
        }
        if self.tanks[victim].shield >= 1 || protected {
            return false;
        }
        if self.tanks[attacker].team != self.tanks[victim].team {
            self.credit_assists(attacker, victim);
            self.tanks[attacker].stats[Stat::Kills] += 1;
            self.kill_events.push(KillEvent {
                tick: self.tick + 1,
                killer: attacker,
                victim,
                mine,
            });
        }
        self.kill_at(victim, at.0, at.1);
        true
    }
    /// The hit check against a lag-compensated tank history. `None` means the
    /// live poses.
    pub(super) fn resolve_hit_at(
        &mut self,
        owner: usize,
        dir: Dir,
        x: i32,
        y: i32,
        cell: Terrain,
        rewind: Option<usize>,
    ) {
        let (dx, dy) = dir.delta();
        let victim = if matches!(cell, Terrain::BaseWall(_)) {
            None
        } else {
            (0..self.tanks.len()).find(|&j| {
                if !self.victim_at(owner, j, rewind) {
                    return false;
                }
                let (px, py) = match self.pose_at(j, rewind) {
                    Some(pose) => (pose.x, pose.y),
                    None => (self.tanks[j].x, self.tanks[j].y),
                };
                distance(x - px, y - py) < 4
            })
        };
        let Some(v) = victim else {
            self.spawn_burst(owner as u8, IMPACT_FRAGMENTS, IMPACT_LIFE, x - dx, y - dy);
            self.song.effect(sound::IMPACT, owner as u8, &mut self.rng);
            return;
        };
        self.tanks[owner].stats[Stat::ShotsHit] += 1;
        if !self.hurt(owner, v, SHOT_DAMAGE, false, (x + dx * 2, y + dy * 2)) {
            self.spawn_burst(owner as u8, TANK_FRAGMENTS, TANK_LIFE, x - dx, y - dy);
            self.song.effect(sound::TANK, owner as u8, &mut self.rng);
        }
    }
    pub(super) fn death_burst(&mut self, owner: u8, x: i32, y: i32) {
        for life in DEATH_LIVES {
            self.spawn_burst(owner, DEATH_FRAGMENTS, life, x, y);
        }
    }
    /// `FUN_1000_0fd5`: `count` fragments for `life` iterations, launched from
    /// (x, y) with a per-axis `Random(32) - Random(32)` velocity. `owner` is the
    /// tank slot the fragments belong to, for stains.
    pub(super) fn spawn_burst(&mut self, owner: u8, count: usize, life: i32, x: i32, y: i32) {
        let range = SUBPIXEL as u32;
        for _ in 0..count {
            let vx = self.rng.below(range) as i32 - self.rng.below(range) as i32;
            let vy = self.rng.below(range) as i32 - self.rng.below(range) as i32;
            self.particles
                .push(Particle::new(owner, x, y, vx, vy, life));
            self.fragment_enter(x, y);
        }
    }
}
