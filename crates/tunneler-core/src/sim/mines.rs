use super::*;

impl Match {
    pub(super) fn can_plant_mine(&self, i: usize) -> bool {
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        let Some(origin) = self.tanks[i].mine_base else {
            return true;
        };
        self.base_centers.iter().all(|&(bx, by)| {
            if (bx, by) == origin {
                distance(x - bx, y - by) > mine::PLANT_ORIGIN_CLEARANCE
            } else {
                !mine::within_radius(bx, by, mine::PLANT_BASE_CLEARANCE, x, y)
            }
        })
    }
    pub(super) fn plant_mine(&mut self, i: usize) {
        self.mines.push(Mine {
            x: self.tanks[i].x,
            y: self.tanks[i].y,
            owner: self.tanks[i].team,
            owner_slot: i,
            arm: mine::ARM_SECONDS * self.tuning.ticks_per_second,
        });
        self.tanks[i].has_mine = false;
        self.tanks[i].mine_base = None;
        self.tanks[i].stats[Stat::MinesPlanted] += 1;
        self.song.effect(sound::DIG, i as u8, &mut self.rng);
    }
    /// Whether any footprint pixel of tank `i` lies in the `side`x`side` box
    /// centred on (x, y).
    pub(super) fn tank_over(&self, i: usize, x: i32, y: i32, side: i32) -> bool {
        let tank = &self.tanks[i];
        shape(tank.dir)
            .pixels
            .iter()
            .any(|&(px, py, _)| mine::within(x, y, side, (tank.x + px, tank.y + py)))
    }
    pub(super) fn tick_mines(&mut self) {
        if !self.config.rules.mines {
            return;
        }
        self.tick_pickups();
        self.tick_mine_detonation();
    }
    pub(super) fn tick_pickups(&mut self) {
        for p in &mut self.pickups {
            p.respawn = p.respawn.saturating_sub(1);
        }
        for i in 0..self.tanks.len() {
            if !self.tanks[i].alive || self.tanks[i].has_mine {
                continue;
            }
            let taken = self
                .pickups
                .iter()
                .position(|p| p.present() && self.tank_over(i, p.x, p.y, mine::MINE_HITBOX));
            if let Some(k) = taken {
                self.pickups[k].respawn =
                    mine::PICKUP_RESPAWN_SECONDS * self.tuning.ticks_per_second;
                self.tanks[i].has_mine = true;
                self.tanks[i].mine_base = Some(self.pickups[k].base);
            }
        }
    }
    pub(super) fn tick_mine_detonation(&mut self) {
        let mut m = 0;
        while m < self.mines.len() {
            if !self.mines[m].armed() {
                self.mines[m].arm -= 1;
                m += 1;
                continue;
            }
            let (x, y) = (self.mines[m].x, self.mines[m].y);
            match (0..self.tanks.len()).find(|&i| {
                self.tanks[i].alive
                    && self.tanks[i].no_clip != NoClip::Ghost
                    && self.tank_over(i, x, y, mine::MINE_HITBOX)
            }) {
                Some(victim) => self.detonate(m, victim),
                None => m += 1,
            }
        }
    }
    /// The first tank to touch an armed mine loses half a full shield; the planter
    /// is credited if it dies and is an enemy. The blast is the death puff at half the size.
    pub(super) fn detonate(&mut self, m: usize, victim: usize) {
        let mine = self.mines.swap_remove(m);
        self.tanks[victim].stats[Stat::MineTriggers] += 1;
        if self.tanks[mine.owner_slot].team != self.tanks[victim].team {
            self.tanks[mine.owner_slot].stats[Stat::MineHits] += 1;
        }
        self.song.effect(sound::DEATH, victim as u8, &mut self.rng);
        let (x, y) = (self.tanks[victim].x, self.tanks[victim].y);
        if !self.hurt(mine.owner_slot, victim, SHIELD_MAX / 2, true, (x, y)) {
            for life in MINE_LIVES {
                self.spawn_burst(mine.owner_slot as u8, MINE_FRAGMENTS, life, mine.x, mine.y);
            }
        }
    }
    /// One loose mine in each base's corner, if the match has mines at all.
    pub(super) fn fresh_pickups(&self) -> Vec<Pickup> {
        if !self.config.rules.mines {
            return Vec::new();
        }
        self.base_centers
            .iter()
            .map(|&(cx, cy)| {
                let (x, y) = mine::pickup_spot(cx, cy);
                Pickup {
                    x,
                    y,
                    base: (cx, cy),
                    respawn: 0,
                }
            })
            .collect()
    }
}
