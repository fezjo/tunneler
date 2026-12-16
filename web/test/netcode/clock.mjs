const EPOCH_MS = 1_700_000_000_000;

export class Clock {
  now = 0;
  #seq = 0;
  #queue = [];
  #cancelled = new Set();

  setTimeout(fn, ms) {
    const timer = { at: this.now + Math.max(0, ms), seq: ++this.#seq, fn };
    const queue = this.#queue;
    let lo = 0;
    let hi = queue.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      const other = queue[mid];
      if (other.at < timer.at || (other.at === timer.at && other.seq < timer.seq)) lo = mid + 1;
      else hi = mid;
    }
    queue.splice(lo, 0, timer);
    return timer.seq;
  }

  clearTimeout(id) {
    this.#cancelled.add(id);
  }

  async runUntil(end, settle) {
    while (this.#queue.length > 0 && this.#queue[0].at <= end) {
      const timer = this.#queue.shift();
      if (this.#cancelled.delete(timer.seq)) continue;
      this.now = timer.at;
      timer.fn();
      await settle();
    }
    this.now = end;
  }
}

/// The wasm room reads `Date.now` for its latency staleness.
export function patchDate(clock) {
  const real = Date.now;
  Date.now = () => EPOCH_MS + clock.now;
  return () => {
    Date.now = real;
  };
}
