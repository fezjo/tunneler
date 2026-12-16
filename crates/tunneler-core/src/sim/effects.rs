use super::*;

impl Match {
    /// Recomputes the fragment cell mask from the fragment list, for when the
    /// list is replaced wholesale (round reset, state restore).
    pub(crate) fn rebuild_fragments(&mut self) {
        self.fragment_count.clear();
        self.fragment_count
            .resize((self.world.w * self.world.h) as usize, 0);
        for i in 0..self.particles.len() {
            let (x, y) = self.particles[i].pixel();
            self.fragment_enter(x, y);
        }
        self.fragments_dirty = true;
    }
    pub(super) fn tick_fragments(&mut self, dos_frame: bool) {
        if dos_frame {
            self.tick_particles();
        }
    }
    /// `FUN_1000_2d0b` (0x13bad): once per DOS frame a tank below `0xc80` energy
    /// may start a noise burst of `Random(4)` frames, or `Random(5)` below
    /// `0x578`, drawing against `Random(energy)` in raw DOS units. The burst
    /// counts down one frame at a time; a value of 0 is a blank frame. The draw
    /// happens even when the trigger misses, matching the original's stream. The
    /// flag is sampled before the countdown, so a burst of `v` stays on `v`
    /// frames, not `v - 1`.
    pub(super) fn tick_static(&mut self, i: usize, dos_frame: bool) {
        if !dos_frame {
            return;
        }
        if self.tanks[i].static_timer > 0 {
            self.tanks[i].static_timer -= 1;
        }
        let energy = self.tanks[i].energy;
        if energy < STATIC_ENERGY {
            let heavy = energy < STATIC_ENERGY_HEAVY;
            let chance = if heavy {
                STATIC_CHANCE_HEAVY
            } else {
                STATIC_CHANCE
            };
            let burst = if heavy {
                STATIC_BURST_HEAVY
            } else {
                STATIC_BURST
            };
            if self.rng.below(dos_energy(energy).max(1) as u32) < chance {
                self.tanks[i].static_timer = self.rng.below(burst) as i32;
            }
        }
    }
    /// `FUN_1000_1f9c`: advance every fragment a pixel and mark its cell. Every
    /// mode clears the crater to empty and lets the live fragment mask the gate;
    /// anything but `Off` also records the creating tank, so the view options
    /// only decide how that stain is shown.
    pub(super) fn tick_particles(&mut self) {
        let mut i = 0;
        while i < self.particles.len() {
            let owner = self.particles[i].owner;
            let (ox, oy) = self.particles[i].pixel();
            self.fragment_leave(ox, oy);
            self.stain(owner, ox, oy);
            if self.particles[i].age == self.particles[i].life {
                self.particles.swap_remove(i);
                continue;
            }
            self.particles[i].age += 1;
            self.particles[i].x += self.particles[i].vx;
            self.particles[i].y += self.particles[i].vy;
            let (nx, ny) = self.particles[i].pixel();
            if self.world.get(nx, ny).is_solid() {
                self.particles.swap_remove(i);
            } else {
                self.fragment_enter(nx, ny);
                self.stain(owner, nx, ny);
                i += 1;
            }
        }
    }
    pub(super) fn stain(&mut self, owner: u8, x: i32, y: i32) {
        let terrain = self.world.get(x, y);
        if !matches!(
            terrain,
            Terrain::Empty | Terrain::DirtLight | Terrain::DirtDark
        ) {
            return;
        }
        if terrain != Terrain::Empty && owner != u8::MAX {
            self.world.set_dug(x, y, owner);
        }
        if terrain.is_dirt() {
            self.dug_cells.push((x, y));
            if let Some(tank) = self.tanks.get_mut(owner as usize) {
                if tank.alive {
                    tank.stats[Stat::Tunnel] += 1;
                }
            }
        }
        self.world.set(x, y, Terrain::Empty);
        if self.config.rules.stain_mode != StainMode::Off && owner != u8::MAX {
            self.world.set_stain(x, y, owner);
        }
    }
}
