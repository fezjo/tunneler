use super::ROCK_BORDER;
use crate::map::chebyshev;
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// Pool centres and river bends stay this far clear of the rock border.
const MARGIN: i32 = 12;

/// How often a pool retries before giving up on a spot clear of the bases.
const PLACEMENT_TRIES: i32 = 16;

/// Half the 7x7 clear box a tank needs to move and turn.
pub(crate) const TANK_HALF: i32 = 3;

/// Sprinkles `count` irregular pools of a modern terrain over the dirt, in
/// place. Only dirt is replaced, so rock, base walls and the border stay, and
/// every pool keeps `clear` pixels of dirt around each base centre so a base is
/// never walled in by terrain that cannot be dug.
pub fn scatter(
    world: &mut World,
    rng: &mut Pcg32,
    terrain: Terrain,
    count: i32,
    radius: (i32, i32),
    base_centers: &[(i32, i32)],
    clear: i32,
) {
    let lo = ROCK_BORDER + MARGIN;
    for _ in 0..count {
        for _ in 0..PLACEMENT_TRIES {
            let r = rng.range(radius.0, radius.1);
            let cx = rng.range(lo, world.w - lo);
            let cy = rng.range(lo, world.h - lo);
            if !world.get(cx, cy).is_dirt() {
                continue;
            }
            if paint_pool(world, rng, terrain, (cx, cy), r, base_centers, clear) >= r * r {
                break;
            }
        }
    }
}

/// Half-width of a gentle plank bridge: 3-px stone rails and a 13-px deck.
const BRIDGE_HALF: i32 = 9;

/// Rock rails on each side of the deck.
const BRIDGE_RAILS: i32 = 3;

/// Gentle sideways bow at the middle of the bridge.
const BRIDGE_BOW: i32 = 6;

/// How far the deck reaches onto each bank to clear a tank-wide approach.
const BRIDGE_APPROACH: i32 = 8;

/// Dirt cleared beyond the rails at each landing.
const BRIDGE_APRON: i32 = 2;

/// A clear landing pad at each bridge end: 19 px wide by 11 px deep, so the
/// tank can leave the bridge and turn without scraping an obstruction.
const LANDING_HALF: i32 = 9;
const LANDING_DEPTH: i32 = 11;

/// Half-width of the tank's safe centre line at the narrow bridge end.
const BRIDGE_ENTRY_HALF: i32 = 1;

/// One bridge roughly every this many pixels along each water river.
const BRIDGE_SPACING: i32 = 150;

/// A candidate bridge crossing, kept so bridges can be chosen after every
/// liquid is in place.
#[derive(Clone, Copy)]
pub struct Crossing {
    x: i32,
    y: i32,
    across: bool,
    river: u8,
    along: i32,
    water: bool,
}

/// Paints one long river: a meandering band from one side of the rock border to
/// the other, widening downstream. Returns candidate crossings so the caller
/// can place bridges after every liquid is in place. Like `scatter` it only
/// replaces dirt and keeps off the bases.
pub fn river(
    world: &mut World,
    rng: &mut Pcg32,
    terrain: Terrain,
    radius: (i32, i32),
    base_centers: &[(i32, i32)],
    clear: i32,
    river_id: u8,
) -> Vec<Crossing> {
    /// How far the band may wander off its straight line.
    const AMP: i32 = 48;
    /// Pixels between changes of the meander's slope.
    const BEND: i32 = 8;
    /// Slope is kept in eighths of a pixel per pixel.
    const SLOPE_SCALE: i32 = 8;
    /// How strongly a bend is pulled back toward the straight course.
    const PULL: i32 = 200;
    /// Roughly how far apart candidate crossings are.
    const CROSSING_SPACING: i32 = 60;
    let lo = ROCK_BORDER + MARGIN;
    let (hi_x, hi_y) = (world.w - lo, world.h - lo);
    let across = rng.below(2) == 0;
    let hi = if across { hi_y } else { hi_x };
    let reach = AMP.min((hi - lo) / 2);
    let end = if across { world.w } else { world.h } - ROCK_BORDER;
    let from = rng.range(lo + reach, hi - reach);
    let to = rng.range(lo + reach, hi - reach);
    let len = end - ROCK_BORDER;
    let mut slope: i32 = 0;
    let mut offset: i32 = 0;
    let mut width = radius.0;
    let mut crossings = Vec::new();
    let mut next_crossing = rng.range(CROSSING_SPACING / 4, CROSSING_SPACING / 2);
    for t in 0..=len {
        if t % BEND == 0 {
            slope = (slope + rng.range(-1, 1) - offset / PULL).clamp(-SLOPE_SCALE, SLOPE_SCALE);
        }
        offset = (offset + slope).clamp(-AMP * SLOPE_SCALE, AMP * SLOPE_SCALE);
        let target = radius.0 + (radius.1 - radius.0) * t / len;
        width += (target - width).signum();
        let along = ROCK_BORDER + t;
        let line = from + (to - from) * t / len;
        let (x, y) = if across {
            (along, (line + offset / SLOPE_SCALE).clamp(lo, hi_y))
        } else {
            ((line + offset / SLOPE_SCALE).clamp(lo, hi_x), along)
        };
        paint_disc(world, terrain, x, y, width, base_centers, clear);
        if t >= next_crossing {
            crossings.push(Crossing {
                x,
                y,
                across,
                river: river_id,
                along: t,
                water: terrain.is_water(),
            });
            next_crossing = t + rng.range(CROSSING_SPACING / 2, CROSSING_SPACING);
        }
    }
    crossings
}

/// A pocket up to this many cells is an unreachable nook, not a split.
const POCKET: usize = 200;

/// How far along a bridge a liquid run may lie.
const REACH: i32 = 48;

/// The span of every liquid the bridge at `(x, y)` crosses, along its length.
fn bridge_span(world: &World, x: i32, y: i32, across: bool) -> Option<(i32, i32)> {
    let tile = |w: i32, d: i32| {
        if across {
            world.get(x + w, y + d)
        } else {
            world.get(x + d, y + w)
        }
    };
    let (mut lo, mut hi) = (i32::MAX, i32::MIN);
    for w in -(BRIDGE_HALF + BRIDGE_BOW)..=(BRIDGE_HALF + BRIDGE_BOW) {
        let mut d = -REACH;
        while d <= REACH {
            if !tile(w, d).is_liquid() {
                d += 1;
                continue;
            }
            lo = lo.min(d);
            while d <= REACH && tile(w, d).is_liquid() {
                d += 1;
            }
            hi = hi.max(d - 1);
        }
    }
    (lo <= hi).then_some((lo, hi))
}

/// A bridge site: the crossing, its span along the bridge, and the geometry
/// derived from them.
#[derive(Clone, Copy)]
struct Bridge {
    crossing: Crossing,
    mid: i32,
    half_len: i32,
    span: i32,
}

impl Bridge {
    fn new(world: &World, crossing: Crossing) -> Option<Self> {
        let (lo, hi) = bridge_span(world, crossing.x, crossing.y, crossing.across)?;
        Some(Self {
            crossing,
            mid: (lo + hi) / 2,
            half_len: (hi - lo) / 2 + BRIDGE_APPROACH,
            span: hi - lo,
        })
    }

    fn point(&self, w: i32, d: i32) -> (i32, i32) {
        if self.crossing.across {
            (self.crossing.x + w, self.crossing.y + d)
        } else {
            (self.crossing.x + d, self.crossing.y + w)
        }
    }

    fn start(&self) -> i32 {
        self.mid - self.half_len
    }

    fn stop(&self) -> i32 {
        self.mid + self.half_len
    }

    fn bow(&self, d: i32) -> i32 {
        let t = (d - self.mid).abs();
        ((self.half_len * self.half_len - t * t) * BRIDGE_BOW) / (self.half_len * self.half_len)
    }

    fn landing(&self, side: i32) -> i32 {
        self.mid + side * (self.half_len + 1)
    }

    fn landings(&self) -> [(i32, i32); 2] {
        [-1, 1].map(|side| self.point(0, self.landing(side)))
    }

    fn padded(&self) -> (i32, i32) {
        let d = self.half_len + 1 + LANDING_DEPTH;
        (self.mid - d, self.mid + d)
    }

    fn rect(&self) -> (i32, i32, i32, i32) {
        let (d0, d1) = self.padded();
        let (x0, y0) = self.point(-(BRIDGE_HALF + BRIDGE_APRON), d0);
        let (x1, y1) = self.point(BRIDGE_BOW + BRIDGE_HALF + BRIDGE_APRON, d1);
        (x0, x1, y0, y1)
    }

    fn landings_clear(&self, world: &World) -> bool {
        [-1, 1].iter().all(|&side| {
            let d = self.landing(side);
            (-LANDING_HALF..=LANDING_HALF).all(|w| {
                (0..LANDING_DEPTH).all(|step| {
                    let (x, y) = self.point(w, d + side * step);
                    !world.get(x, y).is_solid()
                })
            })
        })
    }

    fn bank_region(&self, world: &World, label: &[i32], sizes: &[usize], side: i32) -> Option<i32> {
        let d = self.landing(side);
        let mut best: Option<(usize, i32)> = None;
        for w in -BRIDGE_ENTRY_HALF..=BRIDGE_ENTRY_HALF {
            let (x, y) = self.point(w, d);
            let Some(i) = world.cell_index(x, y) else {
                continue;
            };
            let id = label[i];
            if id < 0 || sizes[id as usize] <= POCKET {
                continue;
            }
            let size = sizes[id as usize];
            if best.is_none_or(|(best, _)| size > best) {
                best = Some((size, id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn paint(&self, world: &mut World) {
        let start = self.start();
        let stop = self.stop();
        for d in start..=stop {
            let bow = self.bow(d);
            let light = (d - start) % 3 == 0;
            let landing = d <= start + 2 || d >= stop - 2;
            let reach = if landing {
                BRIDGE_HALF + BRIDGE_APRON
            } else {
                BRIDGE_HALF
            };
            for w in -reach..=reach {
                let (x, y) = self.point(w + bow, d);
                let cell = world.get(x, y);
                if w.abs() > BRIDGE_HALF {
                    if cell.is_dirt() || cell == Terrain::Rock {
                        world.set(x, y, Terrain::DirtLight);
                    }
                } else if w.abs() > BRIDGE_HALF - BRIDGE_RAILS {
                    if cell.is_liquid() || cell.is_dirt() || cell == Terrain::Rock {
                        world.set(x, y, Terrain::Rock);
                    }
                } else if cell.is_liquid() || cell.is_dirt() || cell == Terrain::Rock {
                    world.set(
                        x,
                        y,
                        if light {
                            Terrain::DirtLight
                        } else {
                            Terrain::DirtDark
                        },
                    );
                }
            }
        }
    }
}

fn overlaps(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 <= b.1 && b.0 <= a.1 && a.2 <= b.3 && b.2 <= a.3
}

/// The connected regions with a clear 7x7 box, which fits the tank in any
/// facing, one label per cell (`-1` where it does not fit) and the size of each
/// region.
pub(crate) fn tank_regions(world: &World) -> (Vec<i32>, Vec<usize>) {
    fn union(parent: &mut [usize], size: &mut [usize], a: usize, b: usize) {
        let (mut a, mut b) = (find(parent, a), find(parent, b));
        if a == b {
            return;
        }
        if size[a] < size[b] {
            std::mem::swap(&mut a, &mut b);
        }
        parent[b] = a;
        size[a] += size[b];
    }
    fn push_run(
        parent: &mut Vec<usize>,
        size: &mut Vec<usize>,
        runs: &mut Vec<(usize, usize, usize)>,
        start: usize,
        end: usize,
        width: usize,
    ) {
        let id = parent.len();
        parent.push(id);
        size.push(width);
        runs.push((start, end, id));
    }

    let w = world.w as usize;
    let h = world.h as usize;
    let stride = w + 1;
    let tiles = world.tiles();
    let mut solid = vec![0i32; stride * (h + 1)];
    for y in 0..h {
        let row = y * w;
        let cur = (y + 1) * stride;
        let prev = y * stride;
        for x in 0..w {
            let here = i32::from(tiles[row + x].is_solid());
            solid[cur + x + 1] = here + solid[prev + x + 1] + solid[cur + x] - solid[prev + x];
        }
    }

    let half = TANK_HALF as usize;
    let mut parent: Vec<usize> = Vec::new();
    let mut size: Vec<usize> = Vec::new();
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    let mut row_start = Vec::with_capacity(h + 1);
    for y in 0..h {
        row_start.push(runs.len());
        if y < half || y >= h - half {
            continue;
        }
        let row = (y + half + 1) * stride;
        let prev = (y - half) * stride;
        let mut open = None;
        for x in half..w - half {
            let clear =
                solid[row + x + half + 1] - solid[row + x - half] - solid[prev + x + half + 1]
                    + solid[prev + x - half]
                    == 0;
            match (clear, open) {
                (true, None) => open = Some(x),
                (false, Some(start)) => {
                    push_run(&mut parent, &mut size, &mut runs, start, x, x - start);
                    open = None;
                }
                _ => {}
            }
        }
        if let Some(start) = open {
            push_run(
                &mut parent,
                &mut size,
                &mut runs,
                start,
                w - half,
                w - half - start,
            );
        }

        let prev_start = row_start[y - 1];
        let cur_start = row_start[y];
        let mut p = prev_start;
        for r in cur_start..runs.len() {
            while p < cur_start && runs[p].1 <= runs[r].0 {
                p += 1;
            }
            let mut q = p;
            while q < cur_start && runs[q].0 < runs[r].1 {
                union(&mut parent, &mut size, runs[r].2, runs[q].2);
                q += 1;
            }
        }
    }
    row_start.push(runs.len());

    let mut label = vec![-1i32; w * h];
    let mut sizes = vec![0usize; parent.len()];
    for id in 0..parent.len() {
        if find(&mut parent, id) == id {
            sizes[id] = size[id];
        }
    }
    for y in 0..h {
        for r in row_start[y]..row_start[y + 1] {
            let root = find(&mut parent, runs[r].2) as i32;
            label[y * w + runs[r].0..y * w + runs[r].1].fill(root);
        }
    }
    (label, sizes)
}

/// The largest tank region's id, or -1 when no cell fits the tank.
pub(crate) fn largest_tank_region(sizes: &[usize]) -> i32 {
    sizes
        .iter()
        .enumerate()
        .max_by_key(|(_, size)| **size)
        .map(|(id, _)| id as i32)
        .unwrap_or(-1)
}

fn find(parent: &mut [usize], mut id: usize) -> usize {
    while parent[id] != id {
        parent[id] = parent[parent[id]];
        id = parent[id];
    }
    id
}

/// Places a bridge about every 150 px of each water river, then the extra
/// crossings needed to join the large tank regions. A bridge needs a clear
/// 19x11 landing pad on both banks and a span that does not overlap another.
/// Returns the landing cells of every painted bridge.
pub fn paint_bridges(world: &mut World, crossings: &[Crossing]) -> Vec<(i32, i32)> {
    let bridges: Vec<Bridge> = crossings
        .iter()
        .filter(|c| c.water)
        .filter_map(|&crossing| Bridge::new(world, crossing))
        .collect();
    let mut landings = Vec::new();
    if bridges.is_empty() {
        return landings;
    }

    let mut regular = vec![false; bridges.len()];
    let mut painted = Vec::new();
    let mut last_river = None;
    let mut next = BRIDGE_SPACING / 2;
    for (k, bridge) in bridges.iter().enumerate() {
        if !bridge.landings_clear(world) {
            continue;
        }
        if last_river != Some(bridge.crossing.river) {
            last_river = Some(bridge.crossing.river);
            next = BRIDGE_SPACING / 2;
        }
        if bridge.crossing.along < next {
            continue;
        }
        let rect = bridge.rect();
        if painted.iter().any(|r| overlaps(*r, rect)) {
            continue;
        }
        next = bridge.crossing.along + BRIDGE_SPACING;
        regular[k] = true;
        bridge.paint(world);
        landings.extend(bridge.landings());
        painted.push(rect);
    }

    let (label, sizes) = tank_regions(world);
    let mut candidates = Vec::new();
    for (k, bridge) in bridges.iter().enumerate() {
        if regular[k] {
            continue;
        }
        let Some(a) = bridge.bank_region(world, &label, &sizes, -1) else {
            continue;
        };
        let Some(b) = bridge.bank_region(world, &label, &sizes, 1) else {
            continue;
        };
        if a == b || !bridge.landings_clear(world) {
            continue;
        }
        candidates.push((bridge.span, a as usize, b as usize, bridge));
    }
    candidates.sort_by_key(|c| c.0);
    let mut parent: Vec<usize> = (0..sizes.len()).collect();
    for (_, a, b, bridge) in candidates {
        let (a, b) = (find(&mut parent, a), find(&mut parent, b));
        let rect = bridge.rect();
        if a == b || painted.iter().any(|r| overlaps(*r, rect)) {
            continue;
        }
        parent[a] = b;
        bridge.paint(world);
        landings.extend(bridge.landings());
        painted.push(rect);
    }
    landings
}

struct Lobe {
    x: i32,
    y: i32,
    r: i32,
}

/// A pool is a handful of lobes blended by an inverse-square field, so its
/// shoreline is bayed and lobed rather than a circle.
fn lobes(rng: &mut Pcg32, cx: i32, cy: i32, r: i32) -> Vec<Lobe> {
    const DIRS: [(i32, i32); 8] = [
        (1, 0),
        (1, 1),
        (0, 1),
        (-1, 1),
        (-1, 0),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let mut lobes = vec![Lobe {
        x: cx,
        y: cy,
        r: r * 2 / 3,
    }];
    for _ in 0..rng.range(4, 6) {
        let (dx, dy) = DIRS[rng.below(8) as usize];
        let mut dist = rng.range(r * 9 / 20, r * 7 / 10);
        if dx != 0 && dy != 0 {
            dist = dist * 3 / 4;
        }
        lobes.push(Lobe {
            x: cx + dx * dist,
            y: cy + dy * dist,
            r: rng.range(r * 7 / 20, r * 11 / 20).max(1),
        });
    }
    lobes
}

/// Fills the blended lobes with `terrain` where they cover dirt, and returns
/// how many cells it painted. Paints nothing, returning 0, within `clear`
/// pixels of a base centre.
fn paint_pool(
    world: &mut World,
    rng: &mut Pcg32,
    terrain: Terrain,
    (cx, cy): (i32, i32),
    r: i32,
    base_centers: &[(i32, i32)],
    clear: i32,
) -> i32 {
    const FIELD: i32 = 1 << 12;
    let along_x = rng.below(2) == 0;
    let lobes = lobes(rng, cx, cy, r);
    let reach = lobes
        .iter()
        .map(|l| chebyshev((l.x, l.y), (cx, cy)) + l.r)
        .fold(0, i32::max)
        + 1;
    if base_centers
        .iter()
        .any(|&(bx, by)| (cx - bx).pow(2) + (cy - by).pow(2) < (reach + clear).pow(2))
    {
        return 0;
    }
    let mut painted = 0;
    for y in cy - reach..=cy + reach {
        for x in cx - reach..=cx + reach {
            let field: i32 = lobes
                .iter()
                .map(|l| {
                    let (dx, dy) = (x - l.x, y - l.y);
                    let (dx, dy) = if along_x {
                        (dx, dy * 3 / 2)
                    } else {
                        (dx * 3 / 2, dy)
                    };
                    l.r * l.r * FIELD / (dx * dx + dy * dy + 1)
                })
                .sum();
            if field > FIELD && world.get(x, y).is_dirt() {
                world.set(x, y, terrain);
                painted += 1;
            }
        }
    }
    painted
}

/// Fills the disc with `terrain` where it covers dirt. Paints nothing within
/// `clear` pixels of a base centre.
fn paint_disc(
    world: &mut World,
    terrain: Terrain,
    cx: i32,
    cy: i32,
    r: i32,
    base_centers: &[(i32, i32)],
    clear: i32,
) {
    let reach = clear + r;
    if base_centers
        .iter()
        .any(|&(bx, by)| (cx - bx).pow(2) + (cy - by).pow(2) < reach * reach)
    {
        return;
    }
    for y in cy - r..=cy + r {
        for x in cx - r..=cx + r {
            if (x - cx).pow(2) + (y - cy).pow(2) <= r * r && world.get(x, y).is_dirt() {
                world.set(x, y, terrain);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On plain dirt, the two rivers of a family must leave the tank's field in
    /// one piece. A real map can still leave unreachable pockets; a pocket
    /// smaller than a small room is a nook, not a split.
    #[test]
    fn two_rivers_keep_the_flat_field_connected() {
        let (w, h) = (1024, 512);
        for seed in 0..6u64 {
            let mut world = World::new(w, h, Terrain::Rock);
            for y in ROCK_BORDER..h - ROCK_BORDER {
                for x in ROCK_BORDER..w - ROCK_BORDER {
                    world.set(x, y, Terrain::DirtLight);
                }
            }
            let mut rng = Pcg32::new(seed);
            let mut crossings = Vec::new();
            for id in 0..2 {
                crossings.extend(river(
                    &mut world,
                    &mut rng,
                    Terrain::WaterRiver,
                    (3, 6),
                    &[],
                    17,
                    id,
                ));
            }
            paint_bridges(&mut world, &crossings);
            let (_, mut sizes) = tank_regions(&world);
            sizes.sort_by(|a, b| b.cmp(a));
            let second = sizes.get(1).copied().unwrap_or(0);
            assert!(
                second <= POCKET,
                "seed {seed}: left a {second}-cell tank pocket"
            );
        }
    }

    #[test]
    fn a_river_stays_on_a_small_world() {
        for seed in 0..8u64 {
            let (w, h) = (300, 160);
            let mut world = World::new(w, h, Terrain::DirtLight);
            let mut rng = Pcg32::new(seed);
            river(
                &mut world,
                &mut rng,
                Terrain::WaterRiver,
                (3, 6),
                &[],
                17,
                0,
            );
            let water: Vec<usize> = (0..world.tiles().len())
                .filter(|&i| world.tiles()[i].is_water())
                .collect();
            assert!(!water.is_empty(), "seed {seed}: no water on the map");
            for i in water {
                let (x, y) = (i as i32 % w, i as i32 / w);
                assert!(
                    (ROCK_BORDER / 2..w - ROCK_BORDER / 2).contains(&x)
                        && (ROCK_BORDER / 2..h - ROCK_BORDER / 2).contains(&y),
                    "seed {seed}: water at {x},{y} is off the field"
                );
            }
        }
    }

    #[test]
    fn bridge_rect_covers_its_landing_pads() {
        let (w, h) = (80, 80);
        let mut world = World::new(w, h, Terrain::DirtLight);
        for y in 30..=40 {
            for x in 0..w {
                world.set(x, y, Terrain::WaterRiver);
            }
        }
        let crossing = Crossing {
            x: 40,
            y: 35,
            across: true,
            river: 0,
            along: 0,
            water: true,
        };
        let bridge = Bridge::new(&world, crossing).unwrap();
        let (_, _, y0, y1) = bridge.rect();
        let (p0, p1) = bridge.padded();
        assert!(y0 <= crossing.y + p0);
        assert!(y1 >= crossing.y + p1);
    }
}
