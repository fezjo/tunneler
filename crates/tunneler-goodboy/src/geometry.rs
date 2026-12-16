use tunneler_core::input::{BTN_DOWN, BTN_LEFT, BTN_RIGHT, BTN_UP};
use tunneler_core::projectile::{distance, FIXED};
use tunneler_core::shape::{shape, Dir};
use tunneler_core::sim::Match;
use tunneler_core::tuning::{ENERGY_DRAIN_ACTION, MOVE_DIG_STEPS};
use tunneler_core::world::Terrain;
use tunneler_route::CellCost;

pub trait View {
    fn w(&self) -> i32;
    fn h(&self) -> i32;
    fn terrain(&self, x: i32, y: i32) -> Terrain;
}

impl View for Match {
    fn w(&self) -> i32 {
        self.world.w
    }

    fn h(&self) -> i32 {
        self.world.h
    }

    fn terrain(&self, x: i32, y: i32) -> Terrain {
        self.world.get(x, y)
    }
}

pub type Cell = (i32, i32);
pub type Cells = Vec<(Cell, CellCost)>;

pub const DANGER_RADIUS: i32 = 6;
pub const DANGER_HORIZON: i32 = 96;
pub const DANGER_EXTRA: u32 = 1 << 24;
pub const WINDOW_RADIUS: i32 = DANGER_HORIZON;
pub const MINE_CLEARANCE: i32 = 4;
pub const MOVING: u8 = BTN_UP | BTN_DOWN | BTN_LEFT | BTN_RIGHT;

pub use tunneler_core::map::chebyshev;

pub fn dir_toward(from: Cell, to: Cell) -> Dir {
    let want = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
    Dir::ALL
        .iter()
        .copied()
        .find(|d| d.delta() == want)
        .unwrap_or(Dir::N)
}

pub fn turn_distance(from: Dir, to: Dir) -> i32 {
    let diff = (from as i32 - to as i32).rem_euclid(8);
    diff.min(8 - diff)
}

pub fn move_buttons(d: Dir) -> u8 {
    let (dx, dy) = d.delta();
    let mut b = 0;
    if dy < 0 {
        b |= BTN_UP;
    } else if dy > 0 {
        b |= BTN_DOWN;
    }
    if dx < 0 {
        b |= BTN_LEFT;
    } else if dx > 0 {
        b |= BTN_RIGHT;
    }
    b
}

pub fn route_shapes() -> [Vec<Cell>; 8] {
    std::array::from_fn(|i| {
        shape(Dir::ALL[i])
            .pixels
            .iter()
            .map(|&(x, y, _)| (x, y))
            .collect()
    })
}

#[derive(Clone, Copy)]
pub struct Drain {
    pub move_step: i32,
    pub idle: i32,
}

impl Drain {
    pub fn dig(self) -> i32 {
        let ticks = FIXED / self.move_step;
        (MOVE_DIG_STEPS + 1) * ticks * self.idle + 2 * ENERGY_DRAIN_ACTION
    }

    pub fn cell(self, view: &dyn View, cell: Cell) -> i32 {
        let dirt =
            (-2..=2).any(|dy| (-2..=2).any(|dx| view.terrain(cell.0 + dx, cell.1 + dy).is_dirt()));
        if dirt {
            self.dig()
        } else {
            FIXED / self.move_step * self.idle + ENERGY_DRAIN_ACTION
        }
    }
}

pub fn burns(view: &dyn View, pos: Cell, d: Dir) -> bool {
    let (dx, dy) = d.delta();
    (1..=2).any(|n| {
        shape(d).pixels.iter().any(|&(px, py, _)| {
            view.terrain(pos.0 + n * dx + px, pos.1 + n * dy + py)
                .is_lava()
        })
    })
}

pub fn digs_ahead(view: &dyn View, pos: Cell, d: Dir) -> bool {
    let (dx, dy) = d.delta();
    shape(d)
        .pixels
        .iter()
        .any(|&(px, py, _)| view.terrain(pos.0 + dx + px, pos.1 + dy + py).is_dirt())
}

pub fn fits_any_facing(view: &dyn View, x: i32, y: i32) -> bool {
    Dir::ALL.iter().any(|&d| {
        shape(d)
            .pixels
            .iter()
            .all(|&(px, py, _)| !view.terrain(x + px, y + py).is_solid())
    })
}

pub fn ray_hits(view: &dyn View, from: Cell, d: Dir, pos: Cell) -> bool {
    let (dx, dy) = d.delta();
    let (mut x, mut y) = from;
    for _ in 0..DANGER_HORIZON {
        x += dx;
        y += dy;
        if distance(pos.0 - x, pos.1 - y) < 4 {
            return true;
        }
        if view.terrain(x, y).blocks_shots() {
            return false;
        }
    }
    false
}

pub fn ray_cells(view: &dyn View, from: Cell, d: Dir, center: Cell, out: &mut Cells) {
    let (dx, dy) = d.delta();
    let (mut x, mut y) = from;
    for _ in 0..DANGER_HORIZON {
        x += dx;
        y += dy;
        if view.terrain(x, y).blocks_shots() {
            return;
        }
        for cy in y - 3..=y + 3 {
            for cx in x - 3..=x + 3 {
                if chebyshev((cx, cy), center) <= WINDOW_RADIUS && distance(cx - x, cy - y) < 4 {
                    out.push(((cx, cy), CellCost::Extra(DANGER_EXTRA)));
                }
            }
        }
    }
}

pub fn exposed(
    view: &dyn View,
    pos: Cell,
    mut enemies: impl Iterator<Item = (Cell, Dir)> + Clone,
    mut bullets: impl Iterator<Item = (Cell, Dir)>,
) -> bool {
    enemies
        .clone()
        .any(|(at, _)| chebyshev(pos, at) <= DANGER_RADIUS)
        || enemies.any(|(at, d)| ray_hits(view, muzzle(at, d), d, pos))
        || bullets.any(|(at, d)| ray_hits(view, at, d, pos))
}

pub fn muzzle(at: Cell, d: Dir) -> Cell {
    let (mx, my) = shape(d).muzzle;
    (at.0 + mx, at.1 + my)
}

pub fn block_tanks(out: &mut Cells, center: Cell, tanks: impl Iterator<Item = (Cell, Dir)>) {
    for (at, d) in tanks {
        for &(px, py, _) in &shape(d).pixels {
            let cell = (at.0 + px, at.1 + py);
            if inside(center, cell) {
                out.push((cell, CellCost::Blocked));
            }
        }
    }
}

pub fn block_mines(out: &mut Cells, center: Cell, mines: impl Iterator<Item = Cell>) {
    for (mx, my) in mines {
        for y in my - MINE_CLEARANCE..=my + MINE_CLEARANCE {
            for x in mx - MINE_CLEARANCE..=mx + MINE_CLEARANCE {
                if inside(center, (x, y)) {
                    out.push(((x, y), CellCost::Blocked));
                }
            }
        }
    }
}

pub fn danger_cells(
    view: &dyn View,
    out: &mut Cells,
    center: Cell,
    enemies: impl Iterator<Item = (Cell, Dir)>,
    bullets: impl Iterator<Item = (Cell, Dir)>,
) {
    for (at, d) in enemies {
        for y in at.1 - DANGER_RADIUS..=at.1 + DANGER_RADIUS {
            for x in at.0 - DANGER_RADIUS..=at.0 + DANGER_RADIUS {
                if inside(center, (x, y)) {
                    out.push(((x, y), CellCost::Extra(DANGER_EXTRA)));
                }
            }
        }
        ray_cells(view, muzzle(at, d), d, center, out);
    }
    for (at, d) in bullets {
        ray_cells(view, at, d, center, out);
    }
}

pub fn tidy(mut costs: Cells) -> Cells {
    costs.sort_unstable();
    costs.dedup();
    costs
}

fn inside(center: Cell, cell: Cell) -> bool {
    cell != center && chebyshev(cell, center) <= WINDOW_RADIUS
}

pub fn mine_at(mut mines: impl Iterator<Item = Cell>, pos: Cell) -> bool {
    mines.any(|mine| chebyshev(pos, mine) <= MINE_CLEARANCE)
}

pub fn mine_ok(mut mines: impl Iterator<Item = Cell>, from: Cell, to: Cell) -> bool {
    let (dx, dy) = ((to.0 - from.0).signum(), (to.1 - from.1).signum());
    let next = (to.0 + dx, to.1 + dy);
    mines.all(|at| {
        let (d0, d1, d2) = (chebyshev(from, at), chebyshev(to, at), chebyshev(next, at));
        (d1 > MINE_CLEARANCE && d2 > MINE_CLEARANCE) || (d1 >= d0 && d2 >= d1)
    })
}

pub fn clear_goal(goal: Cell, blocked: impl Fn(Cell) -> bool) -> Cell {
    if !blocked(goal) {
        return goal;
    }
    let mut best: Option<(i32, Cell)> = None;
    for dy in -8..=8 {
        for dx in -8..=8 {
            let p = (goal.0 + dx, goal.1 + dy);
            if blocked(p) {
                continue;
            }
            let d = chebyshev(p, goal);
            if best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, p));
            }
        }
    }
    best.map_or(goal, |(_, p)| p)
}

pub trait Footing {
    fn can_step(&self, d: Dir) -> bool;
    fn burns(&self, d: Dir) -> bool;
    fn mine_ok(&self, from: Cell, to: Cell) -> bool;
    fn exposed(&self, cell: Cell) -> bool;
}

fn ahead(pos: Cell, d: Dir) -> Cell {
    let (dx, dy) = d.delta();
    (pos.0 + dx, pos.1 + dy)
}

pub fn escape_mine(
    f: &impl Footing,
    pos: Cell,
    mines: impl Iterator<Item = Cell> + Clone,
) -> Option<Dir> {
    if !mine_at(mines.clone(), pos) {
        return None;
    }
    Dir::ALL
        .iter()
        .copied()
        .filter(|&d| {
            let q = ahead(pos, d);
            f.can_step(d)
                && !f.burns(d)
                && mines.clone().all(|at| {
                    let to = chebyshev(q, at);
                    to > MINE_CLEARANCE || to >= chebyshev(pos, at)
                })
        })
        .max_by_key(|&d| {
            let q = ahead(pos, d);
            mines
                .clone()
                .map(|at| chebyshev(q, at))
                .min()
                .unwrap_or(i32::MAX)
        })
}

pub fn step_dir(
    f: &impl Footing,
    pos: Cell,
    path: &[Cell],
    reverse_ok: bool,
    priced: bool,
) -> Option<Dir> {
    let want = dir_toward(pos, path[1]);
    let risk = |d: Dir| i32::from(f.exposed(ahead(pos, d)));
    if f.can_step(want)
        && !f.burns(want)
        && f.mine_ok(pos, ahead(pos, want))
        && (priced || risk(want) == 0)
    {
        return Some(want);
    }
    let goal = *path.last().unwrap();
    let reach = chebyshev(pos, goal);
    let mut best: Option<((i32, i32, i32), Dir)> = None;
    for pass in 0..2 {
        for d in Dir::ALL {
            if !f.can_step(d) || (pass == 0 && f.burns(d)) {
                continue;
            }
            let q = ahead(pos, d);
            if !f.mine_ok(pos, q) {
                continue;
            }
            if chebyshev(q, goal) > reach && !reverse_ok {
                continue;
            }
            let key = (risk(d), chebyshev(q, goal), chebyshev(q, path[1]));
            if best.is_none_or(|(k, _)| key < k) {
                best = Some((key, d));
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|(_, d)| d)
        .or_else(|| f.mine_ok(pos, ahead(pos, want)).then_some(want))
}

pub fn step_out(f: &impl Footing, pos: Cell, goal: Cell) -> Option<Dir> {
    Dir::ALL
        .iter()
        .copied()
        .filter(|&d| f.can_step(d) && !f.burns(d) && f.mine_ok(pos, ahead(pos, d)))
        .min_by_key(|&d| {
            let q = ahead(pos, d);
            (i32::from(f.exposed(q)), chebyshev(q, goal))
        })
}
