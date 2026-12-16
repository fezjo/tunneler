import { BLUE, BULLET, DARK_RED, WATER, YELLOW, type RGB } from './palette';
import { TERRAIN } from './wire.ts';

export const WATER_PUDDLE = TERRAIN.waterPuddle;
export const WATER_LAKE = TERRAIN.waterLake;
export const WATER_RIVER = TERRAIN.waterRiver;
export const LAVA_PUDDLE = TERRAIN.lavaPuddle;
export const LAVA_LAKE = TERRAIN.lavaLake;
export const LAVA_RIVER = TERRAIN.lavaRiver;

/// A liquid texture: the colour of one world pixel.
export type Pattern = (x: number, y: number) => RGB;

/// 4x4 ordered dither thresholds (Bayer), 0..1.
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5].map((v) => v / 16);

function bayer(x: number, y: number): number {
  return BAYER[(y & 3) * 4 + (x & 3)];
}

/// A value in [0, 1) from a world pixel: the seed of every liquid texture.
/// Deterministic, so a texture never shifts between frames.
export function hash(x: number, y: number): number {
  let h = Math.imul(x | 0, 374761393) ^ Math.imul(y | 0, 668265263);
  h = Math.imul(h ^ (h >>> 13), 1274126177);
  return ((h ^ (h >>> 16)) >>> 0) / 4294967296;
}

/// Smooth value noise: a hash on each `size` px grid node, faded between. No
/// period, so a river winding across the map never shows a repeat.
export function value(x: number, y: number, size: number): number {
  const gx = Math.floor(x / size);
  const gy = Math.floor(y / size);
  const fx = x / size - gx;
  const fy = y / size - gy;
  const ux = fx * fx * (3 - 2 * fx);
  const uy = fy * fy * (3 - 2 * fy);
  const a = hash(gx, gy);
  const b = hash(gx + 1, gy);
  const c = hash(gx, gy + 1);
  const d = hash(gx + 1, gy + 1);
  return (a + (b - a) * ux) * (1 - uy) + (c + (d - c) * ux) * uy;
}

/// Water speckled like the dirt: fine random grains over a coarse density.
export const waterSpeckle: Pattern = (x, y) =>
  hash(x, y) < 0.12 + 0.55 * value(x, y, 4) ? WATER : BLUE;

/// Water blotched between its two blues. A larger `size` pools the blotches.
export function waterBlotch(size: number): Pattern {
  return (x, y) => (bayer(x, y) < value(x, y, size) ? WATER : BLUE);
}

/// Water as bands broken up by blotches, for a flowing river.
export const waterFlow: Pattern = (x, y) => {
  const wave = (Math.sin(y + value(x, y, 3) * 2.5) + 1) / 2;
  return bayer(x, y) < wave * 0.5 + value(x, y, 12) * 0.5 ? WATER : BLUE;
};

/// Lava, yellow only in the hottest cores.
export function lavaCore(size: number): Pattern {
  return (x, y) => {
    const heat = value(x, y, size);
    const random = hash(x, y);
    if (random < heat * heat * heat * 0.3) return YELLOW;
    return random < heat * heat * 0.8 ? BULLET : DARK_RED;
  };
}

/// Lava, bright veins running along the ridges of the noise.
export function lavaVeins(size: number): Pattern {
  return (x, y) => {
    const ridge = 1 - Math.abs(2 * value(x, y, size) - 1);
    if (ridge > 0.8 && bayer(x, y) < (ridge - 0.8) * 3) return YELLOW;
    return bayer(x, y) < ridge * 0.4 ? BULLET : DARK_RED;
  };
}

/// Lava, a molten flow of bands streaked with hot grains.
export function lavaMolten(period: number, size: number, amp: number): Pattern {
  return (x, y) => {
    const flow = (Math.sin(y * period + value(x, y, size) * amp) + 1) / 2;
    const random = hash(x, y);
    if (random < flow * flow * flow * 0.35) return YELLOW;
    return random < flow * flow * 0.8 ? BULLET : DARK_RED;
  };
}

/// How coarse a lake's blotches are drawn.
const LAKE_BLOTCH = 10;

const PATTERNS: Record<number, Pattern> = {
  [WATER_PUDDLE]: waterSpeckle,
  [WATER_LAKE]: waterBlotch(LAKE_BLOTCH),
  [WATER_RIVER]: waterFlow,
  [LAVA_PUDDLE]: lavaCore(3),
  [LAVA_LAKE]: lavaVeins(6),
  [LAVA_RIVER]: lavaMolten(3.2, 3, 3),
};

/// The texture of a liquid shape at a world pixel, or null for other terrain.
export function liquidColor(code: number, x: number, y: number): RGB | null {
  const pattern = PATTERNS[code];
  return pattern === undefined ? null : pattern(x, y);
}
