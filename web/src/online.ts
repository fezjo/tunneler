import type { Game } from './wasm/pkg/tunneler_wasm.js';
import { Config } from './proto/tunneler.ts';
import { TICKS_PER_SECOND } from './clock.ts';
import { add, mark, record } from './pipeline.ts';
import { InputTimeline } from './predict.ts';
import { MAX_LEAD_TICKS, TickClock } from './tickclock.ts';
import type { Client } from './client.ts';
import type { Match } from './match.ts';
import { configKey } from './configkey.ts';
import { applyRecorded } from './replay/replay.ts';

const STEP_MS = 1000 / TICKS_PER_SECOND;

type SnapshotGate = 'detached' | 'fresh' | 'current';

interface SnapshotArrival {
  config: Config;
  tick: number;
  state: Uint8Array;
  force: boolean;
  fresh: boolean;
}

/// The online client's simulation: the authoritative stream stepping the
/// confirmed game, the local input stamping, and the predicted copy.
export class OnlineSim {
  copy: Game | null = null;
  clock = new TickClock();
  readonly expectedHashes = new Map<number, number>();
  readonly localInputs = new InputTimeline();
  lastRow: number[] = [];

  private arrived = 0;
  private rows = new Uint8Array(0);
  private rowWidth = 0;
  private rowCount = 0;
  private lastInput: number[] = [];
  private clearInput = false;
  private awaitingSnapshot = false;

  constructor(private match: Match) {}

  private get c(): Client {
    return this.match.client;
  }

  begin(): void {
    this.awaitingSnapshot = false;
    this.expectedHashes.clear();
    this.clock = new TickClock();
    this.arrived = this.match.now();
    this.resetPrediction();
  }

  resetPrediction(): void {
    this.copy?.free();
    this.copy = null;
    this.c.state.game?.track_terrain(false);
    this.lastInput = [];
    this.lastRow = [];
    this.localInputs.clear();
    this.clearInput = true;
  }

  /// How far ahead of the confirmed tick the copy runs. The lead is the
  /// measured round trip plus one tick, so the local tank answers at once and
  /// the server can apply every input on its target tick. Without a
  /// measurement it is two ticks.
  leadTicks(): number {
    const rtt = this.match.predictionRtt();
    if (rtt <= 0) return 2;
    return Math.min(MAX_LEAD_TICKS, Math.ceil(rtt / (STEP_MS / this.c.speed)) + 1);
  }

  /// A routine snapshot replaces the copy only when the confirmed stream has
  /// fallen far enough behind that it cannot catch up on its own.
  snapshotStallTicks(): number {
    return this.match.predictionOn() ? Math.max(this.leadTicks() + 8, 30) : 0;
  }

  hold(): void {
    if (!this.match.held()) return;
    this.clock.unanchor();
    this.arrived = this.match.now();
    this.localInputs.clear();
  }

  /// One frame of the local side: move the clock, stamp the local input, and
  /// rebuild the copy from the confirmed game by replaying that input up to
  /// the clock's tick. A paused match or a round screen freezes the copy.
  advance(current: Game): void {
    const predicting = this.match.predictionOn() && !this.match.held();
    if (!this.match.predictionOn() && this.copy) this.resetPrediction();
    if (predicting) {
      const stepMs = STEP_MS / this.c.speed;
      this.clock.advance(this.match.now(), current.tick(), this.arrived, this.leadTicks(), stepMs);
    } else {
      this.hold();
      this.clock.unanchor();
    }
    this.sendInput();
    if (predicting) this.replay(current, this.clock.tick);
  }

  sendInput(): void {
    const net = this.c.net;
    if (!net) return;
    const stamped = this.match.predictionOn() && !this.match.held() && this.clock.anchored;
    const buttons = this.match.localButtons();
    if (this.clearInput) {
      net.resendInput();
      this.clearInput = false;
      this.lastInput = buttons;
    }
    if (stamped) this.localInputs.add(this.clock.tick, buttons);
    const changed =
      buttons.length !== this.lastInput.length ||
      buttons.some((value, i) => value !== this.lastInput[i]);
    if (changed) this.c.measure?.sent(buttons);
    this.lastInput = buttons;
    net.sendInput(buttons, stamped ? this.clock.tick : 0);
  }

  private replay(current: Game, to: number): void {
    if (this.copy === null) {
      current.track_terrain(true);
      this.copy = current.dupe();
    }
    const copy = this.copy;
    const from = current.tick();
    copy.rebase_predicted_from(current);
    this.localInputs.trim(from);
    const slots = this.c.localSlots();
    const width = copy.tank_count();
    const count = Math.max(0, to - from);
    if (this.rows.length < count * width) this.rows = new Uint8Array(count * width);
    this.rowWidth = width;
    this.rowCount = count;
    for (let i = 0; i < count; i++) {
      const at = i * width;
      this.rows.fill(0, at, at + width);
      const held = this.localInputs.at(from + 1 + i);
      for (let k = 0; k < slots.length; k++) {
        this.rows[at + slots[k]] = held ? held[k] : (this.lastRow[slots[k]] ?? 0);
      }
      applyRecorded(copy, this.rows.subarray(at, at + width), copy.bot_mask());
      copy.step();
    }
  }

  /// The buttons of every slot the last rebuild fed to each replayed tick.
  get replayedRows(): number[][] {
    return Array.from({ length: this.rowCount }, (_, i) =>
      Array.from(this.rows.subarray(i * this.rowWidth, (i + 1) * this.rowWidth)),
    );
  }

  consume(current: Game): void {
    const net = this.c.net;
    if (!net) return;
    const first = current.tick();
    const started = this.match.now();
    const pending = net.pending.length;
    if (pending > 3) this.c.logEvent(`ticks +${pending} @ ${first}`);
    while (net.pending.length > 0) {
      const next = net.pending.shift()!;
      if (this.awaitingSnapshot || next.tick <= current.tick()) continue;
      if (next.tick > current.tick() + 1) {
        this.c.logEvent(`tick gap ${current.tick()} -> ${next.tick}`);
        this.awaitingSnapshot = true;
        net.resync();
        break;
      }
      this.stepTick(current, next.buttons, next.lag);
    }
    const took = this.match.now() - started;
    if (took > 25) this.c.logEvent(`consume ${took.toFixed(0)}ms ${current.tick() - first} ticks`);
  }

  private stepTick(current: Game, buttons: number[], lag?: number[]): void {
    const started = mark();
    applyRecorded(current, buttons, current.bot_mask());
    if (lag) {
      for (let slot = 0; slot < lag.length; slot++) current.set_lag(slot, lag[slot]);
    }
    this.match.beforeStep(current, buttons);
    const stepAt = mark();
    current.step();
    const stepMs = add('step', stepAt);
    this.match.stepped(current);
    this.compareHash(current);
    this.lastRow = buttons;
    this.arrived = this.match.now();
    const tickMs = add('tick', started);
    record('tick-other', Math.max(0, tickMs - stepMs));
  }

  compareHash(current: Game): void {
    const tick = current.tick();
    for (const key of this.expectedHashes.keys()) {
      if (key < tick) this.expectedHashes.delete(key);
    }
    const want = this.expectedHashes.get(tick);
    if (want === undefined) return;
    this.expectedHashes.delete(tick);
    const value = current.hash32() >>> 0;
    if (want !== value) {
      this.c.logEvent(`hash mismatch ${tick} server ${want} client ${value}`);
      this.c.net?.resync();
    }
  }

  /// A routine snapshot is adopted only when there is no local sim yet, or the
  /// confirmed stream has fallen further behind than the copy can bridge.
  wantsPeriodicSnapshot(tick: number): boolean {
    const game = this.c.state.game;
    return this.awaitingSnapshot || game === null || tick > game.tick() + this.snapshotStallTicks();
  }

  /// Ignore an arriving snapshot while detached, else adopt it onto a fresh
  /// game or the current one.
  gateSnapshot(config: Config, force: boolean): SnapshotGate {
    this.resetPrediction();
    if (this.c.session?.detached) return 'detached';
    const net = this.c.net;
    if (force && net) {
      net.pending.length = 0;
      net.resendInput();
    }
    return !this.c.state.game || configKey(config) !== this.c.state.gameConfig ? 'fresh' : 'current';
  }

  /// Bring the confirmed game to a snapshot's state. Returns null when the
  /// game is already past it.
  adoptSnapshot(
    game: Game,
    { config, tick, state, force, fresh }: SnapshotArrival,
  ): { localTick: number; moved: boolean; ms: number } | null {
    if (!force && tick < game.tick()) return null;
    if (!fresh) game.set_config(Config.encode(config).finish());
    this.c.syncRenderOptions();
    const net = this.c.net;
    if (!fresh && net && !force) {
      let steps = 0;
      while (net.pending.length > 0 && net.pending[0].tick <= tick && steps < 4 * TICKS_PER_SECOND) {
        const next = net.pending.shift()!;
        if (next.tick <= game.tick()) continue;
        applyRecorded(game, next.buttons, game.bot_mask());
        game.step();
        this.c.replay.observe(game);
        steps += 1;
      }
    }
    const jumped = tick > game.tick();
    const localTick = game.tick();
    const before = game.hash32();
    const restoreAt = this.match.now();
    try {
      game.restore_state(state);
    } catch (err) {
      this.match.unreadableSnapshot();
      throw err;
    }
    const ms = this.match.now() - restoreAt;
    record('restore', ms);
    if (net) while (net.pending.length > 0 && net.pending[0].tick <= tick) net.pending.shift();
    this.expectedHashes.clear();
    this.awaitingSnapshot = false;
    this.arrived = this.match.now();
    return { localTick, moved: jumped || game.hash32() !== before, ms };
  }
}
