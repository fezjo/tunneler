import {
  applyMatchTraffic,
  BTN_DOWN,
  BTN_FIRE,
  BTN_LEFT,
  BTN_RIGHT,
  BTN_UP,
  Cheat,
  Config,
  configKey,
  editRules,
  Game,
  InputSender,
  OnlineSim,
} from './modules.mjs';
import { splitmix } from './network.mjs';

const FRAME_MS = 1000 / 60;
const FRAME_JITTER_MS = 2;
const REPORT_MS = 1000;
const LATENCY_UNKNOWN = 0xffffffff;
const INTERP_DELAY_TICKS = 2;
const DIRECTIONS = [0, BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT, BTN_UP | BTN_LEFT, BTN_DOWN | BTN_RIGHT];

/// The transport as the client sees it: what the carrier offers, with the real
/// input de-duplication in front.
class FakeNet {
  pending = [];
  you = 0;
  ticksOnArrival = true;
  predictsLocally = true;
  #sender = new InputSender();

  constructor(port) {
    this.port = port;
  }

  send(message) {
    this.port.up(message);
    return true;
  }

  sendInput(buttons, tick) {
    this.#sender.send(buttons, tick, (message) => this.send(message));
  }

  resendInput() {
    this.#sender.forget();
  }

  resync() {
    this.port.client.resyncs += 1;
    this.pending.length = 0;
    this.send({ resync: {} });
  }

  predictionRtt() {
    return this.port.rtt;
  }
}

export function walk(client, slot) {
  if (client.rng() > 0.05) return client.buttons[slot] ?? 0;
  const dir = DIRECTIONS[Math.floor(client.rng() * DIRECTIONS.length)];
  return dir | (client.rng() < 0.3 ? BTN_FIRE : 0);
}

/// One browser tab playing online: the real OnlineSim and wasm Game, driven by
/// a fake frame loop, fake input and whatever the carrier delivers.
export class VirtualClient {
  game = null;
  running = false;
  state = this;
  paused = false;
  roundVisible = false;
  detached = false;
  lobby = null;
  config = null;
  gameConfig = '';
  speed = 1;
  measure = null;
  replay = { observe() {} };
  buttons = [0];
  script = walk;
  resyncs = 0;
  adoptions = [];
  log = [];
  errors = [];
  background = false;
  lastStepped = undefined;

  #edits = [];
  #chain = Promise.resolve();
  #roundEndTicks = 0;
  #roundShown = -1;
  #reported = -Infinity;

  constructor(world, { name, locals = 1, seed, script }) {
    this.world = world;
    this.name = name;
    this.locals = locals;
    this.rng = splitmix(seed);
    if (script) this.script = script;
    this.sim = new OnlineSim(this);
    this.handlers = this.#handlers();
  }

  attach(port) {
    port.client = this;
    this.net = new FakeNet(port);
    this.net.predictsLocally = port.predictsLocally;
  }

  receive(msg) {
    this.#chain = this.#chain.then(() => this.#apply(msg)).catch((err) => this.errors.push(err));
  }

  async idle() {
    let seen;
    do {
      seen = this.#chain;
      await seen;
    } while (seen !== this.#chain);
  }

  start() {
    this.world.clock.setTimeout(() => this.#frame(), FRAME_MS * this.rng());
  }

  get client() {
    return this;
  }

  get session() {
    return this;
  }

  localSlots() {
    let slot = 0;
    const mine = [];
    for (const player of this.lobby?.players ?? []) {
      for (let k = 0; k < player.locals; k++) if (player.id === this.net.you) mine.push(slot + k);
      slot += player.locals;
    }
    return mine;
  }

  get predictLocal() {
    return this.config?.rules?.predictLocal ?? false;
  }

  predictionOn() {
    return (
      this.predictLocal &&
      this.running &&
      this.locals > 0 &&
      this.net.ticksOnArrival &&
      this.net.predictsLocally
    );
  }

  held() {
    return this.paused || this.roundVisible;
  }

  now() {
    return this.world.clock.now;
  }

  localButtons() {
    return this.buttons.slice();
  }

  predictionRtt() {
    return this.net.predictionRtt() ?? 0;
  }

  logEvent(text) {
    this.log.push(`${this.now().toFixed(0)} ${text}`);
  }

  beforeStep(game) {
    this.#applyDueEdits(game);
  }

  #applyDueEdits(game) {
    while (this.#edits.length > 0 && this.#edits[0].tick <= game.tick()) {
      game.apply_cheat(Cheat.encode(this.#edits.shift()).finish());
    }
  }

  stepped(game) {
    this.world.monitor.stepped(this, game);
  }

  syncRenderOptions() {
    editRules(this.game, {
      predictLocal: this.predictLocal,
      interpolateRemote: this.config.rules.interpolateRemote,
    });
  }

  unreadableSnapshot() {
    this.errors.push(new Error('unreadable snapshot'));
  }

  #handlers() {
    return {
      inputs: () => {
        if (this.net.ticksOnArrival && this.running && this.game) this.sim.consume(this.game);
      },
      hash: (tick, value) => {
        this.sim.expectedHashes.set(tick, value >>> 0);
        if (this.running && this.game?.tick() === tick) this.sim.compareHash(this.game);
      },
      wantsPeriodicSnapshot: (tick) => this.sim.wantsPeriodicSnapshot(tick),
      snapshot: (config, tick, state, restore, periodic) =>
        this.#snapshot(config, tick, state, restore, periodic),
      pause: (paused) => {
        this.paused = paused;
      },
      between: (ticksLeft) => this.#between(ticksLeft),
      event: () => {},
      speed: () => {},
      botsFrozen: () => {},
      botDebug: () => {},
      mapEdit: (edit) => this.#mapEdit(edit),
      latency: () => {},
    };
  }

  #mapEdit(edit) {
    this.#edits.push(edit);
    this.#applyDueEdits(this.game);
  }

  async #apply(msg) {
    if (await applyMatchTraffic(msg, this.net.pending, this.handlers)) return;
    if (msg.welcome) this.net.you = msg.welcome.id;
    else if (msg.lobby) this.lobby = msg.lobby;
    else if (msg.start?.config) this.#startMatch(msg.start.config);
    else if (msg.matchStopped) this.running = false;
  }

  #newGame(config) {
    this.config = config;
    this.gameConfig = configKey(config);
    this.game = Game.from_config(Config.encode(config).finish());
    this.#roundEndTicks = 0;
    this.#roundShown = -1;
    this.roundVisible = false;
    this.syncRenderOptions();
    return this.game;
  }

  #startMatch(config) {
    this.#newGame(config);
    this.net.pending.length = 0;
    this.detached = false;
    this.sim.begin();
    this.lastStepped = 0;
    this.running = true;
    this.paused = false;
  }

  #snapshot(config, tick, state, restore, periodic) {
    const gate = this.sim.gateSnapshot(config, restore);
    if (gate === 'detached') return;
    const fresh = gate === 'fresh';
    const game = fresh ? this.#newGame(config) : this.game;
    const adopted = this.sim.adoptSnapshot(game, { config, tick, state, force: restore, fresh });
    if (adopted === null) return;
    this.lastStepped = game.tick();
    this.adoptions.push({ at: this.now(), tick, periodic, restore, localTick: adopted.localTick });
    if (restore) this.roundVisible = false;
    this.running = true;
    this.paused = false;
  }

  #between(ticksLeft) {
    if (ticksLeft === 0) {
      this.roundVisible = false;
      this.#roundEndTicks = 0;
    } else if (!this.roundVisible && this.game) {
      this.roundVisible = true;
      this.#roundShown = this.game.match_state()[0];
      this.sim.resetPrediction();
    }
  }

  #updateRound() {
    const state = this.game.match_state();
    const end = this.game.round_end();
    if (end > 0) {
      if (!state[1]) this.#roundEndTicks = Math.max(this.#roundEndTicks, end);
      return;
    }
    if (state[1] || this.#roundEndTicks === 0 || this.#roundShown === state[0]) return;
    this.roundVisible = true;
    this.#roundShown = state[0];
    this.sim.resetPrediction();
  }

  #report() {
    if (this.now() - this.#reported < REPORT_MS) return;
    this.#reported = this.now();
    const { port } = this.net;
    const ms = port.rtt === null ? LATENCY_UNKNOWN : Math.round(port.reportMs);
    const interp = this.predictLocal ? INTERP_DELAY_TICKS : 0;
    this.net.send({ latencyReport: { ms, interp, jitter: port.jitter } });
  }

  #frame() {
    this.world.clock.setTimeout(
      () => this.#frame(),
      FRAME_MS + (this.rng() - 0.5) * 2 * FRAME_JITTER_MS,
    );
    if (this.background || !this.running || !this.game) return;
    this.#report();
    this.sim.hold();
    if (this.paused) return;
    this.buttons = Array.from({ length: this.locals }, (_, slot) => this.script(this, slot));
    this.sim.consume(this.game);
    this.sim.advance(this.game);
    this.world.monitor.predicted(this);
    this.#updateRound();
    if (this.game.match_state()[1] && this.game.round_end() === 0) {
      this.running = false;
      this.sim.resetPrediction();
    }
  }
}
