import { decodeSpeed, TICKS_PER_SECOND } from '../clock.ts';

interface HostClock {
  now(): number;
  setTimeout(fn: () => void, ms: number): number;
  clearTimeout(id: number): void;
}

interface TickingRoom {
  speed(): number;
  tick(): Uint8Array;
}

const browserClock: HostClock = {
  now: () => performance.now(),
  setTimeout: (fn, ms) => window.setTimeout(fn, ms),
  clearTimeout: (id) => window.clearTimeout(id),
};

/// Steps the authoritative room once per tick. The deadline is carried forward
/// because `setInterval` truncates `1000 / TICKS_PER_SECOND` (13.88 ms) to a
/// whole 13 ms, running the room at 77 ticks/s and drifting ahead of clients. A
/// deadline never falls behind the clock, so a tab that was in the background
/// resumes at real time instead of replaying the time it lost.
export class HostTicker {
  private timer: number | null = null;
  private speedAcc = 0;

  constructor(
    private room: () => TickingRoom,
    private route: (batch: Uint8Array) => void,
    private clock: HostClock = browserClock,
  ) {}

  start(): void {
    if (this.timer !== null) return;
    const period = 1000 / TICKS_PER_SECOND;
    let due = this.clock.now() + period;
    const step = (): void => {
      const room = this.room();
      this.speedAcc += decodeSpeed(room.speed());
      while (this.speedAcc >= 1) {
        this.route(room.tick());
        this.speedAcc -= 1;
      }
      due = Math.max(due + period, this.clock.now());
      this.timer = this.clock.setTimeout(step, Math.max(0, due - this.clock.now()));
    };
    this.timer = this.clock.setTimeout(step, period);
  }

  stop(): void {
    if (this.timer !== null) this.clock.clearTimeout(this.timer);
    this.timer = null;
  }
}
