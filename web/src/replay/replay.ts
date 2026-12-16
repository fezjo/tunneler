import { TICKS_PER_SECOND } from '../clock.ts';
import { matchState, STAT_NAMES, STAT_SHOTS, TANK_ALIVE, TANK_ENERGY, TANK_SHIELD, TANK_STRIDE, TANK_TEAM, TANK_X, TANK_Y } from '../wire.ts';
import type { Game } from '../wasm/pkg/tunneler_wasm.js';

const TICK = TICKS_PER_SECOND;
const STREAK_SECONDS = 5;
const CLOSE_RANGE = 12;
const FIRE_RANGE = 64;
const DISENGAGE_RANGE = 80;
const BEFORE_SECONDS = 3;
const AFTER_SECONDS = 2;
const MIN_SECONDS = 5;
const MAX_SECONDS = 15;
const BRAVE_THRESHOLD = 0.35;
const LOW_SHIELD = 0.25;
const MULTI_KILLS = ['', '', 'DOUBLE KILL', 'TRIPLE KILL', 'QUAD KILL', 'ACE'];

export interface Kill {
  tick: number;
  killer: number;
  victim: number;
  fightTick: number;
  brave: number;
  lastAlive: boolean;
  lastStanding: boolean;
  mine: boolean;
  alive: boolean;
  shield: number;
  range: number;
}

type BadgeKind =
  | 'multi'
  | 'brave'
  | 'clutch'
  | 'mine'
  | 'low'
  | 'first'
  | 'revenge'
  | 'range'
  | 'final'
  | 'best';

interface ReplayBadge {
  label: string;
  kind: BadgeKind;
}

export interface ReplayClip {
  config: Uint8Array;
  keyframeTick: number;
  keyframe: Uint8Array;
  inputs: number[];
  resyncs: { tick: number; state: Uint8Array }[];
  tanks: number;
  startTick: number;
  endTick: number;
  focus: number;
  badges: ReplayBadge[];
  score: number;
  directMask: number;
}

interface Engagement {
  tick: number;
  aShield: number;
  aEnergy: number;
  bShield: number;
  bEnergy: number;
}

export interface Keyframe {
  tick: number;
  state: Uint8Array;
  inputStart: number;
  sync: boolean;
}

export interface RoundLog {
  keyTick: number;
  keyState: Uint8Array;
  keyframes: Keyframe[];
  config: Uint8Array;
  round: number;
  tanks: number;
  inputs: number[];
  kills: Kill[];
  lastTick: number;
  decided: boolean;
  teams: number[];
  prevShots: number[];
  prevTanks: Int32Array;
  directMask: number;
  eventCursor: number;
  sawRoundStart: boolean;
  pairs: Map<number, Engagement>;
  shieldMax: number;
  energyMax: number;
}

/// A state blob is larger than a whole round's inputs, so seek checkpoints stay
/// far apart: ten seconds of re-simulation at most.
const KEYFRAME_TICKS = 10 * TICKS_PER_SECOND;

function stat(stats: Int32Array, tank: number, field: number): number {
  return stats[tank * STAT_NAMES.length + field];
}

function tank(tanks: Int32Array, slot: number, field: number): number {
  return tanks[slot * TANK_STRIDE + field];
}

function padInputs(log: RoundLog, tick: number): void {
  if (tick <= log.lastTick) return;
  for (let i = 0; i < (tick - log.lastTick) * log.tanks; i++) log.inputs.push(0);
  log.lastTick = tick;
}

function makeLog(game: Game): RoundLog {
  const tanks = game.tank_data();
  const stats = game.stats();
  const events = game.kill_events();
  const count = tanks.length / TANK_STRIDE;
  const teams: number[] = [];
  const prevShots: number[] = [];
  for (let i = 0; i < count; i++) {
    teams.push(tank(tanks, i, TANK_TEAM));
    prevShots.push(stat(stats, i, STAT_SHOTS));
  }
  return {
    keyTick: game.tick(),
    keyState: game.save_state(),
    keyframes: [],
    config: game.config_bytes(),
    round: matchState(game).round,
    tanks: count,
    inputs: [],
    kills: [],
    lastTick: game.tick(),
    decided: false,
    teams,
    prevShots,
    prevTanks: tanks,
    directMask: game.bot_mask(),
    eventCursor: events.length,
    sawRoundStart: game.kills_this_round() === 0,
    pairs: new Map(),
    shieldMax: game.shield_max(),
    energyMax: game.energy_max(),
  };
}

function powerGap(
  killerShield: number,
  killerEnergy: number,
  victimShield: number,
  victimEnergy: number,
  shieldMax: number,
  energyMax: number,
): number {
  const shield = Math.max(0, victimShield - killerShield) / shieldMax;
  const energy = Math.max(0, victimEnergy - killerEnergy) / energyMax;
  return 0.7 * shield + 0.3 * energy;
}

function pairGap(pair: Engagement, killer: number, victim: number, log: RoundLog): number {
  const killerA = killer < victim;
  return powerGap(
    killerA ? pair.aShield : pair.bShield,
    killerA ? pair.aEnergy : pair.bEnergy,
    killerA ? pair.bShield : pair.aShield,
    killerA ? pair.bEnergy : pair.aEnergy,
    log.shieldMax,
    log.energyMax,
  );
}

export class ReplayRecorder {
  onRound: ((log: RoundLog) => void) | null = null;
  private current: RoundLog | null = null;
  private latest: RoundLog | null = null;

  reset(game: Game): void {
    this.flush();
    this.latest = null;
    const over = matchState(game).over;
    this.current = game.round_end() > 0 || over ? null : makeLog(game);
  }

  jump(game: Game): void {
    const log = this.current;
    if (!log) return;
    const state = matchState(game);
    const tick = game.tick();
    if (game.round_end() > 0 || state.over) {
      padInputs(log, tick);
      this.complete(log);
      return;
    }
    if (state.round !== log.round || tick < log.lastTick) {
      this.complete(log);
      this.current = makeLog(game);
      return;
    }
    if (log.decided) return;
    padInputs(log, tick);
    log.eventCursor = game.kill_events().length;
    const stats = game.stats();
    for (let i = 0; i < log.tanks; i++) log.prevShots[i] = stat(stats, i, STAT_SHOTS);
    log.prevTanks = game.tank_data();
    log.pairs.clear();
    log.keyframes.push({
      tick,
      state: game.save_state(),
      inputStart: log.inputs.length,
      sync: true,
    });
  }

  /// Closes the round in progress, for a history entry even when the player
  /// quits before the round ends.
  flush(): void {
    if (this.current && this.current !== this.latest) this.complete(this.current);
  }

  clear(): void {
    this.current = null;
    this.latest = null;
  }

  observe(game: Game): void {
    const { round, over } = matchState(game);
    const end = game.round_end();
    const log = this.current;
    if (!log) {
      if (!over && end === 0) this.current = makeLog(game);
      return;
    }
    if (end === 0 && round !== log.round) {
      this.complete(log);
      this.current = over ? null : makeLog(game);
      return;
    }

    for (const buttons of game.inputs()) log.inputs.push(buttons);
    log.lastTick = game.tick();
    if (!log.decided) {
      const key = log.keyframes.length > 0 ? log.keyframes[log.keyframes.length - 1].tick : log.keyTick;
      if (game.tick() - key >= KEYFRAME_TICKS) {
        log.keyframes.push({
          tick: game.tick(),
          state: game.save_state(),
          inputStart: log.inputs.length,
          sync: false,
        });
      }
      this.detectKills(game, log);
      if (end > 0) this.complete(log);
    }

    if (over && end === 0) {
      this.complete(log);
      this.current = null;
    }
  }

  private complete(log: RoundLog): void {
    log.decided = true;
    if (this.latest === log) return;
    this.latest = log;
    this.onRound?.(log);
  }

  best(): ReplayClip | null {
    return chooseHighlight(this.latest ?? this.current);
  }

  private detectKills(game: Game, log: RoundLog): void {
    const stats = game.stats();
    const tanks = game.tank_data();
    const prev = log.prevTanks;
    const events = game.kill_events();
    const count = log.tanks;
    const fired: boolean[] = [];
    for (let i = 0; i < count; i++) {
      fired.push(stat(stats, i, STAT_SHOTS) > log.prevShots[i]);
    }
    const teamSizes: number[] = [];
    for (const team of log.teams) teamSizes[team] = (teamSizes[team] ?? 0) + 1;

    for (let a = 0; a < count; a++) {
      for (let b = a + 1; b < count; b++) {
        const key = a * count + b;
        if (
          tank(prev, a, TANK_ALIVE) === 0 ||
          tank(prev, b, TANK_ALIVE) === 0 ||
          log.teams[a] === log.teams[b]
        ) {
          log.pairs.delete(key);
          continue;
        }
        const dx = tank(prev, a, TANK_X) - tank(prev, b, TANK_X);
        const dy = tank(prev, a, TANK_Y) - tank(prev, b, TANK_Y);
        const d2 = dx * dx + dy * dy;
        if (d2 > DISENGAGE_RANGE * DISENGAGE_RANGE) {
          log.pairs.delete(key);
          continue;
        }
        if (log.pairs.has(key)) continue;
        if (d2 > CLOSE_RANGE * CLOSE_RANGE) {
          if (d2 > FIRE_RANGE * FIRE_RANGE || (!fired[a] && !fired[b])) continue;
        }
        log.pairs.set(key, {
          tick: game.tick(),
          aShield: tank(prev, a, TANK_SHIELD),
          aEnergy: tank(prev, a, TANK_ENERGY),
          bShield: tank(prev, b, TANK_SHIELD),
          bEnergy: tank(prev, b, TANK_ENERGY),
        });
      }
    }

    for (let e = log.eventCursor; e + 3 < events.length; e += 4) {
      const tick = events[e];
      const killer = events[e + 1];
      const victim = events[e + 2];
      const mine = events[e + 3] !== 0;
      const pair = log.pairs.get(
        killer < victim ? killer * count + victim : victim * count + killer,
      );
      const alive = tank(tanks, killer, TANK_ALIVE) !== 0;
      let mates = 0;
      let foes = 0;
      for (let j = 0; j < count; j++) {
        if (j === killer || tank(tanks, j, TANK_ALIVE) === 0) continue;
        if (log.teams[j] === log.teams[killer]) mates += 1;
        else foes += 1;
      }
      const dx = tank(prev, killer, TANK_X) - tank(prev, victim, TANK_X);
      const dy = tank(prev, killer, TANK_Y) - tank(prev, victim, TANK_Y);
      log.kills.push({
        tick,
        killer,
        victim,
        fightTick: pair?.tick ?? tick,
        brave: pair && !mine ? pairGap(pair, killer, victim, log) : 0,
        lastAlive:
          alive &&
          mates === 0 &&
          foes > 0 &&
          (teamSizes[log.teams[killer]] ?? 0) > 1 &&
          !game.respawn_pending(log.teams[killer]),
        lastStanding: alive && mates === 0 && foes === 0 && game.round_end() > 0,
        mine,
        alive,
        shield: tank(tanks, killer, TANK_SHIELD),
        range: Math.round(Math.hypot(dx, dy)),
      });
    }
    log.eventCursor = events.length;

    for (let i = 0; i < count; i++) log.prevShots[i] = stat(stats, i, STAT_SHOTS);
    log.prevTanks = tanks;
  }
}

export function applyRecorded(game: Game, inputs: ArrayLike<number>, directMask: number): void {
  for (let slot = 0; slot < inputs.length; slot++) {
    if ((directMask >>> slot) & 1) game.set_input_direct(slot, inputs[slot]);
    else game.set_input(slot, inputs[slot]);
  }
}

export function chooseHighlight(log: RoundLog | null): ReplayClip | null {
  if (!log || log.kills.length === 0) return null;

  const chains: Kill[][] = [];
  const open = new Map<number, Kill[]>();
  for (const kill of log.kills) {
    const chain = open.get(kill.killer);
    if (chain && kill.tick - chain[chain.length - 1].tick <= STREAK_SECONDS * TICK) {
      chain.push(kill);
    } else {
      const next = [kill];
      chains.push(next);
      open.set(kill.killer, next);
    }
  }

  const finalKill = log.kills[log.kills.length - 1];
  let best: { chain: Kill[]; score: number; start: number; end: number } | null = null;
  for (const chain of chains) {
    const first = chain[0];
    const last = chain[chain.length - 1];
    const fightTick = Math.min(...chain.map((kill) => kill.fightTick));
    let start = Math.max(
      log.keyTick,
      Math.min(first.tick - BEFORE_SECONDS * TICK, fightTick - TICK),
    );
    let end = Math.min(log.lastTick, last.tick + AFTER_SECONDS * TICK);
    if (end - start < MIN_SECONDS * TICK) {
      start = Math.max(log.keyTick, end - MIN_SECONDS * TICK);
      end = Math.min(log.lastTick, start + MIN_SECONDS * TICK);
    }
    if (end - start > MAX_SECONDS * TICK) start = end - MAX_SECONDS * TICK;
    if (end <= start) continue;
    const kept = chain.filter((kill) => kill.tick >= start && kill.tick <= end);
    if (kept.length === 0) continue;
    const brave = Math.max(...kept.map((kill) => kill.brave));
    const lastStanding = kept.some((kill) => kill.lastStanding);
    const lastAlive = kept.some((kill) => kill.lastAlive);
    const score =
      kept.length * 3 +
      brave * 6 +
      (lastStanding ? 2 : 0) +
      (lastAlive ? 2 : 0) +
      (kept[kept.length - 1] === finalKill ? 2 : 0);
    if (!best || score > best.score || (score === best.score && end > best.end)) {
      best = { chain: kept, score, start, end };
    }
  }
  if (!best) return null;

  const { chain, start, end } = best;
  const frames: Keyframe[] = [
    { tick: log.keyTick, state: log.keyState, inputStart: 0, sync: false },
    ...log.keyframes,
  ];
  let frame = frames[0];
  for (const next of frames) {
    if (next.tick > start) break;
    frame = next;
  }
  const resyncs = log.keyframes
    .filter((key) => key.sync && key.tick > frame.tick && key.tick <= end)
    .map((key) => ({ tick: key.tick, state: key.state }));

  return {
    config: log.config,
    keyframeTick: frame.tick,
    keyframe: frame.state,
    inputs: log.inputs.slice(frame.inputStart),
    resyncs,
    tanks: log.tanks,
    startTick: Math.max(start, frame.tick),
    endTick: end,
    focus: chain[0].mine ? chain[0].victim : chain[0].killer,
    badges: badgesFor(chain, log, finalKill),
    score: best.score,
    directMask: log.directMask,
  };
}

function multiKill(kills: number): string | null {
  if (kills < 2) return null;
  return MULTI_KILLS[kills] ?? `MULTI KILL \u00d7${kills}`;
}

function hasRevenge(chain: Kill[], kills: Kill[]): boolean {
  return chain.some((kill) =>
    kills.some(
      (earlier) =>
        earlier.tick < kill.tick &&
        earlier.killer === kill.victim &&
        earlier.victim === kill.killer,
    ),
  );
}

function badgesFor(chain: Kill[], log: RoundLog, finalKill: Kill): ReplayBadge[] {
  const badges: ReplayBadge[] = [];
  const multi = multiKill(chain.length);
  if (multi) badges.push({ label: multi, kind: 'multi' });
  if (chain.some((kill) => kill.brave >= BRAVE_THRESHOLD)) {
    badges.push({ label: 'TURNAROUND', kind: 'brave' });
  }
  if (chain.some((kill) => kill.lastStanding)) {
    badges.push({ label: 'LAST TANK STANDING', kind: 'clutch' });
  } else if (chain.some((kill) => kill.lastAlive)) {
    badges.push({ label: 'CLUTCH', kind: 'clutch' });
  }
  if (chain.some((kill) => kill.mine)) badges.push({ label: 'MINE KILL', kind: 'mine' });
  if (chain.some((kill) => kill.alive && !kill.mine && kill.shield <= log.shieldMax * LOW_SHIELD)) {
    badges.push({ label: 'LOW HEALTH', kind: 'low' });
  }
  if (log.sawRoundStart && chain.includes(log.kills[0])) {
    badges.push({ label: 'FIRST BLOOD', kind: 'first' });
  }
  if (hasRevenge(chain, log.kills)) badges.push({ label: 'REVENGE', kind: 'revenge' });
  if (chain.some((kill) => !kill.mine && kill.range <= CLOSE_RANGE)) {
    badges.push({ label: 'POINT BLANK', kind: 'range' });
  }
  if (chain.some((kill) => !kill.mine && kill.range >= FIRE_RANGE)) {
    badges.push({ label: 'LONG SHOT', kind: 'range' });
  }
  if (chain.includes(finalKill)) badges.push({ label: 'DECISIVE SHOT', kind: 'final' });
  if (badges.length === 0) badges.push({ label: 'BEST SHOT', kind: 'best' });
  return badges;
}
