import { TICKS_PER_SECOND } from './clock.ts';
import { matchState, TANK_ALIVE, TANK_DIR, TANK_STRIDE, TANK_X, TANK_Y } from './wire.ts';
import type { Game } from './wasm/pkg/tunneler_wasm.js';

export const INTERP_DELAY_TICKS = 2;
const HISTORY_TICKS = 32;
const CATCH_UP_TICKS = 2;
const MAX_CLOCK_LAG = Math.max(2, HISTORY_TICKS - INTERP_DELAY_TICKS - 2);
const STEP_MS = 1000 / TICKS_PER_SECOND;

export interface TankPose {
  x: number;
  y: number;
  dir: number;
  alive: boolean;
  /// This pose came from the interpolation buffer, not the confirmed fallback.
  interpolated: boolean;
}

interface Sample {
  tick: number;
  x: Float32Array;
  y: Float32Array;
  tileX: Int32Array;
  tileY: Int32Array;
  dir: Uint8Array;
  alive: Uint8Array;
}

export class Interp {
  private samples: Sample[] = [];
  /// Fractional simulation tick the screen is showing, advanced by wall time.
  private clock = 0;
  private clockAt = 0;
  private started = false;
  private round = -1;
  private out: TankPose = { x: 0, y: 0, dir: 0, alive: false, interpolated: true };

  reset(): void {
    this.samples = [];
    this.started = false;
    this.round = -1;
  }

  private take(count: number): Sample {
    const oldest = this.samples.length >= HISTORY_TICKS ? this.samples.shift() : undefined;
    if (oldest?.x.length === count) return oldest;
    return {
      tick: 0,
      x: new Float32Array(count),
      y: new Float32Array(count),
      tileX: new Int32Array(count),
      tileY: new Int32Array(count),
      dir: new Uint8Array(count),
      alive: new Uint8Array(count),
    };
  }

  record(game: Game, now = performance.now()): void {
    const tick = game.tick();
    const round = matchState(game).round;
    const last = this.samples[this.samples.length - 1];
    if (
      round !== this.round ||
      (last !== undefined && (tick <= last.tick || tick > last.tick + 1))
    ) {
      this.samples = [];
      this.started = false;
    }
    this.round = round;
    const tanks = game.tank_data();
    const poses = game.tank_draw_positions();
    const count = tanks.length / TANK_STRIDE;
    const sample = this.take(count);
    sample.tick = tick;
    const { x, y, tileX, tileY, dir, alive } = sample;
    for (let i = 0; i < count; i++) {
      x[i] = poses[i * 2];
      y[i] = poses[i * 2 + 1];
      tileX[i] = tanks[i * TANK_STRIDE + TANK_X];
      tileY[i] = tanks[i * TANK_STRIDE + TANK_Y];
      dir[i] = tanks[i * TANK_STRIDE + TANK_DIR];
      alive[i] = tanks[i * TANK_STRIDE + TANK_ALIVE];
    }
    this.samples.push(sample);
    if (!this.started || tick - this.clock >= MAX_CLOCK_LAG) {
      this.clock = tick;
      this.clockAt = now;
      this.started = true;
    }
  }

  /// A tank's position at `now - INTERP_DELAY_TICKS`, between the two buffered
  /// ticks that bracket it, or null when the buffer cannot say. The pose is
  /// reused by the next call.
  private sampled(sample: Sample, tank: number): TankPose {
    return this.set(sample.x[tank], sample.y[tank], sample.dir[tank], sample.alive[tank] !== 0);
  }

  private set(x: number, y: number, dir: number, alive: boolean): TankPose {
    const out = this.out;
    out.x = x;
    out.y = y;
    out.dir = dir;
    out.alive = alive;
    return out;
  }

  pose(tank: number, now = performance.now()): TankPose | null {
    const samples = this.samples;
    if (!this.started || samples.length === 0) return null;
    const elapsed = now - this.clockAt;
    if (elapsed > 0) {
      this.clock += elapsed / STEP_MS;
      const newest = samples[samples.length - 1].tick;
      const behind = newest - this.clock;
      if (behind > 1) this.clock = Math.min(newest, this.clock + Math.min(behind, CATCH_UP_TICKS));
      this.clockAt = now;
    }
    const last = samples[samples.length - 1];
    if (tank >= last.alive.length) return null;
    if (this.clock > last.tick + 1) this.clock = last.tick + 1;
    const target = this.clock - INTERP_DELAY_TICKS;
    if (target >= last.tick) return this.sampled(last, tank);
    for (let i = samples.length - 1; i > 0; i--) {
      const b = samples[i];
      const a = samples[i - 1];
      if (target >= b.tick) return this.sampled(b, tank);
      if (target < a.tick) continue;
      if (a.alive[tank] === 0 || b.alive[tank] === 0) {
        return this.set(a.tileX[tank], a.tileY[tank], a.dir[tank], false);
      }
      if (a.dir[tank] !== b.dir[tank]) {
        return this.set(a.tileX[tank], a.tileY[tank], a.dir[tank], true);
      }
      const f = (target - a.tick) / (b.tick - a.tick);
      return this.set(
        a.x[tank] + (b.x[tank] - a.x[tank]) * f,
        a.y[tank] + (b.y[tank] - a.y[tank]) * f,
        a.dir[tank],
        true,
      );
    }
    return this.sampled(samples[0], tank);
  }
}

