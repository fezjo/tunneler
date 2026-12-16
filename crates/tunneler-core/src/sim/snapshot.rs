use super::*;
use crate::state::{write_tank, Writer};

impl Match {
    /// A short 64-bit mix over the simulation state. Visual-only stains are not
    /// hashed. A client compares this against the server's; a mismatch means the
    /// two simulations diverged.
    pub fn hash(&self) -> u64 {
        fn mix(h: &mut u64, v: u64) {
            *h = (*h ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }

        let mut h: u64 = 0x243f_6a88_85a3_08d3;
        mix(&mut h, self.tick);
        mix(&mut h, self.round as u64);
        mix(&mut h, self.round_end as u64);
        mix(&mut h, self.over as u64);
        mix(&mut h, self.unlimited_shots as u64);
        mix(&mut h, self.config.rules.rounds_to_win as u64);
        mix(&mut h, self.config.rules.respawns_per_team as u64);
        mix(&mut h, self.config.rules.friendly_fire.code() as u64);
        mix(&mut h, self.config.rules.mines as u64);
        mix(&mut h, self.config.rules.homebase_damage as u64);
        mix(&mut h, self.config.rules.proportional_digging as u64);
        for &wins in &self.round_wins {
            mix(&mut h, wins as u64);
        }
        for &left in &self.respawns_left {
            mix(&mut h, left as u64);
        }
        let (rng_state, rng_inc) = self.rng.state();
        mix(&mut h, rng_state);
        mix(&mut h, rng_inc);
        mix(&mut h, self.world.w as u64);
        mix(&mut h, self.world.h as u64);
        if self.world.codes().is_some() {
            mix(&mut h, self.world.tile_hash());
        } else {
            let mut word = 0u64;
            let mut shift = 0;
            for tile in self.world.tiles() {
                word |= (tile.code() as u64) << shift;
                shift += 8;
                if shift == 64 {
                    mix(&mut h, word);
                    word = 0;
                    shift = 0;
                }
            }
            if shift != 0 {
                mix(&mut h, word);
            }
        }
        mix(&mut h, self.world.dug_hash());
        let mut tank_bytes = Writer { buf: Vec::new() };
        for t in &self.tanks {
            tank_bytes.buf.clear();
            write_tank(&mut tank_bytes, t);
            for chunk in tank_bytes.buf.chunks(8) {
                let mut word = [0u8; 8];
                word[..chunk.len()].copy_from_slice(chunk);
                mix(&mut h, u64::from_le_bytes(word));
            }
        }
        for b in &self.bullets {
            mix(&mut h, b.owner as u64);
            mix(&mut h, b.x as u64);
            mix(&mut h, b.y as u64);
            mix(&mut h, b.dir as u64);
            mix(&mut h, b.steps as u64);
        }
        for p in &self.particles {
            mix(&mut h, p.x as u64);
            mix(&mut h, p.y as u64);
            mix(&mut h, p.vx as u64);
            mix(&mut h, p.vy as u64);
            mix(&mut h, p.age as u64);
            mix(&mut h, p.life as u64);
            mix(&mut h, p.owner as u64);
        }
        for m in &self.mines {
            mix(&mut h, m.x as u64);
            mix(&mut h, m.y as u64);
            mix(&mut h, m.owner as u64);
            mix(&mut h, m.owner_slot as u64);
            mix(&mut h, m.arm as u64);
        }
        for p in &self.pickups {
            mix(&mut h, p.x as u64);
            mix(&mut h, p.y as u64);
            mix(&mut h, p.base.0 as u64);
            mix(&mut h, p.base.1 as u64);
            mix(&mut h, p.respawn as u64);
        }
        for &lag in &self.lag {
            mix(&mut h, lag as u64);
        }
        mix(&mut h, self.history_len as u64);
        for ticks_ago in 1..=self.history_len {
            for ring in &self.history {
                let pose = ring[ring_index(self.tick, ticks_ago)];
                mix(&mut h, pose.x as u64);
                mix(&mut h, pose.y as u64);
                mix(&mut h, pose.dir as u64);
                mix(&mut h, pose.alive as u64);
            }
        }
        for &damage in &self.damage {
            mix(&mut h, damage as u64);
        }
        for &damage in &self.damage_credit {
            mix(&mut h, damage as u64);
        }
        for &damage in &self.damage_banked {
            mix(&mut h, damage as u64);
        }
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^ (h >> 33)
    }
    /// Rebuilds the map from the seed, optionally moving the bases together.
    pub fn remap(&mut self, bases_adjacent: bool) {
        self.config.rules.bases_adjacent = bases_adjacent;
        let mut rng = Pcg32::new(self.config.rules.seed);
        let layout = map::generate(&self.config, &mut rng);
        self.world = layout.world;
        self.painted.clear();
        self.terrain_revision += 1;
        self.base_centers = layout.base_centers;
        self.spawn_dirs = layout.spawn_dirs;
        self.egg = layout.egg;
        self.bridge_landings = layout.bridge_landings;
        self.rng = rng;
        self.round_end = 0;
        self.mines.clear();
        self.reset_round();
    }
}
