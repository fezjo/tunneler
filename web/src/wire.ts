import init, { layout, type Game } from './wasm/pkg/tunneler_wasm.js';

await init();

const wire: {
  buttons: Record<'up' | 'down' | 'left' | 'right' | 'fire', number>;
  tank: Record<'x' | 'y' | 'dir' | 'team' | 'alive' | 'energy' | 'shield', number>;
  tankStride: number;
  stats: string[];
  terrain: Record<
    | 'empty'
    | 'dirtLight'
    | 'dirtDark'
    | 'rock'
    | 'border'
    | 'waterPuddle'
    | 'waterLake'
    | 'waterRiver'
    | 'lavaPuddle'
    | 'lavaLake'
    | 'lavaRiver',
    number
  >;
  baseCode: number;
  solid: number[];
  deathLives: number[];
  sim: Record<
    | 'ticksPerSecond'
    | 'dosFramesPerSecond'
    | 'energyMax'
    | 'shieldMax'
    | 'shotDamage'
    | 'energyRechargeOwn'
    | 'energyDrainIdle'
    | 'homebaseGraceTicks'
    | 'homebaseWarnTicks'
    | 'homebaseResetTicks'
    | 'homebaseDrainTicks'
    | 'homebaseShieldFloor'
    | 'homebaseEnergyFloor'
    | 'movePxPerSecond'
    | 'bulletPxPerDosFrame'
    | 'baseRechargeRadius'
    | 'baseCampRadius'
    | 'maxShots'
    | 'subpixel'
    | 'impactFragments'
    | 'impactLife'
    | 'maxTanks'
    | 'minSpeed'
    | 'maxSpeed'
    | 'speedScale'
    | 'autoColor'
    | 'latencyUnknown'
    | 'maxName'
    | 'roundHoldTicks'
    | 'mineSize'
    | 'baseHalf',
    number
  >;
} = JSON.parse(layout());

export const BTN_UP = wire.buttons.up;
export const BTN_DOWN = wire.buttons.down;
export const BTN_LEFT = wire.buttons.left;
export const BTN_RIGHT = wire.buttons.right;
export const BTN_FIRE = wire.buttons.fire;

export const TANK_STRIDE = wire.tankStride;
export const TANK_X = wire.tank.x;
export const TANK_Y = wire.tank.y;
export const TANK_DIR = wire.tank.dir;
export const TANK_TEAM = wire.tank.team;
export const TANK_ALIVE = wire.tank.alive;
export const TANK_ENERGY = wire.tank.energy;
export const TANK_SHIELD = wire.tank.shield;

export const STAT_NAMES = wire.stats;
export const STAT_SHOTS = wire.stats.indexOf('shots');
export const TERRAIN = wire.terrain;
export const BASE_CODE = wire.baseCode;
export const SOLID = new Set(wire.solid);
export const DEATH_LIVES = wire.deathLives;
export const SIM = wire.sim;

export function matchState(game: Pick<Game, 'match_state'>): {
  round: number;
  over: boolean;
  wins: number[];
} {
  const [round, over, ...wins] = game.match_state();
  return { round, over: over !== 0, wins };
}
