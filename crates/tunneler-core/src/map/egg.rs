use crate::rng::Pcg32;
use crate::world::{Terrain, World};

/// The hidden word's placement stream, kept apart from the map and match RNG.
pub(super) const EGG_SEED: u64 = 0x6665_7a6a_6f5f_0001;

/// Hidden word: lowercase "fezjo", 3x5 per letter with one blank column between.
pub const EGG_W: i32 = 19;
pub const EGG_H: i32 = 5;
/// The word sits on a plaque of light dirt, edged in dark dirt, with one tile
/// nipped off each corner and a nib inside it.
const EGG_MARGIN: i32 = 2;
const EGG_BORDER: i32 = 1;
pub const EGG_OUTER: i32 = EGG_MARGIN + EGG_BORDER;
const EGG_LETTERS: [[&str; EGG_H as usize]; 5] = [
    [".##", "#..", "##.", "#..", "#.."],
    ["...", ".##", "###", "#..", ".##"],
    ["...", "###", ".#.", "#..", "###"],
    ["..#", "...", "..#", "..#", "##."],
    ["...", ".#.", "#.#", "#.#", ".#."],
];

pub fn egg_pixel(x: i32, y: i32) -> bool {
    if !(0..EGG_W).contains(&x) || !(0..EGG_H).contains(&y) {
        return false;
    }
    let col = x % 4;
    col < 3 && EGG_LETTERS[(x / 4) as usize][y as usize].as_bytes()[col as usize] == b'#'
}

/// How far a tile lies outside `0..n`; 0 for the tiles inside it.
fn outside(d: i32, n: i32) -> i32 {
    if d < 0 {
        -d
    } else if d >= n {
        d - n + 1
    } else {
        0
    }
}

/// The dirt the framed word writes at an offset from its top-left: the figure
/// (the letters, the border and its nib) against the plaque. `inverted` puts
/// light letters on a dark plaque; otherwise dark letters on a light one.
pub(super) fn egg_tile(x: i32, y: i32, inverted: bool) -> Terrain {
    let (ox, oy) = (outside(x, EGG_W), outside(y, EGG_H));
    let distance = ox.max(oy);
    let corner = ox == EGG_OUTER && oy == EGG_OUTER;
    let nib = ox == EGG_OUTER - 1 && oy == EGG_OUTER - 1;
    let figure = (distance == 0 && egg_pixel(x, y)) || nib || (distance > EGG_MARGIN && !corner);
    if figure == inverted {
        Terrain::DirtLight
    } else {
        Terrain::DirtDark
    }
}

/// The word sits in the middle third of the map, in its top or bottom sixth,
/// wherever the dirt leaves room for it and its light frame.
pub(super) fn place_egg(world: &World, rng: &mut Pcg32) -> Option<(i32, i32)> {
    let w = world.w;
    let (x0, x1) = (w / 3, 2 * w / 3 - EGG_W);
    if x1 < x0 {
        return None;
    }
    let top = rng.below(2) == 0;
    try_egg(world, rng, x0, x1, top).or_else(|| try_egg(world, rng, x0, x1, !top))
}

/// Draws one of the spots the framed word fits in, so it moves with the seed
/// rather than always filling the same corner of its sixth.
fn try_egg(world: &World, rng: &mut Pcg32, x0: i32, x1: i32, top: bool) -> Option<(i32, i32)> {
    let (y0, y1) = if top {
        (0, world.h / 6 - EGG_H)
    } else {
        (5 * world.h / 6, world.h - EGG_H)
    };
    let mut chosen = None;
    let mut seen = 0u32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let fits = (-EGG_OUTER..EGG_H + EGG_OUTER).all(|dy| {
                (-EGG_OUTER..EGG_W + EGG_OUTER).all(|dx| world.get(x + dx, y + dy).is_dirt())
            });
            if fits {
                seen += 1;
                if rng.below(seen) == 0 {
                    chosen = Some((x, y));
                }
            }
        }
    }
    chosen
}

pub(super) fn write_egg(world: &mut World, (x0, y0): (i32, i32), inverted: bool) {
    for y in -EGG_OUTER..EGG_H + EGG_OUTER {
        for x in -EGG_OUTER..EGG_W + EGG_OUTER {
            world.set(x0 + x, y0 + y, egg_tile(x, y, inverted));
        }
    }
}
