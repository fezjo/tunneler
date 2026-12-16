import { INTERP_DELAY_TICKS } from './interp';
import {
  setDownloadLimit,
  setJitter,
  setLatency,
  setLoss,
  setShapeEnabled,
  setSpike,
  setSpikeEvery,
  setUploadLimit,
  shape,
} from './net/shape';
import { CheatOp } from './proto/tunneler';
import { rulesOf } from './rules';
import { cheatMessage } from './ui/cheats';
import { BTN_RIGHT, BTN_UP, SOLID, TANK_ALIVE, TANK_DIR, TANK_STRIDE, TANK_X, TANK_Y } from './wire';
import type { PredictionSetting } from './ui/settings';
import type { Client } from './client';
import type { TankPose } from './interp';
import type { Viewport } from './layout';
import type { Game } from './wasm/pkg/tunneler_wasm.js';

const debugTicks = new Map<number, number[]>();

export function recordDebugTick(c: Client, game: Game): void {
  if (!c.debugging) return;
  const tick = game.tick();
  debugTicks.set(tick, Array.from(game.tank_data()));
  for (const key of debugTicks.keys()) {
    if (key < tick - 512) debugTicks.delete(key);
  }
}

function remoteDebug(c: Client): unknown {
  return {
    delay: INTERP_DELAY_TICKS,
    remote: c.state.game ? c.interp.pose(0, performance.now()) : null,
    confirmed: c.state.game ? Array.from(c.state.game.tank_draw_positions()) : null,
  };
}

function predictionInfo(c: Client): unknown {
  const game = c.state.game;
  if (!game) return null;
  const slots = c.localSlots();
  const local = (sim: Game): Int32Array[] =>
    slots.map((slot) => sim.tank_data().slice(slot * TANK_STRIDE, (slot + 1) * TANK_STRIDE));
  return {
    tick: game.tick(),
    predictedTick: c.match.sim.copy?.tick() ?? null,
    predicting: c.match.sim.copy !== null,
    override: c.predictionOverride(),
    roomPredict: c.roomPredictLocal(),
    remoteInterp: c.match.remoteInterp(),
    lead: c.match.sim.leadTicks(),
    lag: slots.map((slot) => game.lag_ticks(slot)),
    confirmed: local(game),
    predicted: c.match.sim.copy ? local(c.match.sim.copy) : null,
    allConfirmed: Array.from(game.tank_data()),
    allPredicted: c.match.sim.copy ? Array.from(c.match.sim.copy.tank_data()) : null,
    anchors: c.match.sim.clock.anchors,
    corrections: c.match.sim.clock.corrections,
    remote: remoteDebug(c),
  };
}

function terrainAt(c: Client, x: number, y: number): number {
  const game = c.state.game;
  if (!game) return -1;
  const view = c.match.predictedGame(game);
  const terrain = view.terrain();
  const at = Math.round(y) * view.world_w() + Math.round(x);
  return at >= 0 && at < terrain.length ? terrain[at] : -1;
}

type DrawTank = (
  tanks: Int32Array,
  t: number,
  camX: number,
  camY: number,
  vp: Viewport,
  own: boolean,
  override: unknown,
  pose: TankPose | null,
) => void;

/// While `__watchPanes` or `__watchFloats` is set, records each tank the
/// renderer draws in `__panes`, those drawn inside solid terrain in `__floats`
/// and every pane's camera in `__cameras`.
function watchDrawnTanks(c: Client): void {
  const w = window as unknown as Record<string, unknown>;
  const record = (name: string, limit: number, entry: unknown): void => {
    const log = (w[name] ??= []) as unknown[];
    if (log.length < limit) log.push(entry);
  };
  const renderer = c.renderer as unknown as { drawTank: DrawTank; tick: number };
  let lastCamera = '';
  const draw = renderer.drawTank;
  renderer.drawTank = (tanks, t, camX, camY, vp, own, override, pose) => {
    const x = tanks[t + TANK_X];
    const y = tanks[t + TANK_Y];
    const drawnAt = pose === null ? null : { x: pose.x, y: pose.y };
    if (w.__watchPanes === true) {
      const interpolated = pose?.interpolated;
      record('__panes', 2000, {
        pane: vp.tank,
        paneTank: vp.tank,
        tank: t / TANK_STRIDE,
        x,
        y,
        camX,
        camY,
        pose: pose && { ...drawnAt, interpolated },
      });
    }
    if (w.__watchFloats === true) {
      const camera = `${camX},${camY}`;
      if (camera !== lastCamera) record('__cameras', 500, { x: camX, y: camY });
      lastCamera = camera;
      const alive = pose === null ? tanks[t + TANK_ALIVE] !== 0 : pose.alive;
      const code = alive ? terrainAt(c, pose?.x ?? x, pose?.y ?? y) : -1;
      if (SOLID.has(code)) {
        record('__floats', 200, { tick: renderer.tick, tank: t / TANK_STRIDE, x: pose?.x ?? x, y: pose?.y ?? y, code, pose: drawnAt });
      }
    }
    draw.call(renderer, tanks, t, camX, camY, vp, own, override, pose);
  };
}

export function installDebugHooks(c: Client): void {
  const w = window as unknown as Record<string, unknown>;
  w.__confirmed = () => c.state.game;
  w.__rules = () => (c.state.game === null ? null : rulesOf(c.state.game));
  w.__wire = {
    tankStride: TANK_STRIDE,
    x: TANK_X,
    y: TANK_Y,
    dir: TANK_DIR,
    solid: [...SOLID],
    buttons: { up: BTN_UP, right: BTN_RIGHT },
  };
  w.__xy = (tank: ArrayLike<number> | null) => (tank ? [tank[TANK_X], tank[TANK_Y]] : null);
  if (!c.debugging) return;
  w.__prediction = () => predictionInfo(c);
  w.__state = () => {
    const game = c.state.game;
    if (!game) return null;
    return {
      tick: game.tick(),
      slots: c.localSlots(),
      tanks: Array.from(game.tank_data()),
      predictedTick: c.match.predictedTick(),
      predicted: c.match.predictedTanks(),
    };
  };
  w.__tankAt = (tick: number) => debugTicks.get(tick) ?? null;
  w.__latency = () => c.session?.latency.latencyLabels() ?? null;
  w.__netShape = () => ({ ...shape });
  w.__terrainAt = (x: number, y: number) => terrainAt(c, x, y);
  watchDrawnTanks(c);
  w.__setup = (options: Record<string, unknown>) => {
    const net = (options.shape as Record<string, unknown> | undefined) ?? options;
    if (typeof options.predict === 'string') {
      c.setPredictionOverride(options.predict as PredictionSetting);
    }
    const shaped = ['enabled', 'latency', 'jitter', 'loss', 'down', 'up', 'spike', 'every'];
    if (shaped.some((key) => net[key] !== undefined)) {
      setShapeEnabled(net.enabled !== false);
    }
    if (net.latency !== undefined) setLatency(Number(net.latency));
    if (net.jitter !== undefined) setJitter(Number(net.jitter));
    if (net.spike !== undefined) setSpike(Number(net.spike));
    if (net.every !== undefined) setSpikeEvery(Number(net.every));
    if (net.loss !== undefined) setLoss(Number(net.loss));
    if (net.down !== undefined) setDownloadLimit(Number(net.down));
    if (net.up !== undefined) setUploadLimit(Number(net.up));
    const cheats = c.cheatContext();
    if (options.speed !== undefined) cheats.setSpeed(Number(options.speed));
    if (options.paused !== undefined) cheats.setPaused(Boolean(options.paused));
    if (options.seed !== undefined) cheats.setSeed(Number(options.seed));
    if (options.botsFrozen !== undefined) cheats.setBotsFrozen(Boolean(options.botsFrozen));
    if (options.botDebug !== undefined) cheats.setBotDebug(Boolean(options.botDebug));
    if (options.stepTicks !== undefined) cheats.stepTicks(Number(options.stepTicks));
    if (options.emptyMap === true && c.state.game && c.session?.isHost) {
      const world = c.state.game;
      c.net?.sendCheat(
        cheatMessage(CheatOp.MAP_PAINT_RECT, {
          terrain: 0,
          x: 0,
          y: 0,
          width: world.world_w(),
          height: world.world_h(),
        }),
      );
    }
    return {
      predict: c.predictionOverride(),
      shape: { ...shape },
      speed: c.speed,
      paused: cheats.paused(),
      seed: cheats.seed(),
      botsFrozen: cheats.botsFrozen(),
      botDebug: cheats.botDebug(),
    };
  };
  w.__room = () => ({
    state: c.session?.lobbyState,
    kind: c.roomKind(),
    room: c.net?.room,
    you: c.net?.you,
  });
}
