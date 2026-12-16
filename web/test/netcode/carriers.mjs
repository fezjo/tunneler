import {
  ClientMessage,
  directId,
  HostTicker,
  RoomHost,
  routeBatch,
  TICKS_PER_SECOND,
} from './modules.mjs';
import { Duplex } from './network.mjs';

const BROWSER_MIN_TIMER_MS = 4;
const BACKGROUND_TIMER_MS = 1000;
const STATE_EVERY = TICKS_PER_SECOND;

function hostClock(clock, minDelay = () => 0) {
  return {
    now: () => clock.now,
    setTimeout: (fn, ms) => clock.setTimeout(fn, Math.max(ms, minDelay())),
    clearTimeout: (id) => clock.clearTimeout(id),
  };
}

/// The room and everything the invariants want to know about it: its hash
/// and state at each tick, and when each tick ran.
class Carrier {
  hashes = new Map();
  states = new Map();
  tickTimes = [];
  clients = new Map();
  #lastTick = -1;

  constructor(world, seed, code, clock) {
    this.world = world;
    this.room = new RoomHost(code, seed, false);
    this.ticker = new HostTicker(() => this.room, (bytes) => this.#tick(bytes), clock);
  }

  get tick() {
    return this.room.sim_tick();
  }

  #tick(bytes) {
    const tick = this.room.sim_tick();
    if (tick !== undefined && tick !== this.#lastTick) {
      this.#lastTick = tick;
      this.hashes.set(tick, this.room.sim_hash32());
      if (tick % STATE_EVERY === 0) this.states.set(tick, this.room.sim_state());
      this.tickTimes.push(this.world.clock.now);
    }
    this.route(bytes);
  }

  fromClient(id, msg) {
    if (msg.cheat) this.world.monitor.cheated(this.room.sim_tick());
    if (msg.input?.tick) this.world.monitor.stamped(this.clients.get(id), msg.input, this.room.sim_tick());
    this.route(this.room.client(id, ClientMessage.encode(msg).finish()));
  }

  observe(msg) {
    if (msg.inputs) this.world.monitor.row(msg.inputs.tick, msg.inputs.buttons, msg.inputs.lag);
  }
}

/// The authoritative server: every client is a link away from the room.
export class ServerCarrier extends Carrier {
  constructor(world, { seed, deferSnapshotMs = 0 }) {
    super(world, seed, 'SERVER', hostClock(world.clock));
    this.deferSnapshotMs = deferSnapshotMs;
    this.links = new Map();
    this.ticker.start();
  }

  join(client, conditions) {
    const link = new Duplex(this.world.clock, this.world.nextSeed(), conditions);
    const port = {
      up: (msg) => link.up.send(msg, (m) => this.fromClient(port.id, m)),
      link,
      rtt: link.rtt,
      reportMs: 2 * link.up.oneWay,
      jitter: link.up.jitter,
      delay: link.up.oneWay + link.up.jitter,
      predictsLocally: true,
    };
    client.attach(port);
    link.up.send(null, () => {
      const batch = this.room.join_as(null, client.locals);
      port.id = directId(batch);
      this.clients.set(port.id, client);
      this.links.set(port.id, link);
      this.route(batch);
    });
    return link;
  }

  route(bytes) {
    routeBatch(bytes, -1, {
      broadcast: (msg, match) => this.#broadcast(msg, match),
      deliver: () => {},
      send: (id, msg) => this.#down(id, msg),
    });
  }

  #broadcast(msg, match) {
    this.observe(msg);
    if (this.deferSnapshotMs > 0 && msg.snapshot?.periodic && !msg.snapshot.restore) {
      const serial = this.room.match_serial();
      this.world.clock.setTimeout(() => {
        if (serial === this.room.match_serial()) this.#broadcastNow(msg, match);
      }, this.deferSnapshotMs);
    } else {
      this.#broadcastNow(msg, match);
    }
  }

  #broadcastNow(msg, match) {
    for (const id of this.clients.keys()) {
      if (!(match && this.room.is_detached(id))) this.#down(id, msg);
    }
  }

  #down(id, msg) {
    const client = this.clients.get(id);
    if (client) this.links.get(id).down.send(msg, (m) => client.receive(m));
  }
}

/// A peer match: the first client hosts the room in its own browser and the
/// others reach it over edges. The host's tick timer is the browser's.
export class StarCarrier extends Carrier {
  background = false;

  constructor(world, { seed }) {
    const minDelay = () => (this.background ? BACKGROUND_TIMER_MS : BROWSER_MIN_TIMER_MS);
    super(world, seed, 'STAR', hostClock(world.clock, minDelay));
    this.edges = new Map();
  }

  get you() {
    return this.host.net.you;
  }

  join(client, conditions) {
    return this.host ? this.#joinEdge(client, conditions) : this.#joinHost(client);
  }

  setBackground(on) {
    this.background = on;
    this.host.background = on;
  }

  #joinHost(client) {
    this.host = client;
    const port = {
      up: (msg) => this.fromClient(port.id, msg),
      rtt: null,
      jitter: 0,
      delay: 0,
      predictsLocally: false,
    };
    client.attach(port);
    const batch = this.room.join_as(null, client.locals);
    port.id = directId(batch);
    this.clients.set(port.id, client);
    routeBatch(batch, port.id, this.#routes);
    this.ticker.start();
  }

  #joinEdge(client, conditions) {
    const link = new Duplex(this.world.clock, this.world.nextSeed(), conditions);
    const port = {
      up: (msg) => link.up.send(msg, (m) => this.fromClient(port.id, m)),
      link,
      rtt: link.rtt,
      reportMs: 2 * link.up.oneWay,
      jitter: link.up.jitter,
      delay: link.up.oneWay + link.up.jitter,
      predictsLocally: true,
    };
    client.attach(port);
    link.up.send(null, () => {
      const batch = this.room.join_as(null, client.locals);
      port.id = directId(batch);
      this.clients.set(port.id, client);
      this.edges.set(port.id, link);
      this.route(batch);
    });
    return link;
  }

  route(bytes) {
    routeBatch(bytes, this.you, this.#routes);
  }

  #routes = {
    broadcast: (msg, match) => {
      this.observe(msg);
      for (const [id, client] of this.clients) {
        if (match && this.room.is_detached(id)) continue;
        this.#send(id, client, msg);
      }
    },
    deliver: (msg) => this.host.receive(msg),
    send: (id, msg) => {
      const client = this.clients.get(id);
      if (client) this.#send(id, client, msg);
    },
  };

  #send(id, client, msg) {
    if (client === this.host) client.receive(msg);
    else this.edges.get(id).down.send(msg, (m) => client.receive(m));
  }
}
