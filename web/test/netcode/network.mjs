export function splitmix(seed) {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x9e3779b9) >>> 0;
    let z = state;
    z = Math.imul(z ^ (z >>> 16), 0x85ebca6b) >>> 0;
    z = Math.imul(z ^ (z >>> 13), 0xc2b2ae35) >>> 0;
    return ((z ^ (z >>> 16)) >>> 0) / 0x100000000;
  };
}

/// One direction of a connection. It delivers in order like a stream; `drop`
/// is the probability of losing a message and a cut link loses everything.
class Link {
  cut = false;
  #lastArrival = 0;

  constructor(clock, seed, { oneWay = 0, jitter = 0, drop = 0 } = {}) {
    this.clock = clock;
    this.rng = splitmix(seed);
    this.oneWay = oneWay;
    this.jitter = jitter;
    this.drop = drop;
  }

  get rtt() {
    return 2 * this.oneWay + this.jitter;
  }

  send(payload, deliver) {
    if (this.cut || this.rng() < this.drop) return;
    const arrival = Math.max(this.clock.now + this.oneWay + this.rng() * this.jitter, this.#lastArrival);
    this.#lastArrival = arrival;
    this.clock.setTimeout(() => deliver(payload), arrival - this.clock.now);
  }
}

/// A pair of links between two endpoints with the same conditions, unless
/// `up` or `down` override them.
export class Duplex {
  constructor(clock, seed, conditions) {
    this.up = new Link(clock, seed * 2 + 1, { ...conditions, ...conditions.up });
    this.down = new Link(clock, seed * 2 + 2, { ...conditions, ...conditions.down });
  }

  cutBoth(on) {
    this.up.cut = on;
    this.down.cut = on;
  }

  get rtt() {
    return this.up.rtt;
  }
}
