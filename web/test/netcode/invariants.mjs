import { createHash } from 'node:crypto';
import { applyRecorded, TICKS_PER_SECOND } from './modules.mjs';

const STEP_MS = 1000 / TICKS_PER_SECOND;
const REPORTED = 3;
const CHECK_COPY_EVERY = 10;
const CORRECTION_SPACING = 8;

function diffRegions(a, b) {
  const regions = [];
  const length = Math.max(a.length, b.length);
  for (let i = 0; i < length; i++) {
    if (a[i] === b[i]) continue;
    const last = regions.at(-1);
    if (last && i - last[1] < 64) last[1] = i;
    else regions.push([i, i]);
  }
  return regions.slice(0, 4).map(([from, to]) => `${from}-${to}`);
}

/// Watches a world and collects what broke. Every violation names its
/// invariant: I1 identical ticks and states, I2 no unscripted heal, I3 caught
/// up, I4 a stamped input lands on its tick, I5 a copy fed the rows the room
/// later used equals the room, I5' the copy equals the confirmed state stepped
/// with the same rows, I6 the room's pace, I7 the copy's tick advances with
/// real time.
export class Monitor {
  violations = [];
  compared = 0;
  digest = createHash('sha256');
  #counts = new Map();
  #stamps = new Map();
  #rows = new Map();
  #lags = new Map();
  #cheats = [];
  #copies = new Map();
  #frames = new Map();
  #frameCount = new Map();

  constructor(world) {
    this.world = world;
  }

  fail(rule, who, text) {
    const key = `${rule} ${who}`;
    const count = (this.#counts.get(key) ?? 0) + 1;
    this.#counts.set(key, count);
    if (count <= REPORTED) this.violations.push(`${rule} ${who}: ${text}`);
  }

  stepped(client, game) {
    const { carrier } = this.world;
    const tick = game.tick();
    if (client.lastStepped !== undefined && tick !== client.lastStepped + 1) {
      this.fail('I1', client.name, `stepped ${client.lastStepped} then ${tick}`);
    }
    client.lastStepped = tick;
    const want = carrier.hashes.get(tick);
    const got = game.hash32() >>> 0;
    this.digest.update(`${client.name}:${tick}:${got};`);
    if (want === undefined) this.fail('I1', client.name, `stepped ${tick} before the room did`);
    else if (got !== want) this.fail('I1', client.name, `hash ${got} at tick ${tick}, room ${want}`);
    this.#comparePrediction(client, game);
    const state = carrier.states.get(tick);
    if (state === undefined) return;
    const regions = diffRegions(game.save_state(), state);
    if (regions.length > 0) {
      this.fail('I1', client.name, `state bytes differ at tick ${tick} (${state.length} bytes): ${regions.join(' ')}`);
    }
  }

  /// A stamped input reached the room at `roomTick`. One that is too late lands
  /// on the next tick instead. It may be late by what the link's jitter allows
  /// beyond the round trip the lead was sized for, plus a tick of rounding.
  stamped(client, input, roomTick) {
    if (roomTick === undefined) return;
    const late = roomTick + 1 - input.tick;
    const allowed = Math.ceil(client.net.port.jitter / STEP_MS) + 1;
    if (late > allowed) {
      this.fail('I4', client.name, `input stamped ${input.tick} reached the room at tick ${roomTick}, allowed ${allowed} late`);
    }
    if (!this.#stamps.has(client)) this.#stamps.set(client, new Map());
    const stamps = this.#stamps.get(client);
    const lands = Math.max(input.tick, roomTick + 1);
    if (late <= 0 || !stamps.has(lands)) stamps.set(lands, input.buttons);
  }

  /// Stamped inputs the room holds for ticks after the next one.
  queued(client) {
    const next = this.world.carrier.tick + 1;
    return [...(this.#stamps.get(client)?.keys() ?? [])].filter((tick) => tick > next).length;
  }

  row(tick, buttons, lag) {
    this.#rows.set(tick, buttons);
    this.#lags.set(tick, lag);
    for (const [client, stamps] of this.#stamps) {
      const sent = stamps.get(tick);
      if (sent) {
        const slots = client.localSlots();
        sent.forEach((value, k) => {
          const slot = slots[k];
          if (buttons[slot] !== value) {
            this.fail('I4', client.name, `stamped tick ${tick} slot ${slot} sent ${value}, row has ${buttons[slot]}`);
          }
        });
      }
      for (const at of stamps.keys()) if (at <= tick) stamps.delete(at);
    }
  }

  /// A cheat changed the room's state after tick `tick`; no row explains that.
  cheated(tick) {
    this.#cheats.push(tick);
  }

  /// Called after each client frame.
  predicted(client) {
    const copy = client.sim.copy;
    if (!copy) {
      this.#frames.delete(client);
      return;
    }
    const from = client.game.tick();
    const tick = copy.tick();
    const used = client.sim.replayedRows;
    if (!this.#copies.has(client)) this.#copies.set(client, new Map());
    this.#copies.get(client).set(tick, { from, used, hash: copy.hash32() >>> 0 });
    const count = (this.#frameCount.get(client) ?? 0) + 1;
    this.#frameCount.set(client, count);
    if (count % CHECK_COPY_EVERY === 0) this.#checkIntegrity(client, from, tick, used, copy);
    this.#checkClock(client, tick);
  }

  #checkIntegrity(client, from, tick, used, copy) {
    const twin = client.game.dupe();
    try {
      for (const row of used) {
        applyRecorded(twin, row, twin.bot_mask());
        twin.step();
      }
      const want = twin.hash32() >>> 0;
      const got = copy.hash32() >>> 0;
      if (want !== got) {
        this.fail("I5'", client.name, `copy at tick ${tick} (from ${from}) hashes ${got}, the confirmed state stepped alike ${want}`);
      }
    } finally {
      twin.free();
    }
  }

  #checkClock(client, tick) {
    const clock = client.sim.clock;
    if (!clock) {
      this.fail('I7', client.name, 'the online sim reports no tick clock');
      return;
    }
    const prev = this.#frames.get(client);
    const now = client.now();
    const next = { now, tick, corrected: prev?.corrected ?? -Infinity, corrections: clock.corrections };
    this.#frames.set(client, next);
    if (!prev) return;
    if (tick < prev.tick) this.fail('I7', client.name, `copy tick went back ${prev.tick} -> ${tick}`);
    const allowed = Math.ceil((now - prev.now) / STEP_MS) + 1;
    if (tick - prev.tick > allowed) {
      this.fail('I7', client.name, `copy tick advanced ${tick - prev.tick} in ${(now - prev.now).toFixed(1)} ms, allowed ${allowed}`);
    }
    const fresh = clock.corrections - prev.corrections;
    if (fresh > 1 || (fresh === 1 && tick - prev.corrected < CORRECTION_SPACING)) {
      this.fail('I7', client.name, `corrections at ticks ${prev.corrected} and ${tick}`);
    }
    if (fresh > 0) next.corrected = tick;
  }

  #comparePrediction(client, game) {
    const copies = this.#copies.get(client);
    const tick = game.tick();
    const seen = copies?.get(tick);
    for (const at of copies?.keys() ?? []) if (at <= tick) copies.delete(at);
    if (!seen || !this.#roomMatchesRows(client, seen, tick)) return;
    this.compared += 1;
    const want = this.world.carrier.hashes.get(tick);
    if (seen.hash !== want) {
      this.fail('I5', client.name, `copy at tick ${tick} (from ${seen.from}) hashes ${seen.hash}, room ${want}`);
    }
  }

  #roomMatchesRows(client, seen, tick) {
    if (this.#cheats.some((at) => seen.from <= at && at < tick)) return false;
    const lag = this.#lags.get(seen.from);
    for (let t = seen.from + 1; t <= tick; t++) {
      const row = this.#rows.get(t);
      const lagNow = this.#lags.get(t);
      if (!row || !seen.used[t - seen.from - 1].every((b, slot) => b === row[slot])) return false;
      if (JSON.stringify(lagNow) !== JSON.stringify(lag)) return false;
    }
    return true;
  }

  finish() {
    const { carrier, clients } = this.world;
    for (const client of clients) {
      if (client.errors.length > 0) this.fail('error', client.name, String(client.errors[0].stack));
      for (const line of client.log.filter((l) => l.includes('tick gap'))) this.fail('I1', client.name, line);
      if (client.resyncs > 0) this.fail('I2', client.name, `${client.resyncs} resyncs`);
      for (const a of client.adoptions) {
        this.fail('I2', client.name, `adopted a ${a.periodic ? 'periodic ' : ''}snapshot at ${a.tick} from ${a.localTick}`);
      }
      this.#checkCaughtUp(client, carrier);
      this.digest.update(`${client.name}:${JSON.stringify(client.adoptions)}:${client.log.join('|')}`);
    }
    this.#checkPace(carrier);
    return this.violations;
  }

  #checkCaughtUp(client, carrier) {
    if (!client.game || carrier.tick === undefined) return;
    const behind = carrier.tick - client.game.tick();
    const allowed = Math.ceil(client.net.port.delay / STEP_MS) + 3;
    if (behind > allowed) this.fail('I3', client.name, `${behind} ticks behind the room, allowed ${allowed}`);
  }

  #checkPace(carrier) {
    const times = carrier.tickTimes;
    let from = 0;
    let worst = { count: 0, at: 0 };
    for (let i = 0; i < times.length; i++) {
      while (times[i] - times[from] >= 1000) from++;
      if (i - from + 1 > worst.count) worst = { count: i - from + 1, at: times[from] };
    }
    if (worst.count > TICKS_PER_SECOND + 1) {
      this.fail('I6', 'room', `${worst.count} ticks within 1 s at ${worst.at.toFixed(0)} ms`);
    }
  }
}
