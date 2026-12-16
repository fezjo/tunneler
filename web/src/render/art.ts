import { crackPixels, type CrackPixel } from '../cracks';
import { liquidColor } from '../liquid';
import { clamp } from '../math';
import { BLACK, BLUE, BULLET, COLOR_COUNT, colorHull, colorTrack, CYAN, DIRT_A, DIRT_B, hex, partColor, RAINBOW, RGB, ROCK_HL, teamBase, teamHull, teamTrack, WHITE, YELLOW } from '../palette';
import { BASE_CODE, BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP, TANK_ENERGY, TANK_SHIELD, TANK_STRIDE, TANK_TEAM, SIM, TERRAIN } from '../wire';
import { VIEW_H, VIEW_W } from '../layout';
import { DIR_DX, DIR_DY } from '../vision';


export const PANEL_X = 6;
export const PANEL_Y = 74;
export const PANEL_W = 68;
export const PANEL_H = 25;
export const BAR_X = 16;
export const BAR_W = 44;
export const BAR_H = 4;
export const BAR_RECESS_X = BAR_X - 4;
export const BAR_RECESS_W = BAR_W + 8;
export const BAR_RECESS_UP = 2;
export const BAR_RECESS_H = BAR_H + 4;
export const GLYPH_X = 4;
const GLYPH_E = ['######', '#.....', '######', '#.....', '######'];
const GLYPH_S = ['######', '#.....', '######', '.....#', '######'];
const INPUT_GLYPH_H = 5;
export const INPUT_STEP = 6;
export const INPUT_METER = INPUT_GLYPH_H;
export const INPUT_GLYPHS = [
  { bit: BTN_UP, rows: ['..#..', '.###.', '#####', '..#..', '..#..'] },
  { bit: BTN_DOWN, rows: ['..#..', '..#..', '#####', '.###.', '..#..'] },
  { bit: BTN_LEFT, rows: ['..#..', '.#...', '#####', '.#...', '..#..'] },
  { bit: BTN_RIGHT, rows: ['..#..', '...#.', '#####', '...#.', '..#..'] },
  { bit: BTN_FIRE, rows: ['#####', '#....', '####.', '#....', '#....'] },
];
export const INPUT_WIDTH = INPUT_GLYPHS.length * INPUT_STEP - 1;
export const METERS = [
  { y: 5, color: YELLOW, glyph: GLYPH_E },
  { y: 16, color: CYAN, glyph: GLYPH_S },
];

export interface GameView {
  world_w(): number;
  world_h(): number;
  terrain(): Uint8Array;
  terrain_region(x: number, y: number, w: number, h: number): Uint8Array;
  stains(): Uint8Array;
  stains_region(x: number, y: number, w: number, h: number): Uint8Array;
  tank_data(): Int32Array;
  bot_mask(): number;
  inputs(): Uint8Array;
  bullet_data(): Int32Array;
  particle_data(): Int32Array;
  mine_data(): Int32Array;
  reveal_mines(slot: number): boolean;
  pickup_data(): Int32Array;
  base_centers(): Int32Array;
  energy_max(): number;
  shield_max(): number;
  static_flags(): Uint8Array;
  homebase_flags(): Uint8Array;
  rainbow_flags(): Uint8Array;
  tick(): number;
  config_bytes(): Uint8Array;
}

/// Edge length of a pickup mine, and of a planted one before it shrinks.
export const MINE_SIZE = SIM.mineSize;

export const BASE_HALF = SIM.baseHalf;

/// Debug grid: world tiles between lines, how strongly a line tints the terrain
/// under it, and how many bitmap pixels a font cell gets: three, so a label is a
/// third of a tile across.
export const GRID_STEP = 10;
export const GRID_DETAIL = 3;
export const GRID_COLOR = CYAN;
export const GRID_ALPHA = 0.4;

/// A 3x5 font for the debug grid's coordinate labels.
const LETTERS: Record<string, string[]> = {
  A: ['###', '#.#', '###', '#.#', '#.#'],
  B: ['##.', '#.#', '##.', '#.#', '##.'],
  C: ['###', '#..', '#..', '#..', '###'],
  D: ['##.', '#.#', '#.#', '#.#', '##.'],
  E: ['###', '#..', '###', '#..', '###'],
  F: ['###', '#..', '##.', '#..', '#..'],
  G: ['###', '#..', '#.#', '#.#', '###'],
  H: ['#.#', '#.#', '###', '#.#', '#.#'],
  I: ['###', '.#.', '.#.', '.#.', '###'],
  J: ['..#', '..#', '..#', '#.#', '.#.'],
  K: ['#.#', '#.#', '##.', '#.#', '#.#'],
  L: ['#..', '#..', '#..', '#..', '###'],
  M: ['#.#', '###', '###', '#.#', '#.#'],
  N: ['#.#', '###', '#.#', '#.#', '#.#'],
  O: ['###', '#.#', '#.#', '#.#', '###'],
  P: ['###', '#.#', '###', '#..', '#..'],
  Q: ['###', '#.#', '#.#', '###', '..#'],
  R: ['###', '#.#', '###', '##.', '#.#'],
  S: ['###', '#..', '###', '..#', '###'],
  T: ['###', '.#.', '.#.', '.#.', '.#.'],
  U: ['#.#', '#.#', '#.#', '#.#', '###'],
  V: ['#.#', '#.#', '#.#', '#.#', '.#.'],
  W: ['#.#', '#.#', '###', '###', '#.#'],
  X: ['#.#', '#.#', '.#.', '#.#', '#.#'],
  Y: ['#.#', '#.#', '.#.', '.#.', '.#.'],
  Z: ['###', '..#', '.#.', '#..', '###'],
  '-': ['...', '...', '###', '...', '...'],
  '.': ['...', '...', '...', '...', '.#.'],
  '_': ['...', '...', '...', '...', '###'],
};

const DIGITS = [
  ['###', '#.#', '#.#', '#.#', '###'],
  ['.#.', '##.', '.#.', '.#.', '###'],
  ['###', '..#', '###', '#..', '###'],
  ['###', '..#', '###', '..#', '###'],
  ['#.#', '#.#', '###', '..#', '..#'],
  ['###', '#..', '###', '..#', '###'],
  ['###', '#..', '###', '#.#', '###'],
  ['###', '..#', '..#', '..#', '..#'],
  ['###', '#.#', '###', '#.#', '###'],
  ['###', '#.#', '###', '..#', '###'],
];

const GLYPH_W = 4;
export const GLYPH_H = 5;

export function glyphRows(ch: string): string[] | null {
  if (ch >= '0' && ch <= '9') return DIGITS[Number(ch)];
  return LETTERS[ch] ?? null;
}

export function textWidth(text: string): number {
  return text.length * GLYPH_W - 1;
}

export function eachGlyph(
  text: string,
  cell: number,
  plot: (x: number, y: number, w: number, h: number) => void,
): void {
  for (let i = 0; i < text.length; i++) {
    const rows = glyphRows(text[i]);
    if (rows === null) continue;
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        if (rows[r][c] === '#') plot((i * GLYPH_W + c) * cell, r * cell, cell, cell);
      }
    }
  }
}

/// The rainbow entry for one track pixel: the phase runs along the facing, so
/// the bands stay on the track on every heading, and the tick makes them crawl.
/// A diagonal step covers two rows and columns, so halve its projection to keep
/// one band per track pixel. JS `%` keeps the sign, so wrap it.
export function rainbowTrack(tick: number, dir: number, x: number, y: number): RGB {
  const d = dir & 7;
  const along = x * DIR_DX[d] + y * DIR_DY[d];
  const phase = Math.floor(tick / 8 + along / (d & 1 ? 2 : 1));
  return RAINBOW[((phase % RAINBOW.length) + RAINBOW.length) % RAINBOW.length];
}

export const DOTS = [
  [false, false, false, true],
  [false, true, false, false],
  [false, false, false, true],
  [false, true, false, false],
];
export const CHECKS = [
  [true, false, true, false],
  [false, true, false, true],
  [true, false, true, false],
  [false, true, false, true],
];

/// The unseen area is a dim veil rather than pure black, so a dug tunnel still
/// reads as a tunnel. A fixed checkerboard, anchored to the world, so it slides
/// with the map as the tank moves instead of flickering on its own.
const VEIL_DIM = blend(BLACK, BLUE, 0.22);
const VEIL_LIT = blend(BLACK, BLUE, 0.44);
/// How much the veil dims the still-visible terrain outside the cone in
/// "players only" mode.
export const VEIL_ALPHA = 0.5;

function veil(wx: number, wy: number): RGB {
  return CHECKS[wy & 3][wx & 3] ? VEIL_LIT : VEIL_DIM;
}

export const VEIL_PACKED = Array.from({ length: 16 }, (_, i) => pack(veil(i & 3, i >> 2)));

/// The low-energy static is not uniform noise: the original blits raw bytes
/// from low memory (`FUN_1000_0404`), which is dominated by the program's own
/// machine code (`docs/dos/DC_FINDINGS.md` → Low-energy static). That is near
/// uniform per 4bpp nibble but with black about three times as common, which
/// dims the pane to the original's level. One entry per nibble, in 1/1000.
const NOISE_WEIGHTS = [174, 59, 51, 53, 56, 60, 70, 67, 77, 36, 36, 58, 38, 32, 68, 65];
/// Every dead tank's pane is veiled with this much noise, so the player can
/// still watch the round through it.
export const DEAD_STATIC_ALPHA = 0.5;

/// Spread one weight per LUT entry over 256 bytes, in 1/1000.
function weightLut(weights: number[]): Uint8Array {
  const lut = new Uint8Array(256);
  const total = weights.reduce((a, b) => a + b, 0);
  let acc = 0;
  let i = 0;
  for (let c = 0; c < weights.length; c++) {
    acc += weights[c];
    const end = Math.round((acc / total) * 256);
    lut.fill(c, i, end);
    i = end;
  }
  return lut;
}

export const NOISE_LUT = weightLut(NOISE_WEIGHTS);

const crackCache = new Map<string, CrackPixel[]>();

export function cracksFor(seed: number): CrackPixel[] {
  return cracksForSize(seed, VIEW_W, VIEW_H);
}

export function cracksForSize(seed: number, w: number, h: number): CrackPixel[] {
  const key = `${seed}:${w}x${h}`;
  let pixels = crackCache.get(key);
  if (pixels === undefined) {
    pixels = crackPixels(seed, w, h);
    crackCache.set(key, pixels);
  }
  return pixels;
}

export function pack(c: RGB): number {
  return 0xff000000 | (c[2] << 16) | (c[1] << 8) | c[0];
}

export function fillBlock(
  u32: Uint32Array,
  pw: number,
  ph: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
  v: number,
  alpha = 1,
): void {
  const ax = clamp(Math.round(x0), 0, pw);
  const bx = clamp(Math.round(x1), 0, pw);
  const ay = clamp(Math.round(y0), 0, ph);
  const by = clamp(Math.round(y1), 0, ph);
  for (let y = ay; y < by; y++) {
    const row = y * pw;
    if (alpha >= 1) u32.fill(v, row + ax, row + bx);
    else for (let x = ax; x < bx; x++) u32[row + x] = blendPacked(u32[row + x], v, alpha);
  }
}

export function blendPacked(a: number, b: number, t: number): number {
  const r = Math.round((a & 0xff) + ((b & 0xff) - (a & 0xff)) * t);
  const g = Math.round(((a >>> 8) & 0xff) + (((b >>> 8) & 0xff) - ((a >>> 8) & 0xff)) * t);
  const bl = Math.round(((a >>> 16) & 0xff) + (((b >>> 16) & 0xff) - ((a >>> 16) & 0xff)) * t);
  return 0xff000000 | r | (g << 8) | (bl << 16);
}

/// Tile a 4x4 mask over `lw`x`lh` cells of `scale`x`scale` pixels each. The DOS
/// screen draws its 160x100 logical pixels on a 4x4 grid, and the mask is that
/// grid, so a logical pixel shows the whole mask once.
export function fillTiled(
  u32: Uint32Array,
  pw: number,
  scale: number,
  lx: number,
  ly: number,
  lw: number,
  lh: number,
  mask: boolean[][],
  fg: number,
  bg: number,
): void {
  const rows = mask.length;
  const columns = mask[0].length;
  for (let cy = 0; cy < lh; cy++) {
    for (let cx = 0; cx < lw; cx++) {
      const ox = (lx + cx) * scale;
      const oy = (ly + cy) * scale;
      for (let dy = 0; dy < scale; dy++) {
        const row = (oy + dy) * pw + ox;
        const my = Math.min(rows - 1, Math.floor((dy * rows) / scale));
        for (let dx = 0; dx < scale; dx++) {
          const mx = Math.min(columns - 1, Math.floor((dx * columns) / scale));
          u32[row + dx] = mask[my][mx] ? fg : bg;
        }
      }
    }
  }
}

/// The codes that fill the renderer's terrain table: every base wall plus nothing.
const TERRAIN_CODES = BASE_CODE + COLOR_COUNT;

function terrainColor(code: number, teams: RGB[]): RGB {
  switch (code) {
    case TERRAIN.dirtLight:
      return DIRT_B;
    case TERRAIN.dirtDark:
      return DIRT_A;
    case TERRAIN.rock:
    case TERRAIN.border:
      return ROCK_HL;
    default:
      return code >= BASE_CODE ? teams[code - BASE_CODE] ?? BLACK : BLACK;
  }
}

/// The colour of each team's walls: the chosen colour of its first
/// tank in slot order, or the default team hue when the lobby sent no colours.
export function teamColors(colors: number[], tanks: Int32Array): RGB[] {
  const count = tanks.length / TANK_STRIDE;
  let teams = 1;
  for (let i = 0; i < count; i++) teams = Math.max(teams, tanks[i * TANK_STRIDE + TANK_TEAM] + 1);
  const map = Array.from({ length: teams }, (_, team) => teamBase(team));
  const taken = new Set<number>();
  for (let i = 0; i < count; i++) {
    const team = tanks[i * TANK_STRIDE + TANK_TEAM];
    if (taken.has(team)) continue;
    taken.add(team);
    if (colors[i] !== undefined) map[team] = colorHull(colors[i]);
  }
  return map;
}

export const STAIN_OFF = 0;
const STAIN_SINGLE = 1;
const STAIN_TEAM = 2;
export const NO_STAIN = 255;
const STAIN_LIGHT = 0.4;
const STAIN_ALPHA = 0.5;

/// The colour each stain slot draws in: one colour, its team's, or its own.
export function stainOwners(mode: number, colors: number[], tanks: Int32Array, teams: RGB[]): RGB[] {
  const count = tanks.length / TANK_STRIDE;
  return Array.from({ length: count }, (_, i) => {
    if (mode === STAIN_SINGLE) return BULLET;
    if (mode === STAIN_TEAM) return teams[tanks[i * TANK_STRIDE + TANK_TEAM]] ?? BLACK;
    const color = colors[i];
    return color !== undefined ? colorHull(color) : teams[tanks[i * TANK_STRIDE + TANK_TEAM]] ?? BLACK;
  });
}

function blend(a: RGB, b: RGB, t: number): RGB {
  return [
    Math.round(a[0] + (b[0] - a[0]) * t),
    Math.round(a[1] + (b[1] - a[1]) * t),
    Math.round(a[2] + (b[2] - a[2]) * t),
  ];
}

/// A fragment stain is the owner's colour laid lightly over whatever terrain
/// lies under it.
export function stained(base: RGB, stain: number, owners: RGB[]): RGB {
  if (stain === NO_STAIN) return base;
  const owner = owners[stain] ?? BLACK;
  return blend(base, blend(owner, WHITE, STAIN_LIGHT), STAIN_ALPHA);
}

export function shaded(
  code: number,
  stain: number,
  teams: RGB[],
  owners: RGB[],
  wx: number,
  wy: number,
): RGB {
  const base = liquidColor(code, wx, wy) ?? terrainColor(code, teams);
  return stained(base, stain, owners);
}

/// Every terrain colour, packed, one column per stain owner; the last column is
/// no stain. Stains and liquids would otherwise blend and allocate per tile,
/// which is the hottest loop on a zoomed-out screen.
export function terrainTable(teams: RGB[], owners: RGB[]): Uint32Array {
  const columns = owners.length + 1;
  const table = new Uint32Array(TERRAIN_CODES * columns);
  for (let code = 0; code < TERRAIN_CODES; code++) {
    const base = terrainColor(code, teams);
    for (let stain = 0; stain < columns; stain++) {
      table[code * columns + stain] = pack(
        stained(base, stain < owners.length ? stain : NO_STAIN, owners),
      );
    }
  }
  return table;
}

export function tankColor(team: number, slot: number, kind: number): RGB {
  return partColor(teamHull(team, slot), teamTrack(team, slot), kind);
}

/// A tank's part in a player-chosen colour: barrel yellow, hull and track from
/// the chosen palette entry.
export function customTankColor(color: number, kind: number): RGB {
  return partColor(colorHull(color), colorTrack(color), kind);
}

export function footprintBounds(fp: Int32Array): { minX: number; minY: number; maxX: number; maxY: number } {
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (let i = 0; i + 2 < fp.length; i += 3) {
    minX = Math.min(minX, fp[i]);
    minY = Math.min(minY, fp[i + 1]);
    maxX = Math.max(maxX, fp[i]);
    maxY = Math.max(maxY, fp[i + 1]);
  }
  return { minX, minY, maxX, maxY };
}

/// Paint a footprint onto a 2D context, one square per tank pixel, at `origin`.
export function drawFootprint(
  ctx: CanvasRenderingContext2D,
  fp: Int32Array,
  originX: number,
  originY: number,
  scale: number,
  colorOf: (kind: number, x: number, y: number) => RGB,
): void {
  for (let i = 0; i + 2 < fp.length; i += 3) {
    ctx.fillStyle = hex(colorOf(fp[i + 2], fp[i], fp[i + 1]));
    ctx.fillRect(originX + fp[i] * scale, originY + fp[i + 1] * scale, scale, scale);
  }
}

/// One tank, facing up, drawn in a palette colour on a fresh canvas, as a data
/// URL; the setup screens use it as a colour choice.
export function tankSprite(color: number, footprint: Int32Array, scale: number): string {
  const { minX, minY, maxX, maxY } = footprintBounds(footprint);
  const canvas = document.createElement('canvas');
  canvas.width = (maxX - minX + 1) * scale;
  canvas.height = (maxY - minY + 1) * scale;
  const ctx = canvas.getContext('2d')!;
  drawFootprint(ctx, footprint, -minX * scale, -minY * scale, scale, (kind) => customTankColor(color, kind));
  return canvas.toDataURL();
}

/// One tank drawn on a square canvas centred on its barrel base, so every
/// facing shares one scale and one anchor.
export function centeredTankSprite(color: number, footprint: Int32Array, scale: number): string {
  const { minX, minY, maxX, maxY } = footprintBounds(footprint);
  const side = (Math.max(-minX, maxX, -minY, maxY) * 2 + 1) * scale;
  const canvas = document.createElement('canvas');
  canvas.width = side;
  canvas.height = side;
  const ctx = canvas.getContext('2d')!;
  drawFootprint(ctx, footprint, (side - scale) / 2, (side - scale) / 2, scale, (kind) => customTankColor(color, kind));
  return canvas.toDataURL();
}

export function meterFraction(tanks: Int32Array, base: number, meter: number, energyMax: number, shieldMax: number): number {
  return meter === 0 ? tanks[base + TANK_ENERGY] / energyMax : tanks[base + TANK_SHIELD] / shieldMax;
}


