use super::*;

impl Match {
    pub fn edit_rules(&mut self, edit: impl FnOnce(&mut Rules)) {
        let mut rules = self.config.rules.clone();
        edit(&mut rules);
        self.apply_rules(&rules);
    }

    /// Takes the rules a running match may change; the world size stays.
    /// Returns whether the map was rebuilt.
    pub fn apply_rules(&mut self, next: &Rules) -> bool {
        let next = Rules {
            world_w: self.config.rules.world_w,
            world_h: self.config.rules.world_h,
            ..next.clone()
        };
        let old = std::mem::replace(&mut self.config.rules, next);
        let rules = &self.config.rules;
        if old.mines != rules.mines {
            if rules.mines {
                self.pickups = self.fresh_pickups();
            } else {
                self.mines.clear();
                self.pickups.clear();
            }
        }
        let remap = old.map_differs(rules);
        if remap {
            self.remap(rules.bases_adjacent);
        }
        remap
    }
}
