use super::{dirt, ROCK_BORDER};
use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// The original's world (`FUN_1000_376e`, in the decompiled `mapgen.c`):
/// one irregular dirt blob, rock everywhere else, with rock blobs bitten into
/// the edges. The DOS edge walks take their right and bottom limits from the
/// world size.
pub fn generate(w: i32, h: i32, rng: &mut Pcg32) -> World {
    let mut gen = WorldGen {
        world: World::new(w, h, Terrain::Rock),
        w,
        h,
        vel: [0; 3],
        pos: [0; 3],
    };
    gen.create_world(rng);
    gen.world
}

/// State 1 dithers the whole band; states 3 and 4 walk the four edges, painting
/// rock over them and dropping rock blobs into the dirt.
struct WorldGen {
    world: World,
    w: i32,
    h: i32,
    vel: [i32; 3],
    /// Left/top edge is `pos[1] >> 8`; right/bottom is `w - 1 - (pos[2] >> 8)`.
    pos: [i32; 3],
}

impl WorldGen {
    fn create_world(&mut self, rng: &mut Pcg32) {
        self.dither_band(rng);
        self.vel = [0; 3];
        self.pos = [0, 0x6000, 0x6000];
        self.carve_side_edges(rng);
        self.vel = [0; 3];
        self.pos = [0, 0x4000, 0x4000];
        self.carve_top_bottom_edges(rng);
        for y in 0..ROCK_BORDER {
            self.fill_row(y, 0, self.w / 2);
        }
        for y in self.h - ROCK_BORDER..self.h {
            self.fill_row(y, 0, self.w / 2);
        }
    }

    /// State 1: a random 6/8 dither over the whole band, rotated per row.
    fn dither_band(&mut self, rng: &mut Pcg32) {
        let len = (self.w - 2 * ROCK_BORDER) as usize;
        let dither: Vec<Terrain> = (0..len).map(|_| dirt(rng)).collect();
        let mut prev = -1;
        for y in ROCK_BORDER..=self.h - 1 - ROCK_BORDER {
            let mut off = rng.below(0x1ce) as usize;
            if off as i32 == prev {
                off += 3;
            }
            prev = off as i32;
            for j in 0..len {
                self.world
                    .set(ROCK_BORDER + j as i32, y, dither[(j + 2 * off) % len]);
            }
        }
    }

    /// The shared random walk. `i` is 1 for the left/top edge, 2 for the right/bottom.
    fn step_boundary(&mut self, i: usize, clamp_vel: bool, rng: &mut Pcg32) {
        self.vel[i] += rng.range(-300, 299);
        if rng.below(5) == 1 {
            let dir = if self.vel[i] < 0x101 { 1 } else { -1 };
            self.vel[i] += dir * rng.below(500) as i32;
        }
        if clamp_vel {
            self.vel[i] = self.vel[i].clamp(-0x500, 0x500);
        }
        self.pos[i] += self.vel[i];
        if self.pos[i] < 0x2a00 {
            if self.pos[i] < 0xaf0 {
                self.pos[i] = 0x2800;
            }
            self.vel[i] = 0x100;
        }
        if self.pos[i] > 0x5e00 {
            if self.pos[i] > 0x6000 {
                self.pos[i] = 0x6000;
            }
            self.vel[i] = -0x100;
        }
    }

    /// State 3: walk down the sides, painting rock at the left/right edges and
    /// biting the occasional rock blob into the dirt.
    fn carve_side_edges(&mut self, rng: &mut Pcg32) {
        for y in ROCK_BORDER..=self.h - 1 - ROCK_BORDER {
            if !(0x5a..=0x1a5).contains(&y) {
                self.vel[1] += 0x32;
                self.vel[2] += 0x32;
            }
            self.step_boundary(1, false, rng);
            self.step_boundary(2, false, rng);

            let r = rng.below(0x1e);
            if r == 1 {
                let d = rng.below(0x8c) as i32;
                let radius = blob_radius(rng, d);
                self.rock_blob(radius, y, (self.pos[1] >> 8) + d, rng);
            } else if r == 2 {
                let d = rng.below(0x8c) as i32;
                let radius = blob_radius(rng, d);
                self.rock_blob(radius, y, self.w - 1 - (self.pos[2] >> 8) - d, rng);
            }

            self.world.set(self.pos[1] >> 8, y, Terrain::Rock);
            self.world
                .set(self.w - 1 - (self.pos[2] >> 8), y, Terrain::Rock);
            let left = (self.pos[1] + 0x100) >> 9;
            self.fill_row(y, 0, left);
            let right = (self.pos[2] + 0x100) >> 9;
            self.fill_row(y, self.w / 2 - right, right);
        }
    }

    /// State 4: walk across the top/bottom edges the same way.
    fn carve_top_bottom_edges(&mut self, rng: &mut Pcg32) {
        for x in ROCK_BORDER..=self.w - 1 - ROCK_BORDER {
            self.step_boundary(1, true, rng);
            self.step_boundary(2, true, rng);

            let r = rng.below(0x23);
            if r == 1 {
                let d = rng.below(0x8c) as i32;
                let radius = blob_radius(rng, d);
                self.rock_blob(radius, self.pos[1] >> 8, x, rng);
            } else if r == 2 {
                let d = rng.below(0x8c) as i32;
                let k = rng.below(0x3c) as i32;
                let radius = blob_radius(rng, d);
                self.rock_blob(radius, self.h - 1 - (self.pos[2] >> 8) - k, x, rng);
            }

            for y in (self.pos[1] >> 8) - 5..=self.pos[1] >> 8 {
                self.world.set(x, y, Terrain::Rock);
            }
            for y in (self.h - 1 - (self.pos[2] >> 8)..=self.h + 4 - (self.pos[2] >> 8)).rev() {
                self.world.set(x, y, Terrain::Rock);
            }

            if x & 1 == 1 {
                let top = if self.vel[1] < -0x100 {
                    self.pos[1] >> 8
                } else {
                    (self.pos[1] >> 8) - 5
                };
                for y in ROCK_BORDER..=top {
                    self.world.set(x - 1, y, Terrain::Rock);
                    self.world.set(x, y, Terrain::Rock);
                }
                let bot = if self.vel[2] < -0x100 {
                    self.h - 1 - (self.pos[2] >> 8)
                } else {
                    self.h + 4 - (self.pos[2] >> 8)
                };
                for y in bot..=self.h - 1 - ROCK_BORDER {
                    self.world.set(x - 1, y, Terrain::Rock);
                    self.world.set(x, y, Terrain::Rock);
                }
            }
        }
    }

    /// `FUN_1000_3613`: a rock diamond that grows to `radius` then shrinks,
    /// drifting up to ±2 px per step.
    fn rock_blob(&mut self, radius: i32, mut cy: i32, mut cx: i32, rng: &mut Pcg32) {
        let (mut e, mut de): (i32, i32) = (1, 1);
        let (mut dy, mut dx) = (0, 0);
        loop {
            dy = (dy + rng.below(3) as i32 - 1).clamp(-2, 2);
            dx = (dx + rng.below(3) as i32 - 1).clamp(-2, 2);
            cy += dy;
            cx += dx;
            let half = (e + 1) >> 1;
            for k in -(e >> 1)..=half {
                let span = half - k.abs();
                for y in cy - span..=cy + span {
                    let x = cx + k;
                    if x > 0 && x < self.w - 1 && y > 0 && y < self.h - 1 {
                        self.world.set(x, y, Terrain::Rock);
                    }
                }
            }
            e += de;
            if radius <= e {
                de = -1;
            }
            if e <= 1 {
                break;
            }
        }
    }

    /// Fill whole bytes, i.e. both pixels of each pair (DOS writes `0x77`).
    fn fill_row(&mut self, y: i32, start: i32, count: i32) {
        for b in start..start + count {
            self.world.set(2 * b, y, Terrain::Rock);
            self.world.set(2 * b + 1, y, Terrain::Rock);
        }
    }
}

fn blob_radius(rng: &mut Pcg32, d: i32) -> i32 {
    rng.below((0x15 - d / 7) as u32) as i32 + 6
}
