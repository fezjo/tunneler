use super::*;

impl Match {
    /// The renderer's homebase cue for one tank: 0 no cue, 1 the drain warning's
    /// lit half, 2 the cleared flash's lit half. Both blink on the sim clock.
    pub fn homebase_flag(&self, i: usize) -> u8 {
        if !self.config.rules.homebase_damage || !self.tanks[i].alive || self.tanks[i].god {
            return 0;
        }
        let blink = self.tuning.homebase_blink_ticks.max(1);
        let tank = &self.tanks[i];
        if tank.camp_cleared > 0 {
            let elapsed = self
                .tuning
                .homebase_cleared_ticks
                .saturating_sub(tank.camp_cleared);
            return if (elapsed / blink).is_multiple_of(2) {
                2
            } else {
                0
            };
        }
        let warning = self.in_camp_zone(i)
            && tank.camp + self.tuning.homebase_warn_ticks >= self.tuning.homebase_grace_ticks;
        if warning && (self.tick / blink as u64).is_multiple_of(2) {
            1
        } else {
            0
        }
    }
    /// Whether the tank sits inside its own base's camping zone, the wider
    /// footprint the drain counts against.
    pub(super) fn in_camp_zone(&self, i: usize) -> bool {
        let (cx, cy) = self.base_centers[self.tanks[i].team as usize];
        mine::within_radius(cx, cy, BASE_CAMP_RADIUS, self.tanks[i].x, self.tanks[i].y)
    }
    /// Whether the tank is inside its own base or an enemy base.
    pub(super) fn base_zone(&self, i: usize) -> (bool, bool) {
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        let team = self.tanks[i].team;
        let (cx, cy) = self.base_centers[team as usize];
        let own = mine::within_radius(cx, cy, BASE_RECHARGE_RADIUS, x, y);
        let enemy = self.base_centers.iter().enumerate().any(|(t, c)| {
            t as u8 != team && mine::within_radius(c.0, c.1, BASE_RECHARGE_RADIUS, x, y)
        });
        (own, enemy)
    }
    /// Whether any footprint pixel of tank `i` sits on lava, so it takes
    /// contact damage this tick.
    pub(super) fn on_lava(&self, i: usize) -> bool {
        if !self.world.has_lava() {
            return false;
        }
        let tank = &self.tanks[i];
        shape(tank.dir)
            .pixels
            .iter()
            .any(|&(px, py, _)| self.world.get(tank.x + px, tank.y + py).is_lava())
    }
    pub(super) fn apply_energy(&mut self, i: usize, action: Action) -> bool {
        let (own, enemy) = self.base_zone(i);
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        let team = self.tanks[i].team;
        self.tanks[i].visited_enemy_base |=
            self.base_centers
                .iter()
                .enumerate()
                .any(|(other, &(cx, cy))| {
                    other as u8 != team
                        && (x - cx).abs() < map::BASE_HALF
                        && (y - cy).abs() < map::BASE_HALF
                });
        let god = self.tanks[i].god;
        let tuning = self.tuning;
        if self.tanks[i].camp_cleared > 0 {
            self.tanks[i].camp_cleared -= 1;
        }
        let in_camp = self.in_camp_zone(i);
        if self.config.rules.homebase_damage && !god {
            let tank = &mut self.tanks[i];
            if in_camp {
                tank.away = 0;
                tank.camp = (tank.camp + 1).min(tuning.homebase_grace_ticks);
            } else {
                tank.away += 1;
                if tank.away >= tuning.homebase_reset_ticks && tank.camp > 0 {
                    tank.camp = 0;
                    tank.camp_cleared = tuning.homebase_cleared_ticks;
                }
            }
        }
        // A base punishes a long camper instead of recharging it.
        let camping = !god
            && self.config.rules.homebase_damage
            && in_camp
            && self.tanks[i].camp >= tuning.homebase_grace_ticks;
        let on_lava = self.on_lava(i);

        let tank = &mut self.tanks[i];
        if !god {
            if !camping {
                // The idle drain is unconditional, even while recharging in a base.
                tank.energy -= tuning.energy_drain_idle;
                match action {
                    Action::Moved | Action::Dug => tank.energy -= ENERGY_DRAIN_ACTION,
                    _ => {}
                }
            }
            if on_lava {
                tank.shield -= self.tuning.lava_drain;
            }
        }
        // DOS checks death before it recharges, so a tank that runs out while
        // sitting in a base still explodes.
        if !god && (tank.energy <= 0 || tank.shield <= 0) {
            return true;
        }

        if camping {
            tank.shield = drain_to(
                tank.shield,
                tuning.homebase_shield_burn,
                HOMEBASE_SHIELD_FLOOR,
            );
            tank.energy = drain_to(
                tank.energy,
                tuning.homebase_energy_burn,
                HOMEBASE_ENERGY_FLOOR,
            );
        } else if own {
            tank.energy = (tank.energy + tuning.energy_recharge_own).min(ENERGY_MAX);
            tank.shield = (tank.shield + tuning.shield_recharge).min(SHIELD_MAX);
        } else if enemy {
            tank.energy = (tank.energy + tuning.energy_recharge_enemy).min(ENERGY_MAX);
        }
        false
    }
}

/// Drops `value` by `burn` toward `floor`, stopping at the floor.
fn drain_to(value: i32, burn: i32, floor: i32) -> i32 {
    if value > floor {
        (value - burn).max(floor)
    } else {
        value
    }
}
