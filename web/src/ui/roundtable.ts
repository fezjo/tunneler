import {
  BLACK,
  BULLET,
  CYAN,
  DIRT_A,
  DIRT_B,
  hex,
  MINE as MINE_BODY,
  MINE_PIN,
  PANEL,
  ROCK_HL,
  TRAIL,
  YELLOW,
  type RGB,
} from '../palette.ts';
import { STAT_NAMES, TANK_STRIDE, TANK_TEAM } from '../wire.ts';

const STAT_FIELDS = STAT_NAMES as (keyof Line)[];
const STAT_STRIDE = STAT_FIELDS.length;
const ROUND_STRIDE = STAT_STRIDE + 1;

export interface Marker {
  rows: string[];
  colors: Record<string, RGB>;
}

export interface Line {
  kills: number;
  deaths: number;
  assists: number;
  mineHits: number;
  mineTriggers: number;
  mines: number;
  wins: number;
  shots: number;
  hits: number;
  tunnel: number;
  moved: number;
}

export interface PlayerStats {
  name: string;
  team: number;
  hull: RGB;
  track: RGB;
  facing: number;
  total: Line;
  round: Line;
  crown: boolean;
  killer: boolean;
  rainbow: boolean;
}

interface Cell{
  round: number;
  total: number;
}

export function shortValue(value: number): string {
  return value >= 10000 ? `${Math.round(value / 1000)}k` : String(value);
}

interface TableColumn{
  label: string;
  color: string;
  player: PlayerStats | null;
  round: Line;
  total: Line;
}

interface TeamHead{
  label: string;
  color: string;
  span: number;
}

interface TableRow{
  key: keyof Line;
  label: string;
  icon: Marker;
  values: Cell[];
}

export interface TableModel {
  teams: TeamHead[];
  columns: TableColumn[];
  rows: TableRow[];
}

/// Three-pronged crown with a jewel band, worn on top of the round leader.
export const CROWN: Marker = {
  rows: ['#...#...#', '#...#...#', '#...#...#', '#########', '#o#o#o#o#'],
  colors: { '#': YELLOW, o: BULLET },
};

/// One 7 px pictogram per stat row, so the labels line up.
const TARGET: Marker = {
  rows: [
    '.#####.',
    '#.....#',
    '#.###.#',
    '#.#.#.#',
    '#.###.#',
    '#.....#',
    '.#####.',
  ],
  colors: { '#': BULLET },
};

/// The death burst: a dense red fragment cloud.
const EXPLOSION: Marker = {
  rows: [
    '...#...',
    '.#.#.#.',
    '.#####.',
    '#######',
    '.#####.',
    '.#.#.#.',
    '...#...',
  ],
  colors: { '#': BULLET },
};

const CROWN_ICON: Marker = {
  rows: [
    '.......',
    '#..#..#',
    '#..#..#',
    '#.###.#',
    '#######',
    '#o#o#o#',
    '.......',
  ],
  colors: { '#': YELLOW, o: BULLET },
};

/// The top-left diagonal half of the kill target.
const ASSIST: Marker = {
  rows: [
    '.#####.',
    '#......',
    '#.###..',
    '#.#....',
    '#.#....',
    '#......',
    '.......',
  ],
  colors: TARGET.colors,
};

/// A mine seen from above: a rounded body around a dark centre plate.
const MINE: Marker = {
  rows: [
    '.#####.',
    '#######',
    '##ooo##',
    '##ooo##',
    '##ooo##',
    '#######',
    '.#####.',
  ],
  colors: { '#': DIRT_B, o: MINE_BODY },
};

/// A mine that went off: a light brown 3x3 with a dark 1x1 centre, red rays.
const MINE_HIT: Marker = {
  rows: [
    'r...r.r',
    'rr.r.r.',
    '.r###..',
    'rr#o#rr',
    '..###..',
    '.rr.rr.',
    'rr..r.r',
  ],
  colors: { r: BULLET, '#': DIRT_B, o: MINE_PIN },
};

/// A tank (the lowercase pixels, tinted to the player's hull and tracks) on a
/// mine.
const MINE_TRIGGER: Marker = {
  rows: [
    'tttttt.',
    '.ppppbb',
    '.pppp..',
    'tttttt.',
    '.#####.',
    '##ooo##',
    '.#####.',
  ],
  colors: { b: YELLOW, p: CYAN, t: CYAN, '#': DIRT_B, o: MINE_BODY },
};

/// A shot in flight: the bright bullet, its darker trail behind.
const SHOT: Marker = {
  rows: [
    '.......',
    '.......',
    'DDDLLL.',
    'DDDLLL.',
    '.......',
    '.......',
    '.......',
  ],
  colors: { D: TRAIL, L: BULLET },
};

/// Impact fragments bouncing off the flank of a north-facing tank, with three of
/// the tank's five columns in view.
const FRAGMENTS: Marker = {
  rows: [
    '......B',
    '..F.T.B',
    '..FFTHB',
    '...FTHB',
    '.FF.THH',
    '....THH',
    '....T..',
  ],
  colors: { F: BULLET, T: PANEL, H: ROCK_HL, B: YELLOW },
};

const TUNNEL_HOLE: Marker = {
  rows: [
    '#######',
    '##ooo##',
    '#ooooo#',
    '#ooooo#',
    '#ooooo#',
    '##ooo##',
    '#######',
  ],
  colors: { '#': DIRT_A, o: BLACK },
};

/// A double chevron pointing right, for distance travelled.
const MOVE: Marker = {
  rows: [
    '.......',
    '.#..#..',
    '..#..#.',
    '...#..#',
    '..#..#.',
    '.#..#..',
    '.......',
  ],
  colors: { '#': CYAN },
};

/// Stat rows in order. The last flag hides a row when the match has no mines.
const ROWS: [keyof Line, string, Marker, boolean?][] = [
  ['wins', 'WINS', CROWN_ICON],
  ['kills', 'KILLS', TARGET],
  ['assists', 'ASSISTS', ASSIST],
  ['deaths', 'DEATHS', EXPLOSION],
  ['mineHits', 'MINE HITS', MINE_HIT, true],
  ['mineTriggers', 'MINE TRIGGERS', MINE_TRIGGER, true],
  ['mines', 'MINES', MINE, true],
  ['hits', 'HITS', FRAGMENTS],
  ['shots', 'SHOTS', SHOT],
  ['tunnel', 'TUNNEL', TUNNEL_HOLE],
  ['moved', 'MOVED', MOVE],
];

function lineAt(stats: ArrayLike<number>, s: number, wins: number): Line {
  const line = { wins } as Line;
  STAT_FIELDS.forEach((key, i) => (line[key] = stats[s + i] ?? 0));
  return line;
}

export function cumulative(stats: ArrayLike<number>, i: number, wins: number): Line {
  return lineAt(stats, i * STAT_STRIDE, wins);
}

export function lastRound(stats: ArrayLike<number>, i: number): Line {
  const s = i * ROUND_STRIDE;
  return lineAt(stats, s, stats[s + STAT_STRIDE] ?? 0);
}

/// A team's totals summed from its members. Wins are a team result every member
/// carries, so they are taken once rather than added up.
export function sumTeam(lines: Line[]): Line {
  const total = lineAt([], 0, lines[0]?.wins ?? 0);
  for (const line of lines) for (const key of STAT_FIELDS) total[key] += line[key];
  return total;
}

export function roundWinner(last: ArrayLike<number>, tanks: Int32Array, names: string[]): string {
  const count = tanks.length / TANK_STRIDE;
  for (let i = 0; i < count; i++) {
    if (lastRound(last, i).wins === 0) continue;
    const team = tanks[i * TANK_STRIDE + TANK_TEAM];
    let members = 0;
    for (let j = 0; j < count; j++) if (tanks[j * TANK_STRIDE + TANK_TEAM] === team) members += 1;
    if (members > 1) return `TEAM ${team + 1} WINS`;
    return `${names[i] || `PLAYER ${i + 1}`} WINS`;
  }
  return 'DRAW';
}

/// The index whose key tuple is lexicographically greatest, or -1 when empty.
export function champion(cards: PlayerStats[], key: (c: PlayerStats) => number[]): number {
  let best = -1;
  let bestKey: number[] = [];
  cards.forEach((card, i) => {
    if (best < 0) {
      best = i;
      bestKey = key(card);
      return;
    }
    const k = key(card);
    for (let j = 0; j < k.length; j++) {
      if (k[j] === bestKey[j]) continue;
      if (k[j] > bestKey[j]) {
        best = i;
        bestKey = k;
      }
      break;
    }
  });
  return best;
}

/// A generic best-player award. Free-for-all wins are personal and weigh
/// heavily; team wins are shared, so the team game leans on individual impact.
export function crownWinner(cards: PlayerStats[]): number {
  const teamFight = new Set(cards.map((card) => card.team)).size < cards.length;
  const impact = (card: PlayerStats): number =>
    card.total.kills * 6 + card.total.assists * 4 + card.total.hits * 2 - card.total.deaths * 3;
  return champion(cards, (card) => [
    teamFight ? impact(card) + card.total.wins * 8 : card.total.wins * 1000 + impact(card),
    card.total.wins,
    card.total.kills,
    card.total.assists,
    card.total.hits,
    card.total.moved,
  ]);
}

/// Split a table into blocks that fit `maxColumns`, keeping teams whole. Each
/// block repeats the stat rows and its own team headings.
export function tableBlocks(model: TableModel, maxColumns: number): TableModel[] {
  const blocks: TableModel[] = [];
  let teams: TeamHead[] = [];
  let start = 0;
  let end = 0;
  for (const team of model.teams) {
    if (end > start && end - start + team.span > maxColumns) {
      blocks.push(blockOf(model, teams, start, end));
      teams = [];
      start = end;
    }
    teams.push(team);
    end += team.span;
  }
  if (end > start) blocks.push(blockOf(model, teams, start, end));
  return blocks;
}

function blockOf(model: TableModel, teams: TeamHead[], start: number, end: number): TableModel {
  return {
    teams,
    columns: model.columns.slice(start, end),
    rows: model.rows.map((row) => ({ ...row, values: row.values.slice(start, end) })),
  };
}

/// Players become columns, grouped by team, and each group ends in its summed
/// total. Every stat is a row, carrying both the round and the match value.
export function tableModel(players: PlayerStats[], mines: boolean): TableModel {
  const groups = new Map<number, PlayerStats[]>();
  for (const player of players) {
    const group = groups.get(player.team);
    if (group) group.push(player);
    else groups.set(player.team, [player]);
  }

  const model: TableModel = { teams: [], columns: [], rows: [] };
  for (const [team, members] of groups) {
    const color = hex(members[0].hull);
    for (const player of members) {
      model.columns.push({
        label: player.name,
        color: hex(player.hull),
        player,
        round: player.round,
        total: player.total,
      });
    }
    if (members.length > 1) {
      model.columns.push({
        label: 'TOTAL',
        color,
        player: null,
        round: sumTeam(members.map((player) => player.round)),
        total: sumTeam(members.map((player) => player.total)),
      });
    }
    model.teams.push({
      label: `TEAM ${team + 1}`,
      color,
      span: members.length + (members.length > 1 ? 1 : 0),
    });
  }

  for (const [key, label, icon, mine] of ROWS) {
    if (mine && !mines) continue;
    model.rows.push({
      key,
      label,
      icon,
      values: model.columns.map((column) => ({ round: column.round[key], total: column.total[key] })),
    });
  }
  return model;
}
