import { VIEW_H, VIEW_W } from './layout.ts';

/// Cracks across a pane, for a tank killed by a hit. A crack pixel is one cell of
/// the original viewport's 76x71 grid, so the overlay keeps the same thickness at
/// every world zoom. Seeded so a tank's damage holds still frame to frame. Radial
/// cracks from one or more off-centre impacts, joined by a few web links.
const CRACK_SPOKES = 4;
const CRACK_EPICENTERS = 3;
const CRACK_LINKS = 2;

/// A cell on the pane grid and the tone of the strand that drew it.
export type CrackPixel = [number, number, number];

function mulberry32(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// How far a ray from `(ox, oy)` at angle `a` travels before it leaves the pane.
function rayEdge(ox: number, oy: number, a: number): number {
  const dx = Math.cos(a);
  const dy = Math.sin(a);
  let t = Infinity;
  if (dx > 1e-6) t = Math.min(t, (1 - ox) / dx);
  if (dx < -1e-6) t = Math.min(t, -ox / dx);
  if (dy > 1e-6) t = Math.min(t, (1 - oy) / dy);
  if (dy < -1e-6) t = Math.min(t, -oy / dy);
  return t;
}

function crackWeb(seed: number): number[][][] {
  const rand = mulberry32(seed ^ 0x9e3779b9);
  const web: number[][][] = [];
  const epicenters = 1 + Math.floor(rand() * CRACK_EPICENTERS);
  for (let e = 0; e < epicenters; e++) {
    const ox = 0.28 + rand() * 0.44;
    const oy = 0.28 + rand() * 0.44;
    const spokes = CRACK_SPOKES + Math.floor(rand() * 3);
    const dirs: [number, number, number][] = [];
    for (let i = 0; i < spokes; i++) {
      const a = (i / spokes) * Math.PI * 2 + (rand() - 0.5) * ((Math.PI * 2) / spokes) * 0.7;
      const dx = Math.cos(a);
      const dy = Math.sin(a);
      const t = rayEdge(ox, oy, a);
      const line: number[][] = [[ox, oy]];
      const kinks = Math.floor(rand() * 3);
      for (let k = 1; k <= kinks; k++) {
        const f = k / (kinks + 1);
        const off = (rand() * 2 - 1) * 0.05;
        line.push([ox + dx * t * f - dy * off, oy + dy * t * f + dx * off]);
      }
      line.push([ox + dx * t * 1.02, oy + dy * t * 1.02]);
      web.push(line);
      dirs.push([dx, dy, t]);
    }
    for (let n = 0; n < CRACK_LINKS; n++) {
      const i = Math.floor(rand() * spokes);
      const j = (i + 1) % spokes;
      const f = 0.35 + rand() * 0.5;
      const [dxi, dyi, ti] = dirs[i];
      const [dxj, dyj, tj] = dirs[j];
      web.push([
        [ox + dxi * ti * f, oy + dyi * ti * f],
        [ox + dxj * tj * f, oy + dyj * tj * f],
      ]);
    }
  }
  return web;
}

export function crackPixels(seed: number, w = VIEW_W, h = VIEW_H): CrackPixel[] {
  const pixels: CrackPixel[] = [];
  for (const line of crackWeb(seed)) {
    for (let i = 0; i + 1 < line.length; i++) {
      const x0 = line[i][0] * w;
      const y0 = line[i][1] * h;
      const x1 = line[i + 1][0] * w;
      const y1 = line[i + 1][1] * h;
      const steps = Math.max(Math.abs(Math.round(x1 - x0)), Math.abs(Math.round(y1 - y0)), 1);
      for (let s = 0; s <= steps; s++) {
        const x = Math.round(x0 + ((x1 - x0) * s) / steps);
        const y = Math.round(y0 + ((y1 - y0) * s) / steps);
        if (x >= 0 && x < w && y >= 0 && y < h) pixels.push([x, y, i]);
      }
    }
  }
  return pixels;
}

/// One crack cell's rectangle in pane content pixels, above the meter strip.
export function crackCellRect(
  x: number,
  y: number,
  viewW: number,
  viewH: number,
  pixel: number,
): [number, number, number, number] {
  const cw = (viewW * pixel) / VIEW_W;
  const ch = (viewH * pixel) / VIEW_H;
  return [x * cw, y * ch, (x + 1) * cw, (y + 1) * ch];
}
