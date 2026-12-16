import { SIM } from './wire.ts';

export type RGB = readonly [number, number, number];

export const BLACK: RGB = [0, 0, 0];
export const WHITE: RGB = [255, 255, 255];
export const DIRT_A: RGB = [186, 89, 4];
export const DIRT_B: RGB = [195, 121, 48];
export const ROCK_HL: RGB = [154, 154, 154];
export const YELLOW: RGB = [243, 235, 28];
export const CYAN: RGB = [40, 243, 243];
export const BLUE_HULL: RGB = [44, 44, 255];
export const BLUE: RGB = [0, 0, 182];
const BLUE_TRACK: RGB = BLUE;
const GREEN_HULL: RGB = [0, 255, 0];
const GREEN_TRACK: RGB = [0, 170, 0];
export const BULLET: RGB = [255, 52, 8];
export const TRAIL: RGB = [186, 0, 0];
const MAGENTA: RGB = [186, 0, 186];
/// Modern terrain: water pools. The CGA cyan, unused by the original's terrain.
export const WATER: RGB = [0, 170, 170];
/// Modern terrain: the darkest shade of lava, below the impact red.
export const DARK_RED: RGB = [110, 0, 0];
/// A planted or waiting mine: a dark, earthy red body with a darker centre
/// plate.
export const MINE: RGB = [130, 44, 24];
export const MINE_PIN: RGB = [70, 20, 12];
export const PANEL: RGB = [101, 101, 101];

/// The 16 palette entries the original draws in, the VGA/MCGA variant it picks
/// on a colour adapter (`docs/dos/RE_FINDINGS.md` → Palette). The low-energy
/// static noise and any raw 4bpp memory are read as indices into this.
export const PALETTE16: RGB[] = [
  BLACK,
  BLUE, // blue (0,0,182)
  GREEN_TRACK, // green (0,170,0)
  [0, 170, 170], // cyan
  TRAIL, // red
  MAGENTA, // magenta
  DIRT_B, // dirt light
  ROCK_HL, // light grey
  DIRT_A, // dirt dark
  BLUE_HULL, // blue hull / wall
  GREEN_HULL, // green hull / wall
  CYAN, // light cyan
  BULLET, // bullet
  PANEL, // rock grey
  YELLOW, // yellow
  WHITE, // white
];

/// One distinct hue per team, in the order solo players draw them: the DOS
/// blue and green first, then hues chosen to stay clear of the dirt browns,
/// the rock grey and the yellow barrel.
const HUES: RGB[] = [
  BLUE_HULL,
  GREEN_HULL,
  [255, 48, 48],
  [255, 120, 170],
  [48, 255, 255],
  [170, 255, 0],
  [158, 30, 30],
  [150, 80, 255],
  WHITE,
  [255, 140, 0],
  [255, 0, 255],
  [0, 220, 140],
  [120, 180, 255],
  [180, 220, 0],
  [255, 100, 160],
  [140, 120, 255],
];

const DARK = 0.62;

const TRACKS: RGB[] = HUES.map((h, i) =>
  i === 0 ? BLUE_TRACK : i === 1 ? GREEN_TRACK : darken(h, DARK),
);

/// The second hue a team's third and fourth tanks take.
const SECOND_HUES: number[] = [4, 5, 3, 7, 8, 8, 7, 8, 7, 2, 1, 0, 5, 4, 3, 2];

const WHITE_HUE = HUES.indexOf(WHITE);
const WHITE_FROM_SLOT = 4;

function darken(c: RGB, f: number): RGB {
  return [Math.round(c[0] * f), Math.round(c[1] * f), Math.round(c[2] * f)];
}

export const COLOR_COUNT = HUES.length;

/// A tank that keeps the team palette's own colour rather than a picked hue.
export const AUTO_COLOR = SIM.autoColor;

/// Tones a tank colour can take: the base hue, and its dark shade.
export const TONE_COUNT = 2;

/// The base hue of a palette colour, the part a colour picker chooses.
export function hueOf(color: number): number {
  return ((color % COLOR_COUNT) + COLOR_COUNT) % COLOR_COUNT;
}

function toneOf(color: number): number {
  return Math.floor(color / COLOR_COUNT) % TONE_COUNT;
}

function encodeColor(hue: number, tone: number): number {
  return hueOf(hue) + COLOR_COUNT * tone;
}

export const RAINBOW: RGB[] = [BULLET, YELLOW, GREEN_HULL, CYAN, BLUE_HULL, MAGENTA];

/// Hull and track for a palette colour: a hue, shaded by its tone.
export function colorHull(color: number): RGB {
  const hue = hueOf(color);
  return toneOf(color) ? darken(HUES[hue], DARK) : HUES[hue];
}

export function colorTrack(color: number): RGB {
  const hue = hueOf(color);
  return toneOf(color) ? darken(TRACKS[hue], DARK) : TRACKS[hue];
}

/// The colour of one tank footprint pixel: hull (0), track (1) or barrel (2).
export function partColor(hull: RGB, track: RGB, kind: number): RGB {
  if (kind === 2) return YELLOW;
  return kind === 1 ? track : hull;
}

function playerHue(team: number, slot: number): [number, number] {
  const hue = hueOf(team);
  if (slot >= WHITE_FROM_SLOT) return [WHITE_HUE, slot % TONE_COUNT];
  return [slot >= TONE_COUNT ? SECOND_HUES[hue] : hue, slot % TONE_COUNT];
}

/// The palette colour of one tank: `hue` if its owner picked one, else the team
/// palette's hue, either way shaded in the team palette's tone for `slot`.
function rosterColor(team: number, slot: number, hue?: number): number {
  const [base, tone] = playerHue(team, slot);
  return encodeColor(hue ?? base, tone);
}

/// The team palette's colour for every tank. `colors[i]` is a picked hue, or
/// `undefined` or out of range to keep the palette's own hue; `teamOf` is each
/// tank's team in slot order.
export function paletteColors(colors: (number | undefined)[], teamOf: number[]): number[] {
  const slots = new Map<number, number>();
  return teamOf.map((team, i) => {
    const slot = slots.get(team) ?? 0;
    slots.set(team, slot + 1);
    const hue = colors[i];
    return rosterColor(team, slot, hue !== undefined && hue < COLOR_COUNT ? hue : undefined);
  });
}

/// Hull and track for one tank: `slot`-th player of `team`.
export function teamHull(team: number, slot: number): RGB {
  return colorHull(rosterColor(team, slot));
}

export function teamTrack(team: number, slot: number): RGB {
  return colorTrack(rosterColor(team, slot));
}

/// The team's base colour: its walls, overview ring and label.
export function teamBase(team: number): RGB {
  return teamHull(team, 0);
}

export function hex(c: RGB): string {
  return '#' + c.map((v) => v.toString(16).padStart(2, '0')).join('');
}

export function playerHex(team: number, slot: number): string {
  return hex(teamHull(team, slot));
}

export function colorHex(color: number): string {
  return hex(colorHull(color));
}

export function teamHex(team: number): string {
  return playerHex(team, 0);
}
