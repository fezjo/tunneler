import { CheatOp } from './modules.mjs';
import { StarCarrier, ServerCarrier } from './carriers.mjs';
import { VirtualClient } from './client.mjs';
import { Clock, patchDate } from './clock.mjs';
import { Monitor } from './invariants.mjs';

const JOIN_GAP_MS = 200;

export function cheat(op, fields = {}) {
  return {
    cheat: {
      op,
      slot: 0,
      team: 0,
      terrain: 0,
      value: 0,
      x: 0,
      y: 0,
      endX: 0,
      endY: 0,
      width: 0,
      height: 0,
      seed: 0,
      state: new Uint8Array(0),
      tick: 0,
      ...fields,
    },
  };
}

/// One match on a virtual clock: a room behind a carrier, and clients on
/// seeded links to it. The first client hosts.
export class World {
  clients = [];
  #seeds = 0;

  constructor({ seed = 1, carrier = 'server', links, deferSnapshotMs = 0 }) {
    this.seed = seed;
    this.clock = new Clock();
    this.restoreDate = patchDate(this.clock);
    this.monitor = new Monitor(this);
    this.carrierKind = carrier;
    this.carrier =
      carrier === 'server'
        ? new ServerCarrier(this, { seed, deferSnapshotMs })
        : new StarCarrier(this, { seed });
    this.links = links;
  }

  nextSeed() {
    return this.seed * 1000 + ++this.#seeds;
  }

  get host() {
    return this.clients[0];
  }

  async settle() {
    await Promise.all(this.clients.map((client) => client.idle()));
  }

  run(ms) {
    return this.clock.runUntil(this.clock.now + ms, () => this.settle());
  }

  after(ms, fn) {
    this.clock.setTimeout(fn, ms);
  }

  /// A client arriving while the match runs; its catch-up snapshot is scripted.
  async join(conditions) {
    const client = this.#client(this.clients.length, conditions);
    this.carrier.join(client, conditions);
    client.start();
    await this.heal(1000, this.clients);
    return client;
  }

  #client(i, conditions) {
    const client = new VirtualClient(this, {
      name: `c${i}`,
      seed: this.nextSeed(),
      locals: conditions.locals ?? 1,
    });
    this.clients.push(client);
    return client;
  }

  /// Joins everyone, lets the host set the rules, readies the guests, starts
  /// and runs until every client plays.
  async startMatch({ rules = {}, god = true } = {}) {
    this.links.forEach((conditions, i) => {
      const client = this.#client(i, conditions);
      this.after(i * JOIN_GAP_MS, () => {
        this.carrier.join(client, conditions);
        client.start();
      });
    });
    await this.run(this.links.length * JOIN_GAP_MS + 500);
    const options = this.host.lobby.options;
    this.host.net.send({ setOptions: { options: { rules: { ...options.rules, ...rules } } } });
    for (const client of this.clients.slice(1)) client.net.send({ ready: { ready: true } });
    await this.run(500);
    this.host.net.send({ startMatch: {} });
    for (let waited = 0; !this.clients.every((c) => c.running); waited += 100) {
      if (waited > 2000) throw new Error('the match did not start');
      await this.run(100);
    }
    if (god) await this.scripted(() => this.setGod());
  }

  /// Runs a step that is meant to heal `healed` with a snapshot, then clears
  /// what that healing counted against them.
  async scripted(send, healed = this.clients) {
    send();
    await this.heal(1000, healed);
  }

  async heal(ms, healed) {
    await this.run(ms);
    for (const client of healed) {
      if (client.adoptions.length === 0) throw new Error(`${client.name} was not healed`);
      client.adoptions.length = 0;
      client.resyncs = 0;
    }
  }

  setGod() {
    const slots = this.clients.reduce((n, c) => n + c.locals, 0);
    for (let slot = 0; slot < slots; slot++) {
      this.host.net.send(cheat(CheatOp.TANK_SET_GOD, { slot, value: 1 }));
    }
  }

  finish() {
    this.restoreDate();
    return this.monitor.finish();
  }
}
