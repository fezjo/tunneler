import type { Game } from '../wasm/pkg/tunneler_wasm.js';
import { withLiveText, type Command } from './commands';
import type { PredictionSetting } from './settings';
import { clamp, randomSeed } from '../math';
import { playerSlot } from '../names';
import { encodeSpeed, MAX_SPEED, MIN_SPEED, stepSpeed } from '../clock';
import { TANK_ALIVE, TANK_STRIDE, TANK_TEAM, TANK_X, TANK_Y, TERRAIN } from '../wire';
import {
  resetShape,
  setDownloadLimit,
  setJitter,
  setLatency,
  setLoss,
  setShapeEnabled,
  setSpike,
  setSpikeEvery,
  setUploadLimit,
  SHAPE_MAX,
  shape,
} from '../net/shape';
import { ORIENTATION_NAMES } from './orientation';
import { FACE_NAMES, MAX_PLAYERS, TOUCH_NAMES } from './settings';
import { featureOptions } from './setup';
import { Cheat, CheatOp, type MatchRules } from '../proto/tunneler';
import { rulesOf } from '../rules';
import type { LobbyPlayer } from '../net/net';

export interface CheatContext {
  game(): Game | null;
  seed(): number;
  paused(): boolean;
  setPaused(on: boolean): void;
  restart(seed: number): void;
  setSeed(seed: number): void;
  roundHold(): boolean;
  resetRoundScreen(): void;
  botsFrozen(): boolean;
  setBotsFrozen(on: boolean): void;
  botDebug(): boolean;
  setBotDebug(on: boolean): void;
  stepTicks(ticks: number): void;
  snapshots(): { slot: number; tick: number }[];
  saveSnapshot(slot: number): void;
  restoreSnapshot(slot: number): void;
  clearSnapshots(): void;
  snapshotState(slot: number): Uint8Array | null;
  refreshCheats(): void;
  syncMapSetup(): void;
  cheatApplied(): void;
  copyConfig(): void;
  importConfig(text: string): boolean | string;
  speed(): number;
  setSpeed(speed: number): void;
  adjacent(): boolean;
  setAdjacent(on: boolean): void;
  proportional(): boolean;
  setProportional(on: boolean): void;
  roomPredictLocal(): boolean;
  setRoomPredictLocal(on: boolean): void;
  predictionOverride(): PredictionSetting;
  setPredictionOverride(value: PredictionSetting): void;
  integerScale(): boolean;
  setIntegerScale(on: boolean): void;
  overview(): boolean;
  setOverview(on: boolean): void;
  overviewPane(): boolean;
  setOverviewPane(on: boolean): void;
  zoomFactor(): number;
  setZoomFactor(factor: number): void;
  zoomedOut(): boolean;
  setZoomedOut(on: boolean): void;
  revealDarkness(): boolean;
  setRevealDarkness(on: boolean): void;
  grid(): boolean;
  setGrid(on: boolean): void;
  measure(): boolean;
  setMeasure(on: boolean): void;
  eventLog(): boolean;
  setEventLog(on: boolean): void;
  sound(): boolean;
  setSound(on: boolean): void;
  showLatency(): boolean;
  setShowLatency(on: boolean): void;
  showTick(): boolean;
  setShowTick(on: boolean): void;
  showNames(): boolean;
  setShowNames(on: boolean): void;
  fullscreen(): boolean;
  setFullscreen(on: boolean): void;
  orientation(): number;
  setOrientation(mode: number): void;
  volume(): number;
  setVolume(value: number): void;
  faceToFace(): number;
  setFaceToFace(index: number): void;
  touchControls(): number;
  setTouchControls(mode: number): void;
  online(): boolean;
  host(): boolean;
  slot(): number;
  names(): string[];
  players(): LobbyPlayer[];
  me(): number;
  sendCheat(cheat: Cheat): void;
}

interface CheatCommand extends Command {
  /// Hide this command in a local match.
  onlineOnly?: boolean;
}

function parseNumbers(value: string, count: number): number[] | null {
  const parts = value.trim().split(/\s+/);
  if (parts.length !== count || !parts.every((part) => /^-?\d+$/.test(part))) return null;
  return parts.map(Number);
}

function numberPrompt(
  label: string,
  min: number,
  max: number,
  error: string,
  apply: (value: number) => void,
  initial?: () => string,
): Command['prompt'] {
  return {
    label,
    initial,
    submit: (value) => {
      const n = parseNumbers(value, 1);
      if (n === null || n[0] < min || n[0] > max) return error;
      apply(n[0]);
      return true;
    },
  };
}

function cycle(
  id: string,
  title: string,
  names: readonly string[],
  get: () => number,
  set: (value: number) => void,
  local = false,
): CheatCommand {
  return {
    id,
    title,
    get value() {
      return names[get()];
    },
    local,
    keepOpen: true,
    run: () => set((get() + 1) % names.length),
  };
}

function parseScaled(token: string, max: number): number | null {
  const m = token.match(/^(-?\d+)(%?)$/);
  if (m === null) return null;
  const n = Number(m[1]);
  return m[2] === '%' ? Math.round((n * max) / 100) : n;
}

const MIN_SPEED_TEXT = `1/${Math.round(1 / MIN_SPEED)}`;

function parseSpeed(value: string): number | null {
  const text = value.trim();
  const ratio = text.match(/^(\d+)\s*\/\s*(\d+)$/);
  const speed = ratio === null ? Number(text) : Number(ratio[1]) / Number(ratio[2]);
  return Number.isFinite(speed) && speed >= MIN_SPEED && speed <= MAX_SPEED ? speed : null;
}

function speedText(speed: number): string {
  const denominator = Math.round(1 / speed);
  return denominator > 1 && Math.abs(speed - 1 / denominator) < 1e-9
    ? `1/${denominator}`
    : String(speed);
}

const STAIN_MODES = featureOptions('stainMode');
const DARKNESS = featureOptions('darkness');
const FIRE_MODES = featureOptions('friendlyFire');
const NO_CLIP_MODES = ['off', 'dig', 'ghost'];
const DIRS = ['N', 'NE', 'E', 'SE', 'S', 'SW', 'W', 'NW'];
const FAMILIES = featureOptions('mapFamily');
const SYMMETRIES = featureOptions('symmetry');
const SNAPSHOT_SLOTS = 9;

const ROUND_OPS: CheatOp[] = [
  CheatOp.MATCH_NEXT_ROUND,
  CheatOp.MATCH_SKIP_ROUND_HOLD,
  CheatOp.TEAM_WIN_ROUND,
];

const LAST_PAINT: Record<string, string> = {};

const PAINTS = [
  ['empty', TERRAIN.empty],
  ['dirt light', TERRAIN.dirtLight],
  ['dirt dark', TERRAIN.dirtDark],
  ['rock', TERRAIN.rock],
  ['water puddle', TERRAIN.waterPuddle],
  ['water lake', TERRAIN.waterLake],
  ['water river', TERRAIN.waterRiver],
  ['lava puddle', TERRAIN.lavaPuddle],
  ['lava lake', TERRAIN.lavaLake],
  ['lava river', TERRAIN.lavaRiver],
] as const;

export function cheatMessage(op: CheatOp, fields: Partial<Cheat> = {}): Cheat {
  return {
    op,
    slot: 0,
    team: 0,
    terrain: 0,
    value: 0,
    x: 0,
    y: 0,
    endX: 0,
    endY: 0,
    width: 0,
    height: 0,
    seed: 0,
    state: new Uint8Array(),
    tick: 0,
    ...fields,
  };
}

export function buildCheats(ctx: CheatContext, catalog = false): Command[] {
  const game = (): Game | null => ctx.game();
  const remote = (): boolean => ctx.online() && ctx.host();
  const guest = (): boolean => ctx.online() && !ctx.host();
  const cheat = cheatMessage;
  const act = (op: CheatOp, fields: Partial<Cheat> = {}): void => {
    if (guest()) return;
    const message = cheat(op, fields);
    if (remote()) {
      ctx.sendCheat(message);
      return;
    }
    const g = game();
    if (g === null) return;
    if (!(op === CheatOp.MATCH_NEXT_ROUND && ctx.roundHold())) {
      g.apply_cheat(Cheat.encode(message).finish());
    }
    ctx.syncMapSetup();
    ctx.cheatApplied();
    if (ROUND_OPS.includes(op)) ctx.resetRoundScreen();
  };

  const stepTicks = (ticks: number): void => {
    if (remote()) ctx.sendCheat(cheat(CheatOp.SIM_STEP_TICKS, { value: ticks }));
    else ctx.stepTicks(ticks);
  };

  const restoreSnapshot = (slot: number): void => {
    if (remote()) {
      const state = ctx.snapshotState(slot);
      if (state !== null) {
        ctx.sendCheat(cheat(CheatOp.SIM_RESTORE_SNAPSHOT, { slot, state }));
      }
      return;
    }
    ctx.restoreSnapshot(slot);
  };

  const restart = (seed: number): void => {
    if (remote()) ctx.sendCheat(cheat(CheatOp.MATCH_RESTART, { seed }));
    else ctx.restart(seed === 0 ? ctx.seed() : seed);
  };

  const rebuild = (op: CheatOp, value = 0): void => {
    ctx.clearSnapshots();
    ctx.refreshCheats();
    act(op, { value });
    if (!remote()) ctx.resetRoundScreen();
  };

  const mapSeed = (seed: number): void => {
    if (game() === null) return;
    ctx.clearSnapshots();
    ctx.refreshCheats();
    ctx.setSeed(seed);
    act(CheatOp.MAP_SEED, { seed });
    if (!remote()) ctx.resetRoundScreen();
  };

  const paintRect = (terrain: number, x: number, y: number, w: number, h: number): void => {
    act(CheatOp.MAP_PAINT_RECT, { terrain, x, y, width: w, height: h });
  };

  const paintLine = (
    terrain: number,
    x: number,
    y: number,
    endX: number,
    endY: number,
    width: number,
  ): void => {
    act(CheatOp.MAP_PAINT_LINE, { terrain, x, y, endX, endY, width });
  };

  const paintTurret = (terrain: number, slot: number, length: number, width: number): void => {
    act(CheatOp.MAP_PAINT_TURRET, { terrain, slot, value: length, width });
  };

  const localTank = (): [number, number] | null => {
    const g = game();
    if (g === null) return null;
    const tanks = g.tank_data();
    const slot = ctx.slot();
    return tanks.length >= (slot + 1) * TANK_STRIDE
      ? [tanks[slot * TANK_STRIDE + TANK_X], tanks[slot * TANK_STRIDE + TANK_Y]]
      : null;
  };

  const rectPrompt = (terrain: number): Command['prompt'] => ({
    label: 'x y w h',
    initial: () => {
      if (LAST_PAINT.rect !== undefined) return LAST_PAINT.rect;
      const tank = localTank();
      return tank === null ? '0 0 1 1' : `${tank[0]} ${tank[1]} 1 1`;
    },
    submit: (value) => {
      const n = parseNumbers(value, 4);
      if (n === null || n[2] < 1 || n[3] < 1) return false;
      LAST_PAINT.rect = value.trim();
      paintRect(terrain, n[0], n[1], n[2], n[3]);
      return true;
    },
  });

  const linePrompt = (terrain: number): Command['prompt'] => ({
    label: 'x1 y1 x2 y2 width',
    initial: () => {
      if (LAST_PAINT.line !== undefined) return LAST_PAINT.line;
      const tank = localTank();
      return tank === null ? '0 0 40 0 1' : `${tank[0]} ${tank[1]} ${tank[0] + 40} ${tank[1]} 1`;
    },
    submit: (value) => {
      const n = parseNumbers(value, 5);
      if (n === null || n[4] < 1) return false;
      LAST_PAINT.line = value.trim();
      paintLine(terrain, n[0], n[1], n[2], n[3], n[4]);
      return true;
    },
  });

  const turretPrompt = (terrain: number): Command['prompt'] => ({
    label: 'player length width',
    initial: () => LAST_PAINT.turret ?? `p${ctx.slot() + 1} 40 1`,
    submit: (value) => {
      const g = game();
      if (g === null) return false;
      const parts = value.trim().split(/\s+/);
      if (parts.length < 3) return false;
      const n = parseNumbers(parts.slice(-2).join(' '), 2);
      if (n === null || n[0] < 1 || n[1] < 1) return false;
      const target = playerSlot(ctx.names(), g.tank_data().length / TANK_STRIDE, parts.slice(0, -2).join(' '));
      if (typeof target === 'string') return target;
      LAST_PAINT.turret = value.trim();
      paintTurret(terrain, target, n[0], n[1]);
      return true;
    },
  });

  const nextSnapshotSlot = (): number => {
    const saved = ctx.snapshots();
    const used = new Set(saved.map((snap) => snap.slot));
    for (let slot = 1; slot <= SNAPSHOT_SLOTS; slot++) {
      if (!used.has(slot)) return slot;
    }
    return saved.reduce((oldest, snap) => (snap.tick < oldest.tick ? snap : oldest)).slot;
  };

  const teleport = (slot: number, x: number, y: number): void => {
    const g = game();
    if (g === null) return;
    act(CheatOp.TANK_TELEPORT, {
      slot,
      x: clamp(Math.trunc(x), 0, g.world_w() - 1),
      y: clamp(Math.trunc(y), 0, g.world_h() - 1),
    });
  };

  const roster = game()?.tank_data() ?? [];
  const tanks = catalog ? MAX_PLAYERS : roster.length / TANK_STRIDE;
  const teamOf = (slot: number): number => roster[slot * TANK_STRIDE + TANK_TEAM] ?? 0;
  let teams = catalog ? MAX_PLAYERS : 0;
  if (!catalog) {
    for (let i = TANK_TEAM; i < roster.length; i += TANK_STRIDE) teams = Math.max(teams, roster[i] + 1);
  }

  const god = (slot: number): boolean => game()?.is_god(slot) ?? false;
  const noClip = (slot: number): number => game()?.no_clip(slot) ?? 0;
  const unlimitedMines = (slot: number): boolean => game()?.unlimited_mines(slot) ?? false;
  const revealMines = (slot: number): boolean => game()?.reveal_mines(slot) ?? false;
  const speed = (slot: number): number => game()?.speed(slot) ?? 1;
  const camped = (slot: number): boolean => game()?.homebase_camped(slot) ?? false;
  const hasMine = (slot: number): boolean => game()?.has_mine(slot) ?? false;
  const unlimited = (): boolean => game()?.unlimited_shots() ?? false;
  const rules = (): MatchRules | null => {
    const g = game();
    return g === null ? null : rulesOf(g);
  };
  const proportional = (): boolean => rules()?.proportionalDigging ?? ctx.proportional();
  const adjacent = (): boolean => rules()?.basesAdjacent ?? ctx.adjacent();
  const stain = (): number => rules()?.stainMode ?? 0;
  const friendlyFire = (): number => rules()?.friendlyFire ?? 0;
  const mines = (): boolean => rules()?.mines ?? false;
  const mineHints = (): boolean => rules()?.mineHints ?? false;
  const homebaseDamage = (): boolean => rules()?.homebaseDamage ?? false;
  const water = (): boolean => rules()?.water ?? false;
  const lava = (): boolean => rules()?.lava ?? false;
  const darkness = (): number => rules()?.darkness ?? 0;
  const darknessFov = (): number => rules()?.darknessFov ?? 90;
  const mapFamily = (): number => rules()?.mapFamily ?? 0;
  const symmetry = (): number => rules()?.symmetry ?? 0;
  const complexity = (): number => rules()?.complexity ?? 0;

  const predictionOverrideName = (value: PredictionSetting): string =>
    value === 'follow' ? 'follow the room' : value;

  const toggle = (
    id: string,
    title: string,
    checked: () => boolean,
    run: () => void,
  ): CheatCommand => ({ id, title, keepOpen: true, checked, run });

  const localToggle = (
    id: string,
    title: string,
    checked: () => boolean,
    run: () => void,
  ): CheatCommand => ({ ...toggle(id, title, checked, run), local: true });

  const teleportToBase = (slot: number, team: number): void => {
    const g = game();
    if (g === null) return;
    const centers = g.base_centers();
    teleport(slot, centers[team * 2], centers[team * 2 + 1]);
  };

  const teleportToCenter = (slot: number): void => {
    const g = game();
    if (g === null) return;
    teleport(slot, g.world_w() >> 1, g.world_h() >> 1);
  };

  const teleportToEnemyBase = (slot: number): void => {
    const g = game();
    if (g === null) return;
    const centers = g.base_centers();
    const own = teamOf(slot);
    let enemy = -1;
    for (let team = 0; team * 2 < centers.length; team++) {
      if (team !== own) {
        enemy = team;
        break;
      }
    }
    if (enemy < 0) return;
    const side = centers[enemy * 2] >= centers[own * 2] ? -1 : 1;
    teleport(slot, centers[enemy * 2] + side * 8, centers[enemy * 2 + 1]);
  };

  const teleportNearEgg = (slot: number): void => {
    const g = game();
    if (g === null) return;
    const spot = g.egg_landing();
    if (spot.length < 2) return;
    teleport(slot, spot[0], spot[1]);
  };

  const scaledPrompt = (
    label: string,
    max: () => number,
    apply: (value: number) => void,
  ): Command['prompt'] => ({
    label,
    submit: (value) => {
      const g = game();
      if (g === null) return false;
      const limit = max();
      const n = parseScaled(value.trim(), limit);
      if (n === null) return `enter a number 0-${limit} or a percentage`;
      apply(clamp(n, 0, limit));
      return true;
    },
  });

  const coordinatesPrompt = (
    initial: () => string,
    apply: (x: number, y: number) => void,
  ): Command['prompt'] => ({
    label: 'x y (append % for percent)',
    initial,
    submit: (value) => {
      const g = game();
      if (g === null) return false;
      const parts = value.trim().split(/\s+/);
      if (parts.length !== 2) return 'enter x and y';
      const x = parseScaled(parts[0], g.world_w());
      const y = parseScaled(parts[1], g.world_h());
      if (x === null || y === null) return 'enter two numbers, or percentages';
      apply(x, y);
      return true;
    },
  });

  const teleportPrompt = (slot: number): Command['prompt'] => ({
    label: 'x y / player (append % for percent)',
    initial: () => {
      const g = game();
      if (g === null) return '';
      const data = g.tank_data();
      return `${data[slot * TANK_STRIDE + TANK_X]} ${data[slot * TANK_STRIDE + TANK_Y]}`;
    },
    submit: (value) => {
      const g = game();
      if (g === null) return false;
      const input = value.trim();
      if (input === '') return 'enter x y or a player';
      const parts = input.split(/\s+/);
      if (parts.length === 2) {
        const x = parseScaled(parts[0], g.world_w());
        const y = parseScaled(parts[1], g.world_h());
        if (x !== null && y !== null) {
          teleport(slot, x, y);
          return true;
        }
      }
      const data = g.tank_data();
      const target = playerSlot(ctx.names(), data.length / TANK_STRIDE, input);
      if (typeof target === 'string') return target;
      if (target === slot) return 'that is you';
      const name = ctx.names()[target] || `P${target + 1}`;
      if (data[target * TANK_STRIDE + TANK_ALIVE] === 0) return `${name} is dead`;
      const spot = g.landing_near(slot, target);
      if (spot.length < 2) return `no free spot near ${name}`;
      teleport(slot, spot[0], spot[1]);
      return true;
    },
  });

  const explode = (x: number, y: number): void => {
    const g = game();
    if (g === null) return;
    act(CheatOp.MAP_EXPLODE, {
      x: clamp(Math.trunc(x), 0, g.world_w() - 1),
      y: clamp(Math.trunc(y), 0, g.world_h() - 1),
    });
  };

  const explodePrompt = (): Command['prompt'] =>
    coordinatesPrompt(
      () => {
        const g = game();
        return g === null ? '' : `${g.world_w() >> 1} ${g.world_h() >> 1}`;
      },
      explode,
    );

  const energyPrompt = (slot: number): Command['prompt'] =>
    scaledPrompt('energy (value or %)', () => game()?.energy_max() ?? 0, (value) =>
      act(CheatOp.TANK_SET_ENERGY, { slot, value }),
    );

  const shieldPrompt = (slot: number): Command['prompt'] =>
    scaledPrompt('shield (value or %)', () => game()?.shield_max() ?? 0, (value) =>
      act(CheatOp.TANK_SET_SHIELD, { slot, value }),
    );

  const facingPrompt = (slot: number): Command['prompt'] => ({
    label: `facing (${DIRS.join(' ')})`,
    submit: (value) => {
      const dir = DIRS.indexOf(value.trim().toUpperCase());
      if (dir < 0) return `enter one of ${DIRS.join(' ')}`;
      act(CheatOp.TANK_SET_DIR, { slot, value: dir });
      return true;
    },
  });

  const respawnsPrompt = (team: number): Command['prompt'] =>
    numberPrompt(
      'respawns left',
      0,
      Infinity,
      'enter a count of 0 or more',
      (value) => act(CheatOp.TEAM_SET_RESPAWNS, { team, value }),
      () => String(game()?.respawns_left()[team] ?? 0),
    );

  const category = (
    id: string,
    title: string,
    submenu: () => CheatCommand[],
  ): CheatCommand => ({ id: `cat:${id}`, title, submenu });

  const tankName = (slot: number): string => {
    const name = ctx.names()[slot]?.trim();
    return name ? `P${slot + 1} ${name}` : `P${slot + 1}`;
  };

  const tankCommands = (slot: number): CheatCommand[] => [
    { id: `tank:${slot}:kill`, title: 'Kill', run: () => act(CheatOp.TANK_KILL, { slot }) },
    {
      id: `tank:${slot}:respawn`,
      title: 'Respawn (if dead)',
      run: () => act(CheatOp.TANK_RESPAWN, { slot }),
    },
    { id: `tank:${slot}:refill`, title: 'Refill', run: () => act(CheatOp.TANK_REFILL, { slot }) },
    { id: `tank:${slot}:energy`, title: 'Set energy', prompt: energyPrompt(slot) },
    { id: `tank:${slot}:shield`, title: 'Set shield', prompt: shieldPrompt(slot) },
    toggle(`tank:${slot}:god`, 'God mode', () => god(slot), () =>
      act(CheatOp.TANK_SET_GOD, { slot, value: +!god(slot) }),
    ),
    cycle(`tank:${slot}:no-clip`, 'No collision', NO_CLIP_MODES, () => noClip(slot), (value) =>
      act(CheatOp.TANK_NO_CLIP, { slot, value }),
    ),
    toggle(`tank:${slot}:unlimited-mines`, 'Unlimited mines', () => unlimitedMines(slot), () =>
      act(CheatOp.TANK_UNLIMITED_MINES, { slot, value: +!unlimitedMines(slot) }),
    ),
    toggle(`tank:${slot}:reveal-mines`, 'Reveal mines', () => revealMines(slot), () =>
      act(CheatOp.TANK_REVEAL_MINES, { slot, value: +!revealMines(slot) }),
    ),
    {
      id: `tank:${slot}:speed`,
      title: 'Speed',
      get value() {
        return `${speed(slot)}x`;
      },
      prompt: numberPrompt(
        'movement speed multiplier (1-8)',
        1,
        8,
        'enter a multiplier 1-8',
        (value) => act(CheatOp.TANK_SET_SPEED, { slot, value }),
        () => String(speed(slot)),
      ),
    },
    toggle(`tank:${slot}:camp`, 'Camp punishment', () => camped(slot), () =>
      act(CheatOp.TANK_HOMEBASE_CAMP, { slot, value: +!camped(slot) }),
    ),
    toggle(`tank:${slot}:mine`, 'Carry mine', () => hasMine(slot), () =>
      act(CheatOp.TANK_GIVE_MINE, { slot, value: +!hasMine(slot) }),
    ),
    { id: `tank:${slot}:force-shot`, title: 'Force shot', run: () => act(CheatOp.TANK_FORCE_SHOT, { slot }) },
    { id: `tank:${slot}:facing`, title: 'Set facing', prompt: facingPrompt(slot) },
    {
      id: `tank:${slot}:teleport`,
      title: 'Teleport',
      submenu: () => [
        {
          id: `tank:${slot}:teleport:base`,
          title: 'To own base',
          run: () => teleportToBase(slot, teamOf(slot)),
        },
        {
          id: `tank:${slot}:teleport:enemy`,
          title: 'To enemy base',
          run: () => teleportToEnemyBase(slot),
        },
        {
          id: `tank:${slot}:teleport:center`,
          title: 'To map center',
          run: () => teleportToCenter(slot),
        },
        {
          id: `tank:${slot}:teleport:egg`,
          title: 'Near the easter egg',
          run: () => teleportNearEgg(slot),
        },
        {
          id: `tank:${slot}:teleport:prompt`,
          title: 'To x y or a player',
          prompt: teleportPrompt(slot),
        },
      ],
    },
  ];

  const teamCommands = (team: number): CheatCommand[] => [
    {
      id: `team:${team}:win-round`,
      title: 'Wins round',
      run: () => act(CheatOp.TEAM_WIN_ROUND, { team }),
    },
    {
      id: `team:${team}:win-match`,
      title: 'Wins match',
      run: () => act(CheatOp.TEAM_WIN_MATCH, { team }),
    },
    {
      id: `team:${team}:respawns`,
      title: 'Set respawns',
      prompt: respawnsPrompt(team),
    },
  ];

  const playerCommands = (): CheatCommand[] => {
    let slot = 0;
    const me = ctx.me();
    return ctx.players().map((p) => {
      const first = slot;
      slot += p.locals;
      const seats =
        p.locals === 0
          ? 'no tanks'
          : p.locals === 1
            ? `slot ${first + 1}`
            : `slots ${first + 1}-${first + p.locals}`;
      const state = !p.connected
        ? p.locals > 0
          ? 'offline ghost'
          : 'offline'
        : p.detached
          ? 'stepped out'
          : p.locals > 0
            ? 'connected'
            : 'spectating';
      const name = p.names.slice(0, p.locals).join('/') || `PLAYER ${p.id}`;
      const you = p.id === me;
      return {
        id: `player:${p.id}`,
        title: `${you ? 'You are' : 'Kick'} #${p.id} ${name} (${state}, ${seats})`,
        keepOpen: you,
        run: you ? undefined : () => act(CheatOp.ROOM_KICK, { slot: p.id }),
      };
    });
  };

  const paintMethod = (
    title: string,
    key: string,
    prompt: (terrain: number) => Command['prompt'],
  ): CheatCommand => {
    const materials: CheatCommand[] = PAINTS.map(([name, terrain]) => ({
      id: `map:paint:${key}:${terrain}`,
      title: name,
      keepOpen: true,
      prompt: prompt(terrain),
    }));
    return { id: `map:paint:${key}`, title, submenu: () => materials };
  };

  const paint: CheatCommand = {
    id: 'map:paint',
    title: 'Paint',
    submenu: () => [
      paintMethod('Rectangle', 'rect', rectPrompt),
      paintMethod('Line', 'line', linePrompt),
      paintMethod('From turret', 'turret', turretPrompt),
    ],
  };

  const netValue = (
    id: string,
    title: string,
    value: () => number,
    set: (value: number) => void,
    max: number,
    label: string,
    format: (value: number) => string = String,
  ): CheatCommand => ({
    id,
    title,
    get value() {
      return format(value());
    },
    local: true,
    keepOpen: true,
    prompt: numberPrompt(
      `${label} (0-${max})`,
      0,
      max,
      `enter a number 0-${max}`,
      set,
      () => String(value()),
    ),
  });

  const seedPrompt = (apply: (seed: number) => void): Command['prompt'] =>
    numberPrompt('seed (1-4294967295)', 1, 0xffffffff, 'enter a seed 1-4294967295', apply);

  const rate = (value: number): string => (value === 0 ? 'unlimited' : `${value} kbit/s`);

  const netCommands: CheatCommand[] = [
    {
      id: 'net:conditions',
      title: 'Simulate conditions',
      local: true,
      keepOpen: true,
      checked: () => shape.enabled,
      run: () => setShapeEnabled(!shape.enabled),
    },
    netValue(
      'net:latency',
      'Latency',
      () => shape.latency,
      setLatency,
      SHAPE_MAX.latency,
      'latency ms',
      (v) => `${v} ms`,
    ),
    netValue(
      'net:jitter',
      'Jitter',
      () => shape.jitter,
      setJitter,
      SHAPE_MAX.jitter,
      'jitter ms',
      (v) => `${v} ms`,
    ),
    netValue(
      'net:spike',
      'Latency spike',
      () => shape.spike,
      setSpike,
      SHAPE_MAX.spike,
      'extra latency for two frames',
      (v) => (v === 0 ? 'off' : `+${v} ms`),
    ),
    netValue(
      'net:spike-every',
      'Spike every',
      () => shape.every,
      setSpikeEvery,
      SHAPE_MAX.every,
      'spike period ms, 0 is off',
      (v) => (v === 0 ? 'off' : `${v} ms`),
    ),
    netValue(
      'net:loss',
      'Packet loss',
      () => shape.loss,
      setLoss,
      SHAPE_MAX.loss,
      'packet loss %',
      (v) => `${v}%`,
    ),
    netValue(
      'net:down',
      'Download limit',
      () => shape.down,
      setDownloadLimit,
      SHAPE_MAX.down,
      'download kbit/s, 0 is unlimited',
      rate,
    ),
    netValue(
      'net:up',
      'Upload limit',
      () => shape.up,
      setUploadLimit,
      SHAPE_MAX.up,
      'upload kbit/s, 0 is unlimited',
      rate,
    ),
    {
      id: 'net:prediction',
      title: 'Prediction',
      submenu: () => [
        {
          id: 'net:prediction:client',
          title: 'Client',
          get value() {
            return predictionOverrideName(ctx.predictionOverride());
          },
          recentGroup: true,
          submenu: () => [
            {
              id: 'net:prediction:client:follow',
              title: 'follow the room',
              local: true,
              checked: () => ctx.predictionOverride() === 'follow',
              run: () => ctx.setPredictionOverride('follow'),
            },
            {
              id: 'net:prediction:client:off',
              title: 'off',
              local: true,
              checked: () => ctx.predictionOverride() === 'off',
              run: () => ctx.setPredictionOverride('off'),
            },
            {
              id: 'net:prediction:client:on',
              title: 'on',
              local: true,
              checked: () => ctx.predictionOverride() === 'on',
              run: () => ctx.setPredictionOverride('on'),
            },
          ],
        },
        {
          id: 'net:prediction:room',
          title: 'Room',
          get value() {
            return ctx.roomPredictLocal() ? 'on' : 'off';
          },
          keepOpen: true,
          run: () => ctx.setRoomPredictLocal(!ctx.roomPredictLocal()),
        },
      ],
    },
    { id: 'net:reset', title: 'Reset conditions', local: true, keepOpen: true, run: resetShape },
  ];

  const matchCommands: CheatCommand[] = [
    {
      id: 'match:pause',
      get title() {
        return ctx.paused() ? 'Unpause' : 'Pause';
      },
      keepOpen: true,
      run: () => ctx.setPaused(!ctx.paused()),
    },
    {
      id: 'match:restart',
      title: 'Restart',
      get value() {
        return `seed ${ctx.seed()}`;
      },
      run: () => restart(0),
    },
    { id: 'match:random-seed', title: 'New random seed', run: () => restart(randomSeed()) },
    {
      id: 'match:set-seed',
      title: 'New seed and restart',
      prompt: seedPrompt((seed) => restart(seed)),
    },
    { id: 'match:copy-config', title: 'Copy configuration', local: true, run: () => ctx.copyConfig() },
    {
      id: 'match:import-config',
      title: 'Import configuration',
      local: true,
      prompt: {
        label: 'paste copied configuration JSON',
        submit: (value) => ctx.importConfig(value),
      },
    },
    { id: 'match:next-round', title: 'Next round', run: () => act(CheatOp.MATCH_NEXT_ROUND) },
    { id: 'match:skip-round-hold', title: 'Skip round hold', run: () => act(CheatOp.MATCH_SKIP_ROUND_HOLD) },
  ];

  const mapCommands: CheatCommand[] = [
    {
      id: 'map:adjacent',
      title: 'Adjacent bases',
      checked: adjacent,
      run: () => {
        const on = !adjacent();
        ctx.setAdjacent(on);
        rebuild(CheatOp.MAP_REMAP, +on);
      },
    },
    { id: 'map:rebuild', title: 'Rebuild', run: () => rebuild(CheatOp.MAP_REMAP, +adjacent()) },
    cycle('map:family', 'Family', FAMILIES, mapFamily, (value) => rebuild(CheatOp.MAP_FAMILY, value)),
    cycle('map:symmetry', 'Symmetry', SYMMETRIES, symmetry, (value) =>
      rebuild(CheatOp.MAP_SYMMETRY, value),
    ),
    {
      id: 'map:complexity',
      title: 'Complexity',
      get value() {
        return String(complexity());
      },
      prompt: numberPrompt(
        'complexity (0-100, non-classic maps)',
        0,
        100,
        'enter a complexity 0-100',
        (value) => rebuild(CheatOp.MAP_COMPLEXITY, value),
      ),
    },
    {
      id: 'map:seed',
      title: 'New seed and rebuild',
      prompt: seedPrompt(mapSeed),
    },
    toggle('map:water', 'Water', water, () => rebuild(CheatOp.MAP_WATER, +!water())),
    toggle('map:lava', 'Lava', lava, () => rebuild(CheatOp.MAP_LAVA, +!lava())),
    { id: 'map:clear-dirt', title: 'Clear all dirt', run: () => act(CheatOp.MAP_CLEAR_DIRT) },
    { id: 'map:clear-stains', title: 'Clear stains', run: () => act(CheatOp.MAP_CLEAR_STAINS) },
    {
      id: 'map:clear-entities',
      title: 'Clear shots, mines and debris',
      run: () => act(CheatOp.MAP_CLEAR_ENTITIES),
    },
    { id: 'map:explode', title: 'Explode at x y', prompt: explodePrompt() },
    paint,
  ];

  const ruleCommands: CheatCommand[] = [
    cycle('rules:friendly-fire', 'Friendly fire', FIRE_MODES, friendlyFire, (value) =>
      act(CheatOp.RULE_FRIENDLY_FIRE, { value }),
    ),
    toggle('rules:mines', 'Mines', mines, () => act(CheatOp.RULE_MINES, { value: +!mines() })),
    toggle('rules:mine-hints', 'Mine hints', mineHints, () => act(CheatOp.RULE_MINE_HINTS, { value: +!mineHints() })),
    toggle('rules:homebase-damage', 'Homebase damage', homebaseDamage, () =>
      act(CheatOp.RULE_HOMEBASE_DAMAGE, { value: +!homebaseDamage() }),
    ),
    toggle('rules:proportional-digging', 'Proportional digging', proportional, () => {
      const on = !proportional();
      ctx.setProportional(on);
      act(CheatOp.RULE_PROPORTIONAL_DIGGING, { value: +on });
    }),
    cycle('rules:stains', 'Stains', STAIN_MODES, stain, (value) =>
      act(CheatOp.RULE_STAIN_MODE, { value }),
    ),
    cycle('rules:darkness', 'Darkness', DARKNESS, darkness, (value) =>
      act(CheatOp.RULE_DARKNESS, { value }),
    ),
    {
      id: 'rules:darkness-fov',
      title: 'Darkness fov',
      get value() {
        return String(darknessFov());
      },
      prompt: numberPrompt('fov (degrees)', 1, Infinity, 'enter a width in degrees', (value) =>
        act(CheatOp.RULE_DARKNESS_FOV, { value }),
      ),
    },
    toggle('rules:unlimited-shots', 'Unlimited shots', unlimited, () =>
      act(CheatOp.RULE_UNLIMITED_SHOTS, { value: +!unlimited() }),
    ),
  ];

  const viewCommands: CheatCommand[] = [
    localToggle('view:overview', 'Map overview', () => ctx.overview(), () =>
      ctx.setOverview(!ctx.overview()),
    ),
    localToggle('view:overview-pane', 'Live map pane', () => ctx.overviewPane(), () =>
      ctx.setOverviewPane(!ctx.overviewPane()),
    ),
    localToggle('view:measure', 'Measurement overlay', () => ctx.measure(), () =>
      ctx.setMeasure(!ctx.measure()),
    ),
    localToggle('view:event-log', 'Event log', () => ctx.eventLog(), () =>
      ctx.setEventLog(!ctx.eventLog()),
    ),
    localToggle('view:zoom-panes', 'Zoom out panes', () => ctx.zoomedOut(), () =>
      ctx.setZoomedOut(!ctx.zoomedOut()),
    ),
    {
      id: 'view:zoom-factor',
      title: 'Zoom factor',
      get value() {
        return `x${ctx.zoomFactor()}`;
      },
      local: true,
      prompt: numberPrompt(
        'panes show 2-10 times as much world',
        2,
        10,
        'enter a factor 2-10',
        ctx.setZoomFactor,
        () => String(ctx.zoomFactor()),
      ),
    },
    localToggle('view:tick', 'Show tick', () => ctx.showTick(), () =>
      ctx.setShowTick(!ctx.showTick()),
    ),
    localToggle('view:names', 'Player names', () => ctx.showNames(), () =>
      ctx.setShowNames(!ctx.showNames()),
    ),
    localToggle('view:reveal-darkness', 'Reveal darkness', () => ctx.revealDarkness(), () =>
      ctx.setRevealDarkness(!ctx.revealDarkness()),
    ),
    localToggle('view:integer-zoom', 'Integer zoom', () => ctx.integerScale(), () =>
      ctx.setIntegerScale(!ctx.integerScale()),
    ),
    localToggle('view:grid', 'Tile grid', () => ctx.grid(), () => ctx.setGrid(!ctx.grid())),
    cycle('view:orientation', 'Orientation', ORIENTATION_NAMES, ctx.orientation, ctx.setOrientation, true),
    cycle('view:face-to-face', 'Face-to-face layout', FACE_NAMES, ctx.faceToFace, ctx.setFaceToFace, true),
    cycle('view:touch-controls', 'On-screen controls', TOUCH_NAMES, ctx.touchControls, ctx.setTouchControls, true),
    localToggle('view:fullscreen', 'Fullscreen', () => ctx.fullscreen(), () =>
      ctx.setFullscreen(!ctx.fullscreen()),
    ),
    localToggle('view:sound', 'Sound', () => ctx.sound(), () => ctx.setSound(!ctx.sound())),
    {
      id: 'view:volume',
      title: 'Volume',
      get value() {
        return `${ctx.volume()}%`;
      },
      local: true,
      prompt: numberPrompt(
        'volume (0-100)',
        0,
        100,
        'enter a volume 0-100',
        ctx.setVolume,
        () => String(ctx.volume()),
      ),
    },
    {
      id: 'view:latency',
      title: 'Player latency',
      onlineOnly: true,
      keepOpen: true,
      checked: () => ctx.showLatency(),
      run: () => ctx.setShowLatency(!ctx.showLatency()),
    },
  ];

  const scaleSpeed = (direction: number): void => {
    const next = stepSpeed(ctx.speed(), direction);
    ctx.setSpeed(next);
    if (remote()) ctx.sendCheat(cheat(CheatOp.SIM_SET_SPEED, { value: encodeSpeed(next) }));
  };

  const simCommands: CheatCommand[] = [
    toggle('sim:freeze-bots', 'Freeze bots', () => ctx.botsFrozen(), () => {
      const on = !ctx.botsFrozen();
      ctx.setBotsFrozen(on);
      if (remote()) ctx.sendCheat(cheat(CheatOp.SIM_FREEZE_BOTS, { value: +on }));
    }),
    {
      id: 'sim:show-bot-plans',
      title: 'Show bot plans',
      keepOpen: true,
      checked: () => ctx.botDebug(),
      run: () => {
        const on = !ctx.botDebug();
        ctx.setBotDebug(on);
        if (on) ctx.setShowTick(true);
        if (remote()) ctx.sendCheat(cheat(CheatOp.SIM_BOT_DEBUG, { value: +on }));
      },
    },
    {
      id: 'sim:step-ticks',
      title: 'Step ticks',
      prompt: numberPrompt('ticks (1-600)', 1, 600, 'enter a tick count 1-600', stepTicks),
    },
    {
      id: 'sim:slower',
      title: 'Speed slower',
      keepOpen: true,
      run: () => scaleSpeed(-1),
    },
    {
      id: 'sim:faster',
      title: 'Speed faster',
      keepOpen: true,
      run: () => scaleSpeed(1),
    },
    {
      id: 'sim:speed',
      title: 'Set speed',
      get value() {
        return `${speedText(ctx.speed())}x`;
      },
      prompt: {
        label: `speed multiplier (${MIN_SPEED_TEXT}-${MAX_SPEED}, ratios ok)`,
        initial: () => speedText(ctx.speed()),
        submit: (value) => {
          const speed = parseSpeed(value);
          if (speed === null) {
            return `enter a speed ${MIN_SPEED_TEXT}-${MAX_SPEED} or a ratio`;
          }
          ctx.setSpeed(speed);
          if (remote()) ctx.sendCheat(cheat(CheatOp.SIM_SET_SPEED, { value: encodeSpeed(speed) }));
          return true;
        },
      },
    },
    {
      id: 'sim:save-snapshot',
      title: 'Save snapshot',
      prompt: numberPrompt(
        `slot (1-${SNAPSHOT_SLOTS})`,
        1,
        SNAPSHOT_SLOTS,
        `enter a slot 1-${SNAPSHOT_SLOTS}`,
        (slot) => {
          ctx.saveSnapshot(slot);
          ctx.refreshCheats();
        },
        () => String(nextSnapshotSlot()),
      ),
    },
    {
      id: 'sim:restore-snapshot',
      title: 'Restore snapshot',
      get value() {
        return ctx.snapshots().length > 0 ? undefined : 'none saved';
      },
      submenu: () =>
        ctx.snapshots().map(({ slot, tick }) => ({
          id: `sim:restore-snapshot:${slot}`,
          title: `Slot ${slot} (tick ${tick})`,
          run: () => restoreSnapshot(slot),
        })),
    },
    {
      id: 'sim:clear-snapshots',
      title: 'Clear snapshots',
      checked: () => ctx.snapshots().length > 0,
      run: () => {
        ctx.clearSnapshots();
        ctx.refreshCheats();
      },
    },
  ];

  const commands: CheatCommand[] = [
    category('match', 'Match', () => matchCommands),
    category('tank', 'Tank', () => [
      { id: 'tank:refill-all', title: 'Refill all tanks', run: () => act(CheatOp.TANK_REFILL_ALL) },
      ...Array.from({ length: tanks }, (_, slot) =>
        category(`tank:${slot}`, tankName(slot), () => tankCommands(slot)),
      ),
    ]),
    category('team', 'Team', () =>
      Array.from({ length: teams }, (_, team) =>
        category(`team:${team}`, `Team ${team + 1}`, () => teamCommands(team)),
      ),
    ),
    category('map', 'Map', () => mapCommands),
    category('rules', 'Rules', () => ruleCommands),
    category('view', 'View', () => viewCommands),
    ...(ctx.online() ? [category('net', 'Net', () => netCommands)] : []),
    category('sim', 'Sim', () => simCommands),
    ...(ctx.online() && game() !== null
      ? [category('players', 'Players', playerCommands)]
      : []),
  ];

  const visible = (items: CheatCommand[]): CheatCommand[] =>
    items.flatMap((command) => {
      if (!ctx.online()) return command.onlineOnly === true ? [] : [command];
      if (command.submenu) {
        const submenu = visible(command.submenu() as CheatCommand[]);
        return submenu.length === 0 ? [] : [withLiveText(command, { submenu: () => submenu })];
      }
      return command.local === true || ctx.host() ? [command] : [];
    });
  return visible(commands);
}
