import { packLayout, type Rect } from './pack.ts';

/// Overview: the whole world down-scaled into a 144x72 box, from the DOS
/// overview screen (`docs/dos/RE_FINDINGS.md`).
export const OVERVIEW_W = 144;
export const OVERVIEW_H = 72;

/// The original's viewport window (`docs/dos/RE_FINDINGS.md`): a 76x71 window
/// centred on the tank. Every pane shows this same window, so no player sees
/// more of the map than the DOS game did, and a larger pane only magnifies it.
export const VIEW_W = 76;
export const VIEW_H = 71;

/// The compact meter strip under a pane, in world tiles.
export const VIEW_METER = 6;

/// One player's classic DOS screen half (`docs/dos/RE_FINDINGS.md`): an 80x100
/// pane with its window at (2,2) and its E/S panel below.
export const DOS_W = 80;
export const DOS_H = 100;
/// The DOS screen draws its logical pixels on a 4x4 grid: the dither patterns
/// and the panel are that fine, so a classic pane keeps four pixels per DOS
/// pixel.
export const DOS_SCALE = 4;
export const DOS_X = 2;
export const DOS_Y = 2;

/// The empty frame between views, in CSS pixels. The classic screen is one
/// picture and keeps its halves touching.
export const PANE_GAP = 1;

export interface Viewport {
  /// Top-left of the pane's slot in the frame, in layout units, and its size.
  /// The slot carries the layout's gap around the view; a quarter turn swaps it
  /// to the turned pane's footprint.
  x: number;
  y: number;
  w: number;
  h: number;
  /// The world window this pane shows, in tiles. Every pane shows the same
  /// window, so no player sees more of the map than another.
  viewW: number;
  viewH: number;
  /// The window's top-left inside the pane's bitmap, in bitmap pixels.
  ox: number;
  oy: number;
  /// Layout units per bitmap pixel: the ratio the client magnifies by.
  pixel: number;
  /// Empty frame around this view, in layout units. Zero keeps the classic
  /// screen's halves touching.
  gap: number;
  tank: number;
  /// Quarter turns clockwise.
  rotate: number;
  /// This pane is the whole-world overview rather than a tank's window.
  overview?: boolean;
}

/// Per-player rotations for a face-to-face layout: the two players sit on
/// opposite sides and each pane is turned so its owner reads it upright.
export const FACE = {
  none: 0,
  stacked: 1,
  sides: 2,
  ends: 3,
  together: 4,
};

export interface Layout {
  viewports: Viewport[];
  /// The meters are the compact strip, or the classic DOS panel.
  compact: boolean;
  /// Size of the layout in layout units, gaps included.
  w: number;
  h: number;
  /// Denominator of the packed pane size ratio, so the client can keep whole
  /// pixels per tile. The fixed layouts are one.
  q: number;
}

interface Window {
  w: number;
  h: number;
}

/// The world window every pane shows: the DOS view scaled by `zoom`, capped to
/// the map so a zoomed-out pane shows no blank border.
function windowOf(zoom: number, worldW: number, worldH: number): Window {
  return {
    w: Math.min(Math.round(VIEW_W * zoom), worldW),
    h: Math.min(Math.round(VIEW_H * zoom), worldH),
  };
}

function evenHeight(extra: number): number {
  return DOS_H + extra + ((DOS_H + extra) & 1);
}

/// One classic pane, turned by `rotate` quarter turns, with `extra` rows for the
/// replay input strip.
function classicPane(tank: number, x: number, y: number, rotate: number, extra: number): Viewport {
  const turned = (rotate & 1) !== 0;
  // An even height keeps a quarter turn on the device grid: the canvas turns
  // about its centre, which would otherwise sit on a half pixel.
  const tall = evenHeight(extra);
  return {
    x,
    y,
    w: turned ? tall : DOS_W,
    h: turned ? DOS_W : tall,
    viewW: VIEW_W,
    viewH: VIEW_H,
    ox: DOS_X,
    oy: DOS_Y,
    pixel: 1,
    gap: 0,
    tank,
    rotate,
  };
}

function classic(viewports: Viewport[], w: number, h: number): Layout {
  return { viewports, compact: false, w, h, q: DOS_SCALE };
}

/// Two local tanks keep the faithful DOS layout; a face-to-face mode replaces it
/// when both players are local.
function twoPlayer(face: number, extra: number): Layout {
  const pane = (tank: number, x: number, y: number, rotate: number): Viewport =>
    classicPane(tank, x, y, rotate, extra);
  const tall = evenHeight(extra);
  if (face === FACE.stacked) {
    return classic([pane(0, 0, tall, 0), pane(1, 0, 0, 2)], DOS_W, 2 * tall);
  }
  if (face === FACE.ends) {
    return classic([pane(0, 0, 0, 1), pane(1, tall, 0, 3)], 2 * tall, DOS_W);
  }
  const turn = face === FACE.sides ? 2 : 0;
  return classic([pane(0, 0, 0, 0), pane(1, DOS_W, 0, turn)], 2 * DOS_W, tall);
}

/// One pane per tank, packed into the window box. In an online match the tanks
/// this client drives are the large panes and the rest are small; every pane
/// shows the same world window, so a larger pane only magnifies it.
function packed(
  local: boolean[],
  tanks: number,
  boxW: number,
  boxH: number,
  view: Window,
  overview: boolean,
  integer: boolean,
  extraMeter: number,
  gap: number,
): Layout {
  const mine: number[] = [];
  const others: number[] = [];
  for (let tank = 0; tank < tanks; tank++) {
    const isLocal = local.length === 0 || local[tank];
    (isLocal ? mine : others).push(tank);
  }
  const order = [...mine, ...others];
  const size = { w: OVERVIEW_W, h: OVERVIEW_H };
  const grid = packLayout(
    mine.length,
    others.length,
    boxW,
    boxH,
    view.w,
    view.h + VIEW_METER + extraMeter,
    integer,
    overview ? size : undefined,
  );
  const content: Rect[] = [...grid.panes, ...(grid.overview ? [grid.overview] : [])];
  const slots = spaced(content, gap);
  const viewports: Viewport[] = grid.panes.map((pane, i) => ({
    x: slots[i].x,
    y: slots[i].y,
    w: slots[i].w,
    h: slots[i].h,
    viewW: view.w,
    viewH: view.h,
    ox: 0,
    oy: 0,
    pixel: pane.w / view.w,
    gap,
    tank: order[i],
    rotate: 0,
  }));
  if (grid.overview) {
    const slot = slots[content.length - 1];
    viewports.push({
      x: slot.x,
      y: slot.y,
      w: slot.w,
      h: slot.h,
      viewW: OVERVIEW_W,
      viewH: OVERVIEW_H,
      ox: 0,
      oy: 0,
      pixel: grid.overview.w / OVERVIEW_W,
      gap,
      tank: 0,
      rotate: 0,
      overview: true,
    });
  }
  let w = 0;
  let h = 0;
  for (const slot of slots) {
    w = Math.max(w, slot.x + slot.w);
    h = Math.max(h, slot.y + slot.h);
  }
  return { viewports, compact: true, w, h, q: grid.q };
}

/// Open the gap between the packed columns and rows. Every pane keeps its
/// content size; each column and row moves over by two gaps, so neighbours show
/// one gap each and the outermost panes one gap from the frame edge.
function spaced(rects: Rect[], gap: number): Rect[] {
  const columns = [...new Set(rects.map((rect) => rect.x))].sort((a, b) => a - b);
  const rows = [...new Set(rects.map((rect) => rect.y))].sort((a, b) => a - b);
  const shift = (values: number[], value: number): number => values.indexOf(value) * 2 * gap;
  return rects.map((rect) => ({
    ...rect,
    x: rect.x + shift(columns, rect.x),
    y: rect.y + shift(rows, rect.y),
    w: rect.w + 2 * gap,
    h: rect.h + 2 * gap,
  }));
}

/// Two local tanks at the DOS zoom keep the classic screen, face to face or
/// side by side. Everything else is a packed pane grid, which carries the live
/// overview when it is on.
export function layout(
  tanks: number,
  winW: number,
  winH: number,
  face: number,
  local: boolean[],
  zoom: number,
  overview: boolean,
  integer: boolean,
  worldW: number,
  worldH: number,
  extraMeter = 0,
  gap = 0,
): Layout {
  const view = windowOf(zoom, worldW, worldH);
  const allLocal = local.length === 0 || local.every(Boolean);
  if (allLocal && tanks === 2 && zoom === 1) {
    const two = twoPlayer(face, extraMeter);
    return overview ? withOverview(two, gap) : two;
  }
  return packed(
    local,
    tanks,
    Math.floor(winW),
    Math.floor(winH),
    view,
    overview,
    integer,
    extraMeter,
    gap,
  );
}

/// Append the live whole-world overview to the right of the classic screen. It
/// keeps the same gap as a packed view, unlike the classic halves.
function withOverview(base: Layout, gap: number): Layout {
  const slotW = OVERVIEW_W + 2 * gap;
  const slotH = OVERVIEW_H + 2 * gap;
  const h = Math.max(base.h, slotH);
  return {
    viewports: [
      ...base.viewports,
      {
        x: base.w,
        y: Math.floor((h - slotH) / 2),
        w: slotW,
        h: slotH,
        viewW: OVERVIEW_W,
        viewH: OVERVIEW_H,
        ox: 0,
        oy: 0,
        pixel: 1,
        gap,
        tank: 0,
        rotate: 0,
        overview: true,
      },
    ],
    compact: base.compact,
    w: base.w + slotW,
    h,
    q: base.q,
  };
}

/// One pane for a replay, following `tank`, with its E/S meter.
export function replayLayout(tank: number, extraMeter = 0, gap = 0): Layout {
  const h = VIEW_H + VIEW_METER + extraMeter;
  return {
    viewports: [
      {
        x: 0,
        y: 0,
        w: VIEW_W + 2 * gap,
        h: h + 2 * gap,
        viewW: VIEW_W,
        viewH: VIEW_H,
        ox: 0,
        oy: 0,
        pixel: 1,
        gap,
        tank,
        rotate: 0,
      },
    ],
    compact: true,
    w: VIEW_W + 2 * gap,
    h: h + 2 * gap,
    q: 1,
  };
}

/// Where a view's canvas goes, in device pixels, inside a frame shown at
/// `shown` device pixels per layout unit: the view's slot inset by its gap.
/// With whole-number scaling a bitmap pixel is exactly `shown * pixel` device
/// pixels, so the canvas keeps whole pixels; otherwise it fills the slot.
export function viewPlacement(
  vp: Viewport,
  bitmap: [number, number],
  shown: number,
  whole: boolean,
): { left: number; top: number; width: number; height: number } {
  const gap = Math.round(vp.gap * shown);
  const x0 = Math.round(vp.x * shown) + gap;
  const y0 = Math.round(vp.y * shown) + gap;
  const x1 = Math.round((vp.x + vp.w) * shown) - gap;
  const y1 = Math.round((vp.y + vp.h) * shown) - gap;
  const turned = (vp.rotate & 1) !== 0;
  const fitWidth = Math.max(1, x1 - x0);
  const fitHeight = Math.max(1, y1 - y0);
  // The canvas keeps whole pixels by taking the largest multiple that fits its
  // slot, never by rounding up into the neighbour.
  const boxWidth = turned ? fitHeight : fitWidth;
  const boxHeight = turned ? fitWidth : fitHeight;
  const each = whole ? Math.max(1, Math.floor(Math.min(boxWidth / bitmap[0], boxHeight / bitmap[1]))) : 0;
  const width = each ? bitmap[0] * each : boxWidth;
  const height = each ? bitmap[1] * each : boxHeight;
  return {
    left: Math.round((x0 + x1 - width) / 2),
    top: Math.round((y0 + y1 - height) / 2),
    width,
    height,
  };
}

/// Bitmap pixels per view pixel. A tank view draws one per tile, and a view can
/// ask for `detail` more (a quarter of a DOS pixel for the classic screen's
/// dither, a third of a tile for the debug grid's labels); it is never more than
/// the view is shown at.
export function bitmapScale(vp: Viewport, compact: boolean, shown: number, detail = 1): number {
  if (vp.overview) return 1;
  if (!compact) return Math.max(1, Math.min(Math.max(DOS_SCALE, detail), Math.floor(shown)));
  return Math.min(Math.max(1, detail), vp.pixel * shown);
}

export function bitmapSize(vp: Viewport, compact: boolean, shown: number, detail = 1): [number, number] {
  const k = bitmapScale(vp, compact, shown, detail);
  const turned = (vp.rotate & 1) !== 0;
  return [
    Math.max(1, Math.round((((turned ? vp.h : vp.w) - 2 * vp.gap) / vp.pixel) * k)),
    Math.max(1, Math.round((((turned ? vp.w : vp.h) - 2 * vp.gap) / vp.pixel) * k)),
  ];
}
