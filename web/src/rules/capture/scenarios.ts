import type { Game } from '../../wasm/pkg/tunneler_wasm.js';
import type { DetailView } from './detail';
import type { MatchRules } from '../../proto/tunneler';
import { Driver } from '../../proto/tunneler';
import { hash } from '../../liquid';
import { Cheat, CheatOp } from '../../proto/tunneler';
import { cheatMessage } from '../../ui/cheats';
import { BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP, DEATH_LIVES, SIM } from '../../wire';

const {
  ticksPerSecond: TICKS_PER_SECOND,
  dosFramesPerSecond: FPS,
  energyMax: ENERGY_MAX,
  shieldMax: SHIELD_MAX,
  shotDamage: SHOT_DAMAGE,
  energyRechargeOwn: ENERGY_RECHARGE_OWN,
  energyDrainIdle: ENERGY_DRAIN_IDLE,
  homebaseGraceTicks: HOMEBASE_GRACE_TICKS,
  homebaseWarnTicks: HOMEBASE_WARN_TICKS,
  homebaseResetTicks: HOMEBASE_RESET_TICKS,
  homebaseDrainTicks: HOMEBASE_DRAIN_TICKS,
  homebaseShieldFloor: HOMEBASE_SHIELD_FLOOR,
  homebaseEnergyFloor: HOMEBASE_ENERGY_FLOOR,
  movePxPerSecond: MOVE_PX_PER_SECOND,
  bulletPxPerDosFrame: BULLET_PX_PER_DOS_FRAME,
  baseRechargeRadius: BASE_RECHARGE_RADIUS,
  baseCampRadius: BASE_CAMP_RADIUS,
} = SIM;
const DEATH_FRAMES = DEATH_LIVES[0];

const FRAME_TICKS = TICKS_PER_SECOND / FPS;
const apply = (game: Game, op: CheatOp, fields: Partial<Cheat>): void =>
  game.apply_cheat(Cheat.encode(cheatMessage(op, fields)).finish());

const cheat = {
  teleport: (game: Game, slot: number, x: number, y: number) =>
    apply(game, CheatOp.TANK_TELEPORT, { slot, x, y }),
  setDir: (game: Game, slot: number, value: number) =>
    apply(game, CheatOp.TANK_SET_DIR, { slot, value }),
  setEnergy: (game: Game, slot: number, value: number) =>
    apply(game, CheatOp.TANK_SET_ENERGY, { slot, value }),
  setShield: (game: Game, slot: number, value: number) =>
    apply(game, CheatOp.TANK_SET_SHIELD, { slot, value }),
  giveMine: (game: Game, slot: number, on: boolean) =>
    apply(game, CheatOp.TANK_GIVE_MINE, { slot, value: +on }),
  setMines: (game: Game, on: boolean) => apply(game, CheatOp.RULE_MINES, { value: +on }),
  setHomebaseDamage: (game: Game, on: boolean) =>
    apply(game, CheatOp.RULE_HOMEBASE_DAMAGE, { value: +on }),
  paintRect: (game: Game, terrain: number, x: number, y: number, width: number, height: number) =>
    apply(game, CheatOp.MAP_PAINT_RECT, { terrain, x, y, width, height }),
  paintLine: (
    game: Game,
    terrain: number,
    x: number,
    y: number,
    endX: number,
    endY: number,
    width: number,
  ) => apply(game, CheatOp.MAP_PAINT_LINE, { terrain, x, y, endX, endY, width }),
};

const seconds = (value: number) => value * TICKS_PER_SECOND;
const framesFor = (ticks: number, ticksPerFrame = FRAME_TICKS) => Math.ceil(ticks / ticksPerFrame);

interface Scenario {
  frames: number;
  fps: number;
  ticksPerFrame: number;
  tanks?: number;
  world?: { w: number; h: number };
  rules?: Partial<MatchRules>;
  config?: {
    teams?: number;
    teamOfTank?: number[];
    colors?: number[];
    drivers?: Driver[];
  };
  overview?: boolean;
  detail: DetailView;
  setup(game: Game): void;
  input(frame: number, slot: number): number;
  inputTick?(frame: number, tick: number, slot: number): number | undefined;
  hold?: { frame: number; count: number };
  keep?: boolean;
  ai?: boolean;
  showBotDebug?: boolean;
  tick?(game: Game, frame: number): void;
}

const detail = (viewW = 20, viewH = 19, tilePx = 16, inputPx = 24): DetailView => ({
  tanks: [0],
  viewW,
  viewH,
  tilePx,
  meterPx: 16,
  inputPx,
  gapPx: 1,
});

function dither(game: Game, x: number, y: number, w: number, h: number): void {
  for (let py = y; py < y + h; py++) {
    for (let px = x; px < x + w; px++) {
      if (hash(px, py) < 0.5) cheat.paintRect(game, 2, px, py, 1, 1);
    }
  }
}

function center(game: Game): { x: number; y: number } {
  return { x: Math.round(game.world_w() / 2), y: Math.round(game.world_h() / 2) };
}

function tunnel(game: Game, half = 40): { x: number; y: number } {
  const c = center(game);
  cheat.paintRect(game, 1, c.x - half, c.y - 12, half * 2, 24);
  dither(game, c.x - half, c.y - 12, half * 2, 24);
  cheat.paintRect(game, 0, c.x - half, c.y - 6, half * 2, 13);
  return c;
}

function room(game: Game, halfW = 24, halfH = 18): { x: number; y: number } {
  const c = center(game);
  cheat.paintRect(game, 1, c.x - halfW, c.y - halfH, halfW * 2, halfH * 2);
  dither(game, c.x - halfW, c.y - halfH, halfW * 2, halfH * 2);
  cheat.paintRect(game, 0, c.x - halfW + 4, c.y - halfH + 4, halfW * 2 - 8, halfH * 2 - 8);
  return c;
}

const movement = detail(40, 37, 8);
const shooting = detail(60, 48, 8);
const shield = detail(20, 19, 16);
shield.tanks = [0, 1];
shield.gapPx = 0;
const lowEnergy = detail(40, 37, 8);
const baseRegen = detail(24, 22, 12);
baseRegen.tanks = [0, 1];
const proboj = detail(76, 71, 4, 0);
const views = detail(76, 71, 4, 0);
views.tanks = [0, 1];
const compare = detail(44, 68, 10, 0);
compare.meterPx = 0;
const mine = detail(40, 37, 8);
const camp = detail(40, 37, 8);
const campCycle = detail(60, 48, 8);
const terrainTour = detail(52, 62, 8);
const debug = detail(60, 48, 8);
debug.tanks = [1];
const probojOverview = detail(144, 72, 4, 0);
probojOverview.meterPx = 0;

const shieldShots = Math.ceil(SHIELD_MAX / SHOT_DAMAGE);
const shieldShotsPerSecond = 2;
const shieldShotGap = FPS / shieldShotsPerSecond;
const shieldDistance = 64;
const shieldTravel = Math.ceil(shieldDistance / BULLET_PX_PER_DOS_FRAME);
const shieldFirstShot = 4;
const shieldVolley = Array.from(
  { length: shieldShots - 1 },
  (_, i) => shieldFirstShot + i * shieldShotGap,
);
const shieldSeventh = shieldVolley[shieldVolley.length - 1] + FPS * 2;
const shieldFrames = shieldSeventh + shieldTravel + DEATH_FRAMES + 2;

const baseRegenTicks = Math.ceil(
  (ENERGY_MAX - HOMEBASE_ENERGY_FLOOR) / (ENERGY_RECHARGE_OWN - ENERGY_DRAIN_IDLE),
);
const baseRegenTicksPerFrame = FRAME_TICKS;
const baseRegenFrames = framesFor(baseRegenTicks, baseRegenTicksPerFrame);

const campBurnStart = HOMEBASE_GRACE_TICKS - HOMEBASE_WARN_TICKS - seconds(1);
const campBurnEnd = HOMEBASE_GRACE_TICKS + HOMEBASE_DRAIN_TICKS + seconds(2);
const campBurnFrames = framesFor(campBurnEnd - campBurnStart);

const campCycleSpeed = 3;
const campCycleTicksPerFrame = FRAME_TICKS * campCycleSpeed;
const campCycleStartOffset = BASE_RECHARGE_RADIUS - 2;
const campCycleExitTicks = Math.ceil(
  ((BASE_CAMP_RADIUS + 1 - campCycleStartOffset) / MOVE_PX_PER_SECOND) * TICKS_PER_SECOND,
);
const campCycleExitFrames =
  framesFor(campCycleExitTicks, campCycleTicksPerFrame) + 1;
const campCycleInsideFrames = framesFor(seconds(2), campCycleTicksPerFrame);
const campCycleQuickFrames = framesFor(
  HOMEBASE_RESET_TICKS - seconds(1),
  campCycleTicksPerFrame,
);
const campCycleLongFrames = framesFor(
  HOMEBASE_RESET_TICKS + seconds(1),
  campCycleTicksPerFrame,
);
const campCycleLeave1 = campCycleInsideFrames;
const campCycleReturn1 = campCycleLeave1 + campCycleQuickFrames;
const campCycleLeave2 = campCycleReturn1 + campCycleInsideFrames;
const campCycleReturn2 = campCycleLeave2 + campCycleLongFrames;
const campCycleFrames = campCycleReturn2 + campCycleInsideFrames;

const terrainRun = 36;
const terrainDriveFrames = framesFor((terrainRun / MOVE_PX_PER_SECOND) * TICKS_PER_SECOND);
const terrainFrames = terrainDriveFrames + Math.ceil(terrainRun / BULLET_PX_PER_DOS_FRAME);

const debugFirstTick = 6_000;
const debugLastTick = 6_300;
const debugTicksPerFrame = 2;
const debugStartTick = debugFirstTick - debugTicksPerFrame;
const debugFrames = (debugLastTick - debugFirstTick) / debugTicksPerFrame + 1;

export const scenarios: Record<string, Scenario> = {
  'move-turn': {
    frames: 96,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    keep: true,
    detail: movement,
    setup(game) {
      const spot = room(game, 20, 20);
      movement.camera = spot;
      cheat.teleport(game, 0, spot.x, spot.y);
      cheat.setDir(game, 0, 2);
    },
    input() {
      return 0;
    },
    inputTick(frame, tick, slot) {
      if (slot !== 0) return 0;
      let at = frame * FRAME_TICKS + tick;
      if (at < 4) return 0;
      at -= 4;
      const spin: [number, number, number][] = [
        [BTN_UP | BTN_RIGHT, 4, 8],
        [BTN_UP, 4, 8],
        [BTN_UP | BTN_LEFT, 4, 8],
        [BTN_LEFT, 4, 8],
        [BTN_DOWN | BTN_LEFT, 4, 8],
        [BTN_DOWN, 4, 8],
        [BTN_DOWN | BTN_RIGHT, 4, 8],
        [BTN_RIGHT, 4, 8],
      ];
      for (const [buttons, press, idle] of spin) {
        if (at < press) return buttons;
        at -= press;
        if (at < idle) return 0;
        at -= idle;
      }
      if (at < 4) return 0;
      at -= 4;
      const legs: [number, number][] = [
        [BTN_UP | BTN_RIGHT, 17],
        [BTN_UP, 12],
        [BTN_UP | BTN_LEFT, 12],
        [BTN_LEFT, 12],
        [BTN_DOWN | BTN_LEFT, 12],
        [BTN_DOWN, 12],
        [BTN_DOWN | BTN_RIGHT, 12],
        [BTN_RIGHT, 12],
      ];
      for (const [buttons, ticks] of legs) {
        if (at < ticks) return buttons;
        at -= ticks;
      }
      if (at < 4) return 0;
      at -= 4;
      if (at < 40) return BTN_RIGHT;
      at -= 40;
      if (at < 40) return BTN_UP;
      at -= 40;
      if (at < 40) return BTN_DOWN | BTN_LEFT;
      at -= 40;
      if (at < 24) return 0;
      at -= 24;
      if (at < 4) return BTN_RIGHT;
      return 0;
    },
  },
  shoot: {
    frames: 44,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    detail: shooting,
    setup(game) {
      const spot = tunnel(game, 70);
      shooting.camera = spot;
      cheat.teleport(game, 0, spot.x - 20, spot.y);
      cheat.setDir(game, 0, 2);
      cheat.setEnergy(game, 0, 60000);
    },
    tick(game) {
      cheat.setEnergy(game, 0, 60000);
    },
    input(frame) {
      return frame >= 4 && frame < 28 ? BTN_FIRE : 0;
    },
  },
  'shield-hits': {
    frames: shieldFrames,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    detail: shield,
    setup(game) {
      const spot = tunnel(game, Math.ceil(shieldDistance / 2) + 6);
      cheat.teleport(game, 0, spot.x - shieldDistance / 2, spot.y);
      cheat.teleport(game, 1, spot.x + shieldDistance / 2, spot.y);
      cheat.setDir(game, 0, 2);
      cheat.setDir(game, 1, 6);
    },
    input(frame, slot) {
      if (slot !== 1) return 0;
      return shieldVolley.includes(frame) || frame === shieldSeventh ? BTN_FIRE : 0;
    },
  },
  'low-energy': {
    frames: 26,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    detail: lowEnergy,
    setup(game) {
      const spot = tunnel(game, 26);
      cheat.teleport(game, 0, spot.x, spot.y);
      cheat.setDir(game, 0, 2);
      cheat.setEnergy(game, 0, 8000);
    },
    input() {
      return 0;
    },
  },
  'base-regen': {
    frames: baseRegenFrames,
    fps: FPS,
    ticksPerFrame: baseRegenTicksPerFrame,
    detail: baseRegen,
    setup(game) {
      const [bx, by] = game.base_centers();
      const offset = Math.floor(BASE_RECHARGE_RADIUS / 2);
      cheat.teleport(game, 0, bx - offset, by);
      cheat.teleport(game, 1, bx + offset, by);
      cheat.setDir(game, 0, 2);
      cheat.setDir(game, 1, 6);
      for (const slot of [0, 1]) {
        cheat.setEnergy(game, slot, HOMEBASE_ENERGY_FLOOR);
        cheat.setShield(game, slot, HOMEBASE_SHIELD_FLOOR);
      }
    },
    input() {
      return 0;
    },
  },
  'proboj-view': {
    frames: 1,
    fps: FPS,
    ticksPerFrame: 0,
    detail: proboj,
    setup(game) {
      const [bx, by] = game.base_centers();
      proboj.camera = { x: bx, y: by };
      cheat.teleport(game, 0, bx, by);
      cheat.setDir(game, 0, 2);
    },
    input() {
      return 0;
    },
  },
  views: {
    frames: 1,
    fps: FPS,
    ticksPerFrame: 0,
    detail: views,
    setup(game) {
      const [ax, ay, bx, by] = game.base_centers();
      cheat.teleport(game, 0, ax, ay);
      cheat.teleport(game, 1, bx, by);
      cheat.setDir(game, 0, 2);
      cheat.setDir(game, 1, 6);
    },
    input() {
      return 0;
    },
  },
  'speed-compare': {
    frames: 54,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    tanks: 4,
    detail: compare,
    setup(game) {
      const x = 500;
      const y = 200;
      cheat.paintRect(game, 1, x - 6, y - 52, 52, 80);
      dither(game, x - 6, y - 52, 52, 80);
      cheat.paintLine(game, 0, x, y - 44, x + 36, y - 8, 7);
      cheat.paintRect(game, 0, x - 3, y - 3, 44, 7);
      cheat.paintRect(game, 0, x - 3, y + 5, 7, 7);
      cheat.paintRect(game, 0, x - 3, y + 13, 7, 7);
      compare.camera = { x: x + 18, y: y - 14 };
      cheat.teleport(game, 0, x, y - 44);
      cheat.teleport(game, 1, x, y);
      cheat.teleport(game, 2, x, y + 8);
      cheat.teleport(game, 3, x, y + 16);
      cheat.setDir(game, 0, 3);
      cheat.setDir(game, 1, 2);
      cheat.setDir(game, 2, 2);
      cheat.setDir(game, 3, 2);
    },
    input(frame, slot) {
      if (frame >= 36) return 0;
      if (slot === 0) return BTN_DOWN | BTN_RIGHT;
      if (slot === 2) return BTN_RIGHT | BTN_FIRE;
      return BTN_RIGHT;
    },
  },
  'camp-burn': {
    frames: campBurnFrames,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    detail: camp,
    setup(game) {
      const [bx, by] = game.base_centers();
      cheat.setHomebaseDamage(game, true);
      cheat.teleport(game, 0, bx, by);
      cheat.setDir(game, 0, 0);
      const idle = new Uint8Array(2);
      for (let i = 0; i < campBurnStart; i++) game.step_inputs(idle);
    },
    input() {
      return 0;
    },
  },
  'camp-cycle': {
    frames: campCycleFrames,
    fps: FPS,
    ticksPerFrame: campCycleTicksPerFrame,
    detail: campCycle,
    setup(game) {
      const [bx, by] = game.base_centers();
      cheat.setHomebaseDamage(game, true);
      cheat.paintRect(game, 0, bx - 3, by - 40, 7, 23);
      cheat.teleport(game, 0, bx, by - campCycleStartOffset);
      cheat.setDir(game, 0, 0);
      const idle = new Uint8Array(2);
      for (let i = 0; i < HOMEBASE_GRACE_TICKS; i++) game.step_inputs(idle);
      cheat.setEnergy(game, 0, ENERGY_MAX);
      cheat.setShield(game, 0, SHIELD_MAX);
      campCycle.camera = { x: bx, y: by - 5 };
    },
    input(frame, slot) {
      if (slot !== 0) return 0;
      if (frame >= campCycleLeave1 && frame < campCycleLeave1 + campCycleExitFrames) {
        return BTN_UP;
      }
      if (frame >= campCycleReturn1 && frame < campCycleReturn1 + campCycleExitFrames) {
        return BTN_DOWN;
      }
      if (frame >= campCycleLeave2 && frame < campCycleLeave2 + campCycleExitFrames) {
        return BTN_UP;
      }
      if (frame >= campCycleReturn2 && frame < campCycleReturn2 + campCycleExitFrames) {
        return BTN_DOWN;
      }
      return 0;
    },
    tick(game, frame) {
      if (frame === campCycleLeave1 - 1 || frame === campCycleLeave2 - 1) cheat.setDir(game, 0, 0);
      if (frame === campCycleReturn1 - 1 || frame === campCycleReturn2 - 1) {
        cheat.setDir(game, 0, 4);
      }
    },
  },
  'mine-blast': {
    frames: 106,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    detail: mine,
    setup(game) {
      const spot = tunnel(game, 30);
      mine.camera = spot;
      cheat.setMines(game, true);
      cheat.giveMine(game, 0, true);
      cheat.teleport(game, 0, spot.x, spot.y);
      cheat.setDir(game, 0, 2);
    },
    input(frame) {
      if (frame >= 11 && frame < 21) return BTN_LEFT;
      if (frame >= 83 && frame < 92) return BTN_RIGHT;
      return 0;
    },
    inputTick(frame, tick, slot) {
      return slot === 0 && frame === 10 && tick === 3 ? BTN_FIRE : undefined;
    },
    hold: { frame: 10, count: 6 },
  },
  'terrain-tour': {
    frames: terrainFrames,
    fps: FPS,
    ticksPerFrame: FRAME_TICKS,
    tanks: 5,
    detail: terrainTour,
    setup(game) {
      const c = center(game);
      const x = c.x - 10;
      const y = c.y - 20;
      cheat.paintRect(game, 1, x - 10, y - 13, 56, 66);
      dither(game, x - 10, y - 13, 56, 66);
      cheat.paintRect(game, 0, x - 4, y - 7, 44, 54);
      cheat.paintRect(game, 1, x + 12, y + 7, 24, 7);
      dither(game, x + 12, y + 7, 24, 7);
      cheat.paintRect(game, 3, x + 12, y + 17, 24, 7);
      cheat.paintRect(game, 6, x + 12, y + 27, 24, 7);
      cheat.paintRect(game, 9, x + 12, y + 37, 24, 7);
      terrainTour.camera = { x: x + 18, y: y + 20 };
      cheat.teleport(game, 1, x, y);
      cheat.teleport(game, 2, x, y + 10);
      cheat.teleport(game, 3, x, y + 20);
      cheat.teleport(game, 4, x, y + 30);
      cheat.teleport(game, 0, x, y + 40);
      for (let i = 0; i < 5; i++) cheat.setDir(game, i, 2);
    },
    input(frame) {
      return frame < terrainDriveFrames ? BTN_RIGHT | BTN_FIRE : 0;
    },
  },
  'debug-overlay': {
    frames: debugFrames,
    fps: TICKS_PER_SECOND / debugTicksPerFrame,
    ticksPerFrame: debugTicksPerFrame,
    detail: debug,
    world: { w: 1024, h: 512 },
    rules: {
      seed: 8,
      mapFamily: 1,
      complexity: 40,
      respawnsPerTeam: 2,
      friendlyFire: 1,
      mineSecrecy: true,
      darknessFov: 150,
    },
    config: {
      teams: 2,
      teamOfTank: [1, 0],
      colors: [255, 255],
      drivers: [Driver.DRIVER_HUMAN, Driver.DRIVER_GOODBOY],
    },
    ai: true,
    showBotDebug: true,
    setup(game) {
      for (let i = 0; i < debugStartTick; i++) {
        game.run_bots();
        game.step();
      }
    },
    input() {
      return 0;
    },
  },
  'proboj-overview': {
    frames: 1,
    fps: FPS,
    ticksPerFrame: 0,
    world: { w: 768, h: 384 },
    rules: { mapFamily: 1, complexity: 25 },
    overview: true,
    detail: probojOverview,
    setup(game) {
      const [bx, by] = game.base_centers();
      cheat.teleport(game, 0, bx, by);
      cheat.setDir(game, 0, 2);
    },
    input() {
      return 0;
    },
  },
};
