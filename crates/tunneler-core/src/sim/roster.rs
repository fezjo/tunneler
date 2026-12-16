use super::*;

impl Match {
    /// Move a tank to another team, pointing its next respawn at that team's
    /// base and recolouring the mines it planted.
    pub fn set_team(&mut self, slot: usize, team: u8) {
        if self.tanks.get(slot).is_none_or(|tank| tank.team == team) {
            return;
        }
        let (x, y) = self.free_spawn(team, Some(slot));
        self.tanks[slot].team = team;
        self.tanks[slot].spawn = (x, y);
        if let Some(cell) = self.config.team_of_tank.get_mut(slot) {
            *cell = team;
        }
        for mine in &mut self.mines {
            if mine.owner_slot == slot {
                mine.owner = team;
            }
        }
    }
    /// Insert a live tank at `slot`, shifting the later slots so bullets, mines
    /// and the round books keep pointing at the tanks that made them.
    pub fn insert_tank(&mut self, slot: usize, team: u8, color: u8) -> usize {
        let slot = slot.min(self.tanks.len());
        let (x, y) = self.free_spawn(team, None);
        let dir = self
            .spawn_dirs
            .get(team as usize)
            .copied()
            .unwrap_or(Dir::N);
        let mut tank = Tank::new(team);
        tank.reset(x, y, dir);
        self.tanks.insert(slot, tank);
        self.config.team_of_tank.insert(slot, team);
        self.config.colors.insert(slot, color);
        self.round_start.insert(slot, Stats::default());
        self.last_round.insert(slot, Stats::default());
        self.last_round_won.insert(slot, false);
        self.lag.insert(slot, 0);
        let mut ring = TankPose::ring(&self.tanks[slot]);
        ring.iter_mut().for_each(|pose| pose.alive = false);
        self.history.insert(slot, ring);
        for b in &mut self.bullets {
            if b.owner >= slot {
                b.owner += 1;
            }
        }
        for m in &mut self.mines {
            if m.owner_slot >= slot {
                m.owner_slot += 1;
            }
        }
        for p in &mut self.particles {
            if p.owner != u8::MAX && p.owner as usize >= slot {
                p.owner += 1;
            }
        }
        self.world.insert_stain_slot(slot as u8);
        self.kill_events.clear();
        self.clear_damage();
        slot
    }
    /// Remove a tank and shift the later slots back. Its bullets, mines,
    /// fragments and stains go with it and the round books shrink to match.
    pub fn remove_tank(&mut self, slot: usize) {
        if slot >= self.tanks.len() {
            return;
        }
        self.tanks.remove(slot);
        if slot < self.config.team_of_tank.len() {
            self.config.team_of_tank.remove(slot);
        }
        if slot < self.config.colors.len() {
            self.config.colors.remove(slot);
        }
        self.round_start.remove(slot);
        self.last_round.remove(slot);
        self.last_round_won.remove(slot);
        self.lag.remove(slot);
        self.history.remove(slot);
        self.bullets.retain(|b| b.owner != slot);
        for b in &mut self.bullets {
            if b.owner > slot {
                b.owner -= 1;
            }
        }
        self.mines.retain(|m| m.owner_slot != slot);
        for m in &mut self.mines {
            if m.owner_slot > slot {
                m.owner_slot -= 1;
            }
        }
        self.particles
            .retain(|p| p.owner == u8::MAX || p.owner as usize != slot);
        for p in &mut self.particles {
            if p.owner != u8::MAX && p.owner as usize > slot {
                p.owner -= 1;
            }
        }
        self.rebuild_fragments();
        self.world.remove_stain_slot(slot as u8);
        self.kill_events.clear();
        self.clear_damage();
    }
    pub(super) fn free_spawn(&self, team: u8, ignore: Option<usize>) -> (i32, i32) {
        let (cx, cy) = self.base_centers[team as usize];
        let dir = self
            .spawn_dirs
            .get(team as usize)
            .copied()
            .unwrap_or(Dir::N);
        let count = self.tanks.iter().filter(|t| t.team == team).count() + 1;
        let inside =
            |x: i32, y: i32| (x - cx).abs() < map::BASE_HALF && (y - cy).abs() < map::BASE_HALF;
        if let Some(spot) = map::team_spawns(cx, cy, count)
            .into_iter()
            .find(|&(x, y)| inside(x, y) && self.spot_clear(x, y, dir, ignore))
        {
            return spot;
        }
        self.nearest_in_base(team, (cx, cy), |x, y| self.spot_clear(x, y, dir, ignore))
    }
    pub(super) fn record_damage(&mut self, attacker: usize, victim: usize, amount: i32) {
        let n = self.tanks.len();
        self.damage[attacker * n + victim] += amount as u32;
    }
    pub(super) fn damage_dealt(&self, attacker: usize, victim: usize) -> u32 {
        self.damage[attacker * self.tanks.len() + victim]
    }
    pub(super) fn clear_victim_damage(&mut self, victim: usize) {
        let n = self.tanks.len();
        for attacker in 0..n {
            self.damage[attacker * n + victim] = 0;
        }
    }
    pub(super) fn credit_assists(&mut self, killer: usize, victim: usize) {
        let needed = (SHIELD_MAX / 3) as u32;
        for attacker in 0..self.tanks.len() {
            if attacker == killer
                || attacker == victim
                || self.tanks[attacker].team == self.tanks[victim].team
            {
                continue;
            }
            if self.damage_dealt(attacker, victim) >= needed {
                self.tanks[attacker].stats[Stat::Assists] += 1;
            }
        }
    }
    pub(super) fn clear_credit(&mut self, i: usize) {
        let n = self.tanks.len();
        for j in 0..n {
            self.damage_banked[i * n + j] += self.damage_credit[i * n + j];
            self.damage_credit[i * n + j] = 0;
            self.damage_banked[j * n + i] += self.damage_credit[j * n + i];
            self.damage_credit[j * n + i] = 0;
        }
    }
    pub(super) fn reset_round_damage(&mut self) {
        let cells = self.tanks.len() * self.tanks.len();
        for (banked, &credit) in self.damage_banked.iter_mut().zip(&self.damage_credit) {
            *banked += credit;
        }
        self.damage = vec![0; cells];
        self.damage_credit = vec![0; cells];
    }
    pub(super) fn clear_damage(&mut self) {
        let cells = self.tanks.len() * self.tanks.len();
        self.damage = vec![0; cells];
        self.damage_credit = vec![0; cells];
        self.damage_banked = vec![0; cells];
    }
}
