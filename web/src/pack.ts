/// A pane rectangle in layout units, one unit per small-pane pixel. Large panes
/// come first.
export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Pane extends Rect {
  big: boolean;
}

interface Packed {
  /// Total size of the packed panes, in layout units.
  w: number;
  h: number;
  /// Denominator of the pane size ratio, so a client can keep whole pixels.
  q: number;
  panes: Pane[];
  overview?: Rect;
}

/// A large pane is RATIO_MIN to RATIO_MAX times a small one on each side.
const RATIO_MIN = 2;
const RATIO_MAX = 3;
/// Largest numerator of a size ratio the search tries.
const RATIO_MAX_NUM = 8;

function gcd(a: number, b: number): number {
  return b === 0 ? a : gcd(b, a % b);
}

/// The grid cell each pane sits in: the large ones first, then the small.
interface Arrangement {
  cols: number;
  rows: number;
  cells: { col: number; row: number }[];
}

function block(big: number, small: number, p: number, q: number, bcols: number, scols: number, side: boolean): Arrangement {
  const brows = Math.ceil(big / bcols);
  const srows = Math.ceil(small / scols);
  const bcolsUsed = big > 0 ? bcols : 0;
  const browsUsed = big > 0 ? brows : 0;
  const scolsUsed = small > 0 ? scols : 0;
  const cells: { col: number; row: number }[] = [];
  for (let i = 0; i < big; i++) cells.push({ col: p * (i % bcols), row: p * Math.floor(i / bcols) });
  for (let i = 0; i < small; i++) {
    const col = q * (i % scols);
    const row = q * Math.floor(i / scols);
    cells.push(side ? { col: bcolsUsed * p + col, row } : { col, row: browsUsed * p + row });
  }
  return {
    cols: side ? bcolsUsed * p + scolsUsed * q : Math.max(bcolsUsed * p, scolsUsed * q),
    rows: side ? Math.max(browsUsed * p, srows * q) : browsUsed * p + srows * q,
    cells,
  };
}

/// Drop the panes into the first free cell of a `cols`-wide grid, large first
/// or small first.
function drop(big: number, small: number, p: number, q: number, cols: number, bigFirst: boolean): Arrangement {
  const taken: boolean[][] = [];
  const bigCells: { col: number; row: number }[] = [];
  const smallCells: { col: number; row: number }[] = [];
  const place = (size: number, into: { col: number; row: number }[]): void => {
    for (let r = 0; ; r++) {
      for (let c = 0; ; c++) {
        if (c + size > cols) break;
        let free = true;
        for (let dy = 0; dy < size && free; dy++) {
          const row = taken[r + dy];
          if (row) for (let dx = 0; dx < size; dx++) if (row[c + dx]) free = false;
        }
        if (free) {
          for (let dy = 0; dy < size; dy++) {
            const row = (taken[r + dy] ??= new Array(cols).fill(false));
            for (let dx = 0; dx < size; dx++) row[c + dx] = true;
          }
          into.push({ col: c, row: r });
          return;
        }
      }
    }
  };
  if (bigFirst) {
    for (let i = 0; i < big; i++) place(p, bigCells);
    for (let i = 0; i < small; i++) place(q, smallCells);
  } else {
    for (let i = 0; i < small; i++) place(q, smallCells);
    for (let i = 0; i < big; i++) place(p, bigCells);
  }
  return { cols, rows: taken.length, cells: [...bigCells, ...smallCells] };
}

interface Grid extends Arrangement {
  /// Layout units per grid unit at this arrangement.
  fit: number;
}

function fits(wide: number, tall: number, a: Arrangement, width: number, height: number): number {
  return Math.min(width / (a.cols * wide), height / (a.rows * tall));
}

/// Best arrangement of `big` p×p and `small` q×q panes in the box, by scale.
function arrangement(big: number, small: number, p: number, q: number, width: number, height: number, wide: number, tall: number): Grid {
  const candidates: Arrangement[] = [];
  for (let bcols = 1; bcols <= Math.max(1, big); bcols++) {
    for (let scols = 1; scols <= Math.max(1, small); scols++) {
      candidates.push(block(big, small, p, q, bcols, scols, true));
      candidates.push(block(big, small, p, q, bcols, scols, false));
    }
  }
  const maxCols = Math.min(64, p * p * big + q * q * small);
  for (let cols = p; cols <= maxCols; cols++) {
    candidates.push(drop(big, small, p, q, cols, true));
    candidates.push(drop(big, small, p, q, cols, false));
  }
  return candidates
    .map((a) => ({ ...a, fit: fits(wide, tall, a, width, height) }))
    .reduce((best, a) => (a.fit > best.fit ? a : best));
}

let cachedKey = '';
let cached: Packed | null = null;

/// Ratio numerators and denominators to try, p:q within RATIO_MIN to RATIO_MAX.
/// An even grid makes every pane the same size.
function sizes(small: number): { p: number; q: number }[] {
  if (small === 0) return [{ p: 1, q: 1 }];
  const out: { p: number; q: number }[] = [];
  for (let p = RATIO_MIN; p <= RATIO_MAX_NUM; p++) {
    for (let q = 1; q <= Math.floor(p / RATIO_MIN); q++) {
      if (gcd(p, q) === 1 && p <= q * RATIO_MAX) out.push({ p, q });
    }
  }
  return out;
}

interface Item {
  w: number;
  h: number;
  kind: 'big' | 'small' | 'overview';
}

interface Segment {
  x: number;
  w: number;
  y: number;
}

interface Placed extends Item {
  x: number;
  y: number;
}

/// Drop the rectangles at the lowest free y, then the leftmost x, within `limit`.
function packRects(items: Item[], limit: number): Placed[] {
  let sky: Segment[] = [{ x: 0, w: limit, y: 0 }];
  const placed: Placed[] = [];
  for (const item of items) {
    let bestX = 0;
    let bestY = Infinity;
    for (const segment of sky) {
      const x = segment.x;
      if (x + item.w > limit) continue;
      let y = 0;
      for (const other of sky) if (other.x < x + item.w && x < other.x + other.w) y = Math.max(y, other.y);
      if (y < bestY || (y === bestY && x < bestX)) {
        bestX = x;
        bestY = y;
      }
    }
    const x = bestX;
    const y = bestY;
    placed.push({ ...item, x, y });
    const end = x + item.w;
    const next: Segment[] = [];
    for (const segment of sky) {
      const a = segment.x;
      const b = segment.x + segment.w;
      if (b <= x || a >= end) {
        next.push(segment);
        continue;
      }
      if (a < x) next.push({ x: a, w: x - a, y: segment.y });
      if (b > end) next.push({ x: end, w: b - end, y: segment.y });
    }
    next.push({ x, w: item.w, y: y + item.h });
    next.sort((a, b) => a.x - b.x);
    sky = [];
    for (const segment of next) {
      const last = sky[sky.length - 1];
      if (last && last.y === segment.y && last.x + last.w === segment.x) last.w += segment.w;
      else sky.push({ ...segment });
    }
  }
  return placed;
}

const ORDERS = [
  (a: Item, b: Item) => b.h - a.h || b.w - a.w,
  (a: Item, b: Item) => b.w * b.h - a.w * a.h,
  (a: Item, b: Item) => (a.kind === 'overview' ? 1 : 0) - (b.kind === 'overview' ? 1 : 0),
];

interface Candidate {
  panes: Pane[];
  overview: Rect;
  w: number;
  h: number;
  score: number;
  fits: boolean;
}

function better(a: Candidate, b: Candidate): boolean {
  const eps = 1e-6;
  if (b.score > a.score * (1 + eps)) return true;
  if (a.score > b.score * (1 + eps)) return false;
  return b.w * b.h < a.w * a.h;
}

/// Pack the tank panes and the overview together, so the overview fills a hole
/// when one fits and otherwise grows the layout by the cheapest side. The
/// overview scales with the panes, so it stays legible when zoomed.
function packWithOverview(
  big: number,
  small: number,
  width: number,
  height: number,
  wide: number,
  tall: number,
  integer: boolean,
  overview: { w: number; h: number },
): Packed {
  const base = packLayout(big, small, width, height, wide, tall, integer);
  const large = base.panes.find((pane) => pane.big);
  const thin = base.panes.find((pane) => !pane.big);
  const bigW = large?.w ?? thin!.w;
  const bigH = large?.h ?? thin!.h;
  const smallW = thin?.w ?? bigW;
  const smallH = thin?.h ?? bigH;
  const scale = Math.max(1, Math.round((small > 0 ? smallH : bigH) / overview.h));
  const ovW = overview.w * scale;
  const ovH = overview.h * scale;
  const items: Item[] = [];
  for (let i = 0; i < big; i++) items.push({ w: bigW, h: bigH, kind: 'big' });
  for (let i = 0; i < small; i++) items.push({ w: smallW, h: smallH, kind: 'small' });
  items.push({ w: ovW, h: ovH, kind: 'overview' });
  const tankArea = big * bigW * bigH + small * smallW * smallH;
  const sums = new Set<number>();
  for (let b = 0; b <= big; b++) {
    for (let s = 0; s <= small; s++) {
      sums.add(b * bigW + s * smallW);
      sums.add(b * bigW + s * smallW + ovW);
    }
  }
  const widest = Math.max(...items.map((item) => item.w));
  const fitting: Candidate[] = [];
  const all: Candidate[] = [];
  for (const order of ORDERS) {
    const ordered = [...items].sort(order);
    const limits = [...sums].filter((sum) => sum >= widest).sort((a, b) => a - b);
    for (const limit of limits) {
      const placed = packRects(ordered, limit);
      const panes: Pane[] = [];
      for (const item of placed) {
        if (item.kind !== 'overview') panes.push({ x: item.x, y: item.y, w: item.w, h: item.h, big: item.kind === 'big' });
      }
      const at = placed.find((item) => item.kind === 'overview')!;
      const ov: Rect = { x: at.x, y: at.y, w: at.w, h: at.h };
      panes.sort((a, b) => Number(b.big) - Number(a.big));
      let w = ov.x + ov.w;
      let h = ov.y + ov.h;
      for (const pane of panes) {
        w = Math.max(w, pane.x + pane.w);
        h = Math.max(h, pane.y + pane.h);
      }
      const fit = Math.min(width / w, height / h);
      const shown = integer ? base.q * Math.floor(fit / base.q) : fit;
      const candidate: Candidate = {
        panes,
        overview: ov,
        w,
        h,
        score: tankArea * shown * shown,
        fits: integer ? fit >= base.q : fit >= 1,
      };
      all.push(candidate);
      if (candidate.fits) fitting.push(candidate);
    }
  }
  const pool = fitting.length > 0 ? fitting : all;
  const best = pool.reduce((a, b) => (better(a, b) ? b : a));
  return { w: best.w, h: best.h, q: base.q, panes: best.panes, overview: best.overview };
}

/// Pack `big` large panes and `small` small ones as large as they fit in a
/// width×height box, covering as much of it as possible. Every large:small size
/// ratio from RATIO_MIN to RATIO_MAX is tried against every arrangement, so the
/// panes land as a general rectangle packing rather than in fixed rows. Panes
/// are `wide`×`tall` tiles times their ratio, in layout units of one small-pane
/// pixel; the client scales each pane to its rectangle. An `overview` rectangle
/// is packed with the panes and returned separately.
export function packLayout(
  big: number,
  small: number,
  width: number,
  height: number,
  wide: number,
  tall: number,
  integer = false,
  overview?: { w: number; h: number },
): Packed {
  const key = `${big},${small},${width},${height},${wide},${tall},${integer},${overview ? `${overview.w}x${overview.h}` : ''}`;
  if (cachedKey === key && cached) return cached;
  if (big === 0 && small === 0) {
    if (!overview) return { w: 0, h: 0, q: 1, panes: [] };
    return { w: overview.w, h: overview.h, q: 1, panes: [], overview: { x: 0, y: 0, w: overview.w, h: overview.h } };
  }
  if (overview) {
    const packed = packWithOverview(big, small, width, height, wide, tall, integer, overview);
    cachedKey = key;
    cached = packed;
    return packed;
  }

  const options = sizes(small).map(({ p, q }) => {
    const grid = arrangement(big, small, p, q, width, height, wide, tall);
    // In integer mode the client floors its scale to a whole multiple of q, so
    // score the pane area at that scale; floor(grid.fit) is that scale divided
    // by q, the pixels per tile a small pane draws.
    const scale = integer && grid.fit >= 1 ? Math.floor(grid.fit) : grid.fit;
    return {
      p,
      q,
      grid,
      fits: integer ? grid.fit >= 1 : grid.fit * q >= 1,
      score: (big * p * p + small * q * q) * scale * scale,
    };
  });
  const fitting = options.filter((option) => option.fits);
  const pool = fitting.length > 0 ? fitting : options;
  const best = pool.reduce((a, b) => {
    if (b.score > a.score * (1 + 1e-6)) return b;
    if (a.score > b.score * (1 + 1e-6)) return a;
    return b.grid.cols * b.grid.rows < a.grid.cols * a.grid.rows ? b : a;
  });
  const { p, q, grid } = best;
  const panes = grid.cells.map((cell, i) => {
    const large = i < big;
    const size = large ? p : q;
    const x = (cell.col * wide) / q;
    const y = (cell.row * tall) / q;
    return {
      x,
      y,
      w: ((cell.col + size) * wide) / q - x,
      h: ((cell.row + size) * tall) / q - y,
      big: large,
    };
  });
  let w = 0;
  let h = 0;
  for (const pane of panes) {
    w = Math.max(w, pane.x + pane.w);
    h = Math.max(h, pane.y + pane.h);
  }
  cachedKey = key;
  cached = { w, h, q, panes };
  return cached;
}
