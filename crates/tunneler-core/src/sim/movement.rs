use super::*;

/// The effective move gate at the candidate step: the hardest cell under the
/// sprite (a firing tank's clear barrel masks dirt to 2), and whether any
/// sprite cell is dirt. `dirt` is only read when `hardness < 3`.
pub(super) struct Footprint {
    hardness: i32,
    dirt: bool,
}

impl Footprint {
    const FREE: Footprint = Footprint {
        hardness: 0,
        dirt: false,
    };
    const BLOCKED: Footprint = Footprint {
        hardness: 3,
        dirt: false,
    };
}

impl Match {
    /// Whether the sprite at (x, y) would touch solid terrain or any live tank,
    /// including one it already overlaps. Placement and respawn use this.
    pub(super) fn spot_blocked(&self, i: usize, x: i32, y: i32, dir: Dir) -> bool {
        self.tanks[i].no_clip.collides()
            && (self.tank_under_sprite(i, x, y, dir) || self.solid_under_sprite(x, y, dir))
    }
    /// Whether a tank may be placed at (x, y) facing `dir`: the sprite clears
    /// solid terrain and every live tank except `ignore`.
    pub(super) fn spot_clear(&self, x: i32, y: i32, dir: Dir, ignore: Option<usize>) -> bool {
        !self.solid_under_sprite(x, y, dir)
            && !self.tanks.iter().enumerate().any(|(j, other)| {
                Some(j) != ignore
                    && other.alive
                    && overlaps(shape(dir), x, y, shape(other.dir), other.x, other.y)
            })
    }
    /// Fragments cap a cell at hardness 2, so only solid terrain can
    /// refuse a placement; checking `is_solid` skips those reads.
    fn solid_under_sprite(&self, x: i32, y: i32, dir: Dir) -> bool {
        shape(dir)
            .pixels
            .iter()
            .any(|&(px, py, _)| self.world.get(x + px, y + py).is_solid())
    }
    /// Whether another live tank shares a pixel with the sprite at (x, y)
    /// facing `dir`. The facing masks make this one test per tank instead of a
    /// scan of every sprite pixel.
    pub(super) fn tank_under_sprite(&self, i: usize, x: i32, y: i32, dir: Dir) -> bool {
        let s = shape(dir);
        self.tanks.iter().enumerate().any(|(j, other)| {
            j != i && other.alive && overlaps(s, x, y, shape(other.dir), other.x, other.y)
        })
    }
    /// The tank-collision test for movement: a tank that already overlaps
    /// another may drive or turn through it until they come apart. Without this
    /// two overlapped tanks could never separate.
    fn tank_under_sprite_moving(&self, i: usize, x: i32, y: i32, dir: Dir) -> bool {
        let own = &self.tanks[i];
        let own_shape = shape(own.dir);
        let s = shape(dir);
        self.tanks.iter().enumerate().any(|(j, other)| {
            j != i
                && other.alive
                && !overlaps(own_shape, own.x, own.y, shape(other.dir), other.x, other.y)
                && overlaps(s, x, y, shape(other.dir), other.x, other.y)
        })
    }
    pub(super) fn movement_blocked(&self, i: usize, x: i32, y: i32, dir: Dir) -> bool {
        self.tanks[i].no_clip.collides()
            && (self.tank_under_sprite_moving(i, x, y, dir) || self.solid_under_sprite(x, y, dir))
    }
    /// The clear cell in `team`'s base nearest to `near`, or `near` when the
    /// whole base is unfit.
    pub(super) fn nearest_in_base(
        &self,
        team: u8,
        near: (i32, i32),
        clear: impl Fn(i32, i32) -> bool,
    ) -> (i32, i32) {
        let (cx, cy) = self.base_centers[team as usize];
        let mut best = near;
        let mut best_dist = i32::MAX;
        for y in cy - map::BASE_HALF + 1..=cy + map::BASE_HALF - 1 {
            for x in cx - map::BASE_HALF + 1..=cx + map::BASE_HALF - 1 {
                let dist = (x - near.0) * (x - near.0) + (y - near.1) * (y - near.1);
                if dist < best_dist && clear(x, y) {
                    best = (x, y);
                    best_dist = dist;
                }
            }
        }
        best
    }
    pub(super) fn tick_tank(&mut self, i: usize, dos_frame: bool) -> Action {
        self.tanks[i].invulnerable_ticks = self.tanks[i].invulnerable_ticks.saturating_sub(1);
        let next = self.tanks[i].next_dir();
        if next != self.tanks[i].requested {
            let was_moving = self.tanks[i].requested.is_some();
            self.tanks[i].requested = next;
            if !was_moving && next.is_some_and(|d| d != self.tanks[i].dir) {
                self.tanks[i].turn_grace = if self.tanks[i].direct() {
                    BOT_TURN_TICKS
                } else {
                    TURN_GRACE_TICKS
                };
            }
        }
        let Some(d) = next else {
            return Action::Idle;
        };
        // The blocked buzz on a ~18 Hz DOS frame reuses the footprint of the
        // step. A rotation clears the dirt under the new facing, so the
        // footprint is taken again before a step that follows it.
        let mut foot = None;
        if dos_frame {
            let f = self.footprint(i, d);
            if f.hardness > 2 {
                self.song.effect(sound::BLOCKED, i as u8, &mut self.rng);
            }
            foot = Some(f);
        }
        let can_move = self.tanks[i].turn_grace == 0;
        if !can_move {
            self.tanks[i].turn_grace -= 1;
        }
        if self.tanks[i].dir != d {
            if self.fits(i, d) {
                self.rotate(i, d);
                foot = None;
            } else {
                // A held direction may dig or move into it once the grace after
                // the turn has passed, even when the turn itself would overlap
                // solid.
                if !can_move {
                    return Action::Idle;
                }
                let foot = foot.unwrap_or_else(|| self.footprint(i, d));
                if foot.hardness >= 3 {
                    return Action::Idle;
                }
                self.bank_movement(i);
                if self.tanks[i].move_acc < FIXED {
                    return Action::Idle;
                }
                if foot.hardness == 1 {
                    self.clear_facing_dirt(i, d);
                }
                let action = self.tank_step(i, d, foot);
                if action == Action::Moved {
                    self.tanks[i].dir = d;
                }
                return self.step_while_due(i, d, None, action);
            }
        }
        if !can_move {
            return Action::Idle;
        }
        self.bank_movement(i);
        self.step_while_due(i, d, foot, Action::Idle)
    }
    /// Banks this tick's movement, scaled by the tank's speed cheat.
    pub(super) fn bank_movement(&mut self, i: usize) {
        self.tanks[i].move_acc += self.tuning.move_step * self.tanks[i].speed;
    }
    /// Takes every one-pixel step this tick's movement can pay for, so a speed
    /// multiplier above the tick rate's one pixel is real.
    fn step_while_due(
        &mut self,
        i: usize,
        d: Dir,
        mut foot: Option<Footprint>,
        mut action: Action,
    ) -> Action {
        while self.tanks[i].move_acc >= FIXED {
            action = self.tank_step(i, d, foot.take().unwrap_or_else(|| self.footprint(i, d)));
            if action == Action::Idle {
                self.tanks[i].move_acc = self.tanks[i].move_acc.min(FIXED - 1);
                break;
            }
        }
        action
    }
    /// The tank's position between ticks: its tile plus the banked fraction of
    /// the clear pixel it is about to enter. A tank that would dig, turn or
    /// bump keeps its tile.
    pub fn draw_position(&self, i: usize) -> (f32, f32) {
        let t = &self.tanks[i];
        let (x, y) = (t.x as f32, t.y as f32);
        let Some(d) = t.requested else {
            return (x, y);
        };
        if !t.alive || t.turn_grace > 0 || t.dir != d || t.move_acc <= 0 || t.move_acc >= FIXED {
            return (x, y);
        }
        let foot = self.footprint(i, d);
        if foot.hardness == 1 || foot.hardness >= 3 {
            return (x, y);
        }
        let f = t.move_acc as f32 / FIXED as f32;
        let (dx, dy) = d.delta();
        (x + dx as f32 * f, y + dy as f32 * f)
    }
    /// Fixed-point cost of one movement attempt, charged to `move_acc`.
    pub(super) fn move_cost(&self, d: Dir, dig: bool, cleared: i32) -> i32 {
        if self.config.rules.proportional_digging {
            let cost = FIXED + (MOVE_DIG_STEPS - 1) * FIXED * cleared / shape(d).dig_max;
            cost.min(MOVE_DIG_STEPS * FIXED)
        } else if dig {
            MOVE_DIG_STEPS * FIXED
        } else {
            FIXED
        }
    }
    /// Whether the tank's sprite at its own position clears every solid and
    /// every tank it does not already overlap, so an in-place rotation is
    /// possible.
    pub(super) fn fits(&self, i: usize, d: Dir) -> bool {
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        !self.movement_blocked(i, x, y, d)
    }
    /// DOS `footprint_hardness(candidate)`: the hardest cell under the tank's
    /// sprite one step along `d`, and whether any of those cells is dirt.
    pub(super) fn footprint(&self, i: usize, d: Dir) -> Footprint {
        if !self.tanks[i].no_clip.collides() {
            return Footprint::FREE;
        }
        let (dx, dy) = d.delta();
        let (x, y) = (self.tanks[i].x + dx, self.tanks[i].y + dy);
        if self.tank_under_sprite_moving(i, x, y, d) {
            return Footprint::BLOCKED;
        }
        let mut hardness = 0;
        let mut dirt = false;
        let mut turret_dirt = false;
        for &(px, py, kind) in &shape(d).pixels {
            let Some(ci) = self.world.cell_index(x + px, y + py) else {
                hardness = 3;
                continue;
            };
            let base = self.world.tiles()[ci].hardness();
            // A solid cell is already at 3, so it needs no fragment read.
            let masked = base < 3 && self.fragment_count[ci] > 0;
            hardness = hardness.max(if masked { base.max(2) } else { base });
            // Hardness 1 is exactly dirt; deriving it here saves a second tile
            // read and predicate per pixel.
            let is_dirt = base == 1;
            dirt |= is_dirt;
            turret_dirt |= kind == Pixel::Barrel && is_dirt;
        }
        // Holding fire with the barrel in clear ground masks the hull's dirt
        // exactly like a live fragment does.
        let firing = self.tanks[i].buttons & BTN_FIRE != 0;
        if hardness == 1 && firing && !turret_dirt {
            hardness = 2;
        }
        Footprint { hardness, dirt }
    }
    pub(super) fn fragment_enter(&mut self, x: i32, y: i32) {
        if let Some(i) = self.world.cell_index(x, y) {
            self.fragment_count[i] += 1;
            self.fragments_dirty = true;
        }
    }
    pub(super) fn fragment_leave(&mut self, x: i32, y: i32) {
        if let Some(i) = self.world.cell_index(x, y) {
            self.fragment_count[i] -= 1;
            self.fragments_dirty = true;
        }
    }
    /// The last letter of the hidden word a tank clears gives that tank the
    /// rainbow. Shots and explosions do not count; only tunneling does.
    pub(super) fn egg_dug(&mut self, x: i32, y: i32, actor: usize) {
        let Some((ex, ey)) = self.egg else { return };
        if !map::egg_pixel(x - ex, y - ey) {
            return;
        }
        let intact = (0..map::EGG_H).any(|dy| {
            (0..map::EGG_W)
                .any(|dx| map::egg_pixel(dx, dy) && self.world.get(ex + dx, ey + dy).is_dirt())
        });
        if !intact {
            self.tanks[actor].rainbow = true;
        }
    }
    pub(super) fn rotate(&mut self, i: usize, d: Dir) {
        if self.tanks[i].no_clip.digs() {
            self.clear_facing_dirt(i, d);
        }
        self.tanks[i].dir = d;
    }
    /// A tank-made hole: records who dug it, so bots can tell enemy digging
    /// from their own, and checks the hidden word.
    pub(super) fn carve(&mut self, x: i32, y: i32, actor: usize) {
        self.dug_cells.push((x, y));
        self.tanks[actor].stats[Stat::Tunnel] += 1;
        self.world.set(x, y, Terrain::Empty);
        self.world.set_dug(x, y, actor as u8);
        self.egg_dug(x, y, actor);
    }
    pub(super) fn clear_facing_dirt(&mut self, i: usize, d: Dir) -> u32 {
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        let mut cleared = 0;
        for &(px, py, _) in &shape(d).pixels {
            let (tx, ty) = (x + px, y + py);
            if self.world.get(tx, ty).is_dirt() {
                self.carve(tx, ty, i);
                cleared += 1;
            }
        }
        cleared
    }
    fn free_step(&mut self, i: usize, d: Dir) -> Action {
        let digs = self.tanks[i].no_clip.digs();
        let mut cleared = 0;
        if digs {
            cleared += self.clear_facing_dirt(i, d);
        }
        let (dx, dy) = d.delta();
        self.tanks[i].x += dx;
        self.tanks[i].y += dy;
        if digs {
            cleared += self.clear_facing_dirt(i, d);
        }
        if cleared > 0 {
            self.song.effect(sound::DIG, i as u8, &mut self.rng);
        }
        self.tanks[i].stats[Stat::Distance] += 1;
        self.tanks[i].move_acc -= FIXED;
        Action::Moved
    }
    /// Attempts the one-pixel step at a precomputed footprint: `1` digs in
    /// place, `0` or `2` moves, `>= 3` is refused. Digging carves the full
    /// forward face; a mask (hardness 2, a firing tank's clear
    /// barrel) lets the tank move over dirt.
    pub(super) fn tank_step(&mut self, i: usize, d: Dir, foot: Footprint) -> Action {
        if !self.tanks[i].no_clip.collides() {
            return self.free_step(i, d);
        }
        if foot.hardness >= 3 {
            self.tanks[i].move_acc -= FIXED;
            return Action::Idle;
        }
        let (dx, dy) = d.delta();
        let (x, y) = (self.tanks[i].x, self.tanks[i].y);
        let firing = self.tanks[i].buttons & BTN_FIRE != 0;
        let dig = foot.hardness == 1;
        let carve = foot.dirt || (firing && !self.config.rules.proportional_digging);
        let mut cleared = 0i32;
        if carve {
            for &(px, py) in &shape(d).delete {
                let (tx, ty) = (x + px, y + py);
                if self.world.get(tx, ty).is_dirt() {
                    self.carve(tx, ty, i);
                    cleared += 1;
                }
            }
        }
        if cleared > 0 {
            self.song.effect(sound::DIG, i as u8, &mut self.rng);
        }
        if !dig {
            self.tanks[i].x += dx;
            self.tanks[i].y += dy;
            self.tanks[i].stats[Stat::Distance] += 1;
        }
        self.tanks[i].move_acc -= self.move_cost(d, dig, cleared);
        if dig || foot.dirt {
            Action::Dug
        } else {
            Action::Moved
        }
    }
}
