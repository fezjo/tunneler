use super::*;

impl Match {
    pub fn next_round(&mut self) {
        if self.over {
            return;
        }
        if self.round_end == 0 {
            self.round += 1;
        }
        self.round_end = 0;
        self.reset_round();
    }
    pub fn skip_round_hold(&mut self) {
        if self.round_end > 0 && !self.over {
            self.round_end = 0;
            self.reset_round();
        }
    }
    /// Whether `slot` won the round just finished.
    pub fn won_last_round(&self, slot: usize) -> bool {
        self.last_round_won[slot]
    }
    /// Kills credited to any tank so far this round.
    pub fn kills_this_round(&self) -> u32 {
        self.tanks
            .iter()
            .zip(&self.round_start)
            .map(|(tank, start)| tank.stats[Stat::Kills].saturating_sub(start[Stat::Kills]))
            .sum()
    }
    /// Brings back any dead tank whose respawn delay has elapsed, full and at
    /// its base.
    pub(super) fn tick_respawns(&mut self) {
        for i in 0..self.tanks.len() {
            if self.tanks[i].alive || self.tanks[i].respawn_timer == 0 {
                continue;
            }
            if self.tanks[i].retired() {
                self.tanks[i].respawn_timer = 0;
                continue;
            }
            self.tanks[i].respawn_timer -= 1;
            if self.tanks[i].respawn_timer == 0 {
                self.revive_at_spawn(i);
            }
        }
    }
    pub(super) fn revive_at_spawn(&mut self, i: usize) {
        let (x, y) = self.respawn_spot(i);
        let dir = self.spawn_dirs[self.tanks[i].team as usize];
        let tank = &mut self.tanks[i];
        tank.revive(x, y, dir);
        tank.invulnerable_ticks = self.tuning.respawn_invulnerable_ticks;
        self.clear_victim_damage(i);
        self.clear_credit(i);
    }
    /// Where a returning tank appears: its own spawn cell, or, when another live
    /// tank stands there, the nearest cell in its base the sprite fits in.
    pub(super) fn respawn_spot(&self, i: usize) -> (i32, i32) {
        let (sx, sy) = self.tanks[i].spawn;
        let dir = self.spawn_dirs[self.tanks[i].team as usize];
        if !self.spot_blocked(i, sx, sy, dir) {
            return (sx, sy);
        }
        self.nearest_in_base(self.tanks[i].team, (sx, sy), |x, y| {
            !self.spot_blocked(i, x, y, dir)
        })
    }
    pub(super) fn kill(&mut self, i: usize) {
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        self.kill_at(i, x, y);
    }
    /// `FUN_1000_111c`: a tank explodes into four bursts of 40 fragments at the
    /// death point.
    pub(super) fn kill_at(&mut self, i: usize, x: i32, y: i32) {
        if !self.tanks[i].alive {
            return;
        }
        self.tanks[i].alive = false;
        self.tanks[i].invulnerable_ticks = 0;
        self.tanks[i].stats[Stat::Deaths] += 1;
        self.song.effect(sound::DEATH, i as u8, &mut self.rng);
        self.death_burst(i as u8, x, y);
        self.begin_respawn(i);
        self.cancel_wiped_respawns();
    }
    /// Spends one of the team's respawns to schedule this dead tank's return at
    /// its base. A team of two or more only brings a tank back while a teammate
    /// is still alive.
    pub(super) fn begin_respawn(&mut self, i: usize) {
        let team = self.tanks[i].team as usize;
        if self.respawns_left[team] == 0 || self.tanks[i].retired() {
            return;
        }
        let mut teammates = 0;
        let mut teammate_alive = false;
        for (j, tank) in self.tanks.iter().enumerate() {
            if j != i && tank.team as usize == team {
                teammates += 1;
                teammate_alive |= tank.alive;
            }
        }
        if teammates > 0 && !teammate_alive {
            return;
        }
        self.respawns_left[team] -= 1;
        self.tanks[i].respawn_timer = self.tuning.respawn_ticks;
    }
    /// A team of two or more that just lost its last living tank comes back
    /// nowhere: the pending respawns are dropped and the round can be decided.
    pub(super) fn cancel_wiped_respawns(&mut self) {
        let teams = self.config.teams as usize;
        let mut size = vec![0u32; teams];
        let mut alive = vec![false; teams];
        for tank in &self.tanks {
            let team = tank.team as usize;
            size[team] += 1;
            alive[team] |= tank.alive;
        }
        for tank in &mut self.tanks {
            let team = tank.team as usize;
            if size[team] > 1 && !alive[team] {
                tank.respawn_timer = 0;
            }
        }
    }
    /// The unique team with the most round wins, or `None` for a draw.
    pub fn winner(&self) -> Option<u8> {
        let best = self.round_wins.iter().max()?;
        let mut leaders = self
            .round_wins
            .iter()
            .enumerate()
            .filter(|(_, w)| *w == best);
        let (team, _) = leaders.next()?;
        leaders.next().is_none().then_some(team as u8)
    }
    pub(super) fn end_round(&mut self) {
        self.award_round(self.contending_teams());
    }
    pub(super) fn award_round(&mut self, credited: u32) {
        for (team, wins) in self.round_wins.iter_mut().enumerate() {
            if credited & (1 << team) != 0 {
                *wins += 1;
            }
        }
        self.last_round = self
            .tanks
            .iter()
            .zip(&self.round_start)
            .map(|(tank, &base)| tank.stats.diff(base))
            .collect();
        self.last_round_won = self
            .tanks
            .iter()
            .map(|tank| credited & (1 << tank.team) != 0)
            .collect();
        self.round += 1;
        if self
            .round_wins
            .iter()
            .any(|w| *w >= self.config.rules.rounds_to_win)
        {
            self.over = true;
        }
        self.round_end = self.tuning.round_end_ticks;
    }
    pub(super) fn reset_round(&mut self) {
        self.kill_events.clear();
        self.reset_round_damage();
        self.bullets.clear();
        self.particles.clear();
        self.clear_history();
        self.rebuild_fragments();
        self.respawns_left = vec![self.config.rules.respawns_per_team; self.config.teams as usize];
        self.pickups = self.fresh_pickups();
        self.round_start = self.tanks.iter().map(|tank| tank.stats).collect();
        let teams = self.config.teams as usize;
        let mut counts = vec![0usize; teams];
        for tank in &self.tanks {
            counts[tank.team as usize] += 1;
        }
        let spawns: Vec<Vec<(i32, i32)>> = (0..teams)
            .map(|team| {
                let (cx, cy) = self.base_centers[team];
                map::team_spawns(cx, cy, counts[team])
            })
            .collect();
        let mut next = vec![0usize; teams];
        for tank in &mut self.tanks {
            let team = tank.team as usize;
            let (x, y) = spawns[team][next[team]];
            next[team] += 1;
            tank.reset(x, y, self.spawn_dirs[team]);
        }
    }
}
