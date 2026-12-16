use super::*;

impl Match {
    /// Enable the per-cell terrain log a predicted copy drains.
    pub fn track_terrain(&mut self, on: bool) {
        self.world.set_tracking(on);
    }

    /// Rebuild a predicted copy from confirmed truth. The world is reset from
    /// the cells that changed since the last call; every other field is small
    /// enough to copy whole. The caller replays the local input from the
    /// confirmed tick.
    pub fn rebase_predicted_from(&mut self, other: &mut Match) {
        let replaced = self.world.w != other.world.w
            || self.world.h != other.world.h
            || self.world.layout_id != other.world.layout_id
            || self.terrain_revision != other.terrain_revision;
        if replaced {
            self.world = other.world.clone();
            self.world.set_tracking(true);
            other.world.set_tracking(true);
            self.fragment_count.clone_from(&other.fragment_count);
            self.fragments_dirty = false;
            other.fragments_dirty = false;
        } else {
            self.world.rebase_cells_from(&mut other.world);
        }
        self.config.clone_from(&other.config);
        self.base_centers.clone_from(&other.base_centers);
        self.spawn_dirs.clone_from(&other.spawn_dirs);
        self.egg = other.egg;
        self.bridge_landings.clone_from(&other.bridge_landings);
        self.painted.clone_from(&other.painted);
        self.terrain_revision = other.terrain_revision;
        self.dug_cells.clear();
        self.history.clone_from(&other.history);
        self.history_len = other.history_len;
        self.lag.clone_from(&other.lag);
        self.tanks.clone_from(&other.tanks);
        self.bullets.clone_from(&other.bullets);
        self.particles.clone_from(&other.particles);
        self.pickups.clone_from(&other.pickups);
        self.mines.clone_from(&other.mines);
        if self.fragments_dirty || other.fragments_dirty {
            self.fragment_count.clone_from(&other.fragment_count);
            self.fragments_dirty = false;
            other.fragments_dirty = false;
        }
        self.rng.clone_from(&other.rng);
        self.tuning = other.tuning;
        self.tick = other.tick;
        self.round = other.round;
        self.round_wins.clone_from(&other.round_wins);
        self.respawns_left.clone_from(&other.respawns_left);
        self.round_end = other.round_end;
        self.over = other.over;
        self.unlimited_shots = other.unlimited_shots;
        self.song.clone_from(&other.song);
        self.round_start.clone_from(&other.round_start);
        self.last_round.clone_from(&other.last_round);
        self.last_round_won.clone_from(&other.last_round_won);
        self.kill_events.clone_from(&other.kill_events);
        self.damage.clone_from(&other.damage);
        self.damage_credit.clone_from(&other.damage_credit);
        self.damage_banked.clone_from(&other.damage_banked);
        self.last_shot_tick = other.last_shot_tick;
    }
}
