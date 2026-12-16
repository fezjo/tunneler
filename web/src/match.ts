import { Game } from './wasm/pkg/tunneler_wasm.js';
import { editRules, rulesOf } from './rules';
import { TICKS_PER_SECOND } from './clock';
import { randomSeed } from './math';
import { paletteColors } from './palette';
import { rosterConfig, rosterNames } from './roster';
import { BTN_FIRE, matchState, SIM } from './wire.ts';
import { recordDebugTick } from './debug';
import { Cheat, Config } from './proto/tunneler';
import { discardShape, shape } from './net/shape';
import { drawOverview } from './render';
import { preRoundTitle, summaryTitle } from './round';
import { faithfulSetup, type MatchSetup } from './ui/setup';
import { configKey } from './configkey';
import { overScreen } from './ui/stats';
import { drawnGame } from './predict';
import { OnlineSim } from './online.ts';
import { notify } from './ui/notify';
import { checkForUpdate } from './update';
import { add, mark, record } from './pipeline';
import type { Client } from './client';

/// The between-round page holds for 15 s, its last 1.5 s the pre-round page; a
/// fire press from any player, or a tap outside the table, cuts a second off it.
const ROUND_SCREEN_MS = (SIM.roundHoldTicks * 1000) / TICKS_PER_SECOND;
const ROUND_SCREEN_SKIP_MS = 1000;
const PRE_ROUND_MS = 1500;
const PRE_ROUND_TICKS = Math.round((PRE_ROUND_MS / 1000) * TICKS_PER_SECOND);

export interface LocalArgs {
  config: Config;
  players: number;
  names: string[];
}

export class Match {
  readonly stepMs = 1000 / TICKS_PER_SECOND;

  readonly sim: OnlineSim;
  private pendingMapEdits: Cheat[] = [];
  private snapshotWarned = false;

  /// The round whose between-round summary is up, or -1. `roundEndTicks` is the
  /// wind-down length first seen, so the summary can wait out the explosion.
  roundShown = -1;
  roundEndTicks = 0;
  /// The match-over summary is up, so a tap leaves it: online back to the room
  /// lobby, local to where the match started.
  finalStats = false;
  /// A local match is held on the between-round screen, counting down.
  roundScreenFrozen = false;
  roundScreenPhase: 'summary' | 'pre' = 'summary';
  roundScreenMs = 0;
  roundScreenFire: boolean[] = [];

  constructor(readonly client: Client) {
    this.sim = new OnlineSim(this);
  }

  now(): number {
    return performance.now();
  }

  localButtons(): number[] {
    const c = this.client;
    return Array.from({ length: c.locals }, (_, i) => (c.menuOpen() ? 0 : c.input.buttons(i)));
  }

  beforeStep(game: Game, buttons: number[]): void {
    this.client.measure?.applied(buttons);
    this.applyDueMapEdits(game);
  }

  private applyDueMapEdits(game: Game): void {
    while (this.pendingMapEdits.length > 0 && this.pendingMapEdits[0].tick <= game.tick()) {
      game.apply_cheat(Cheat.encode(this.pendingMapEdits.shift()!).finish());
    }
  }

  stepped(game: Game): void {
    const c = this.client;
    recordDebugTick(c, game);
    c.replay.observe(game);
    if (this.remoteInterp()) c.interp.record(game);
    c.botPlans.flush(game.tick());
  }

  unreadableSnapshot(): void {
    if (this.snapshotWarned) return;
    this.snapshotWarned = true;
    notify('the server sent a snapshot this page cannot read; its build is out of date', 'negative');
  }

  private newGame(config: Config): Game {
    return Game.from_config(Config.encode(config).finish());
  }

  resetRoundScreen(): void {
    const c = this.client;
    this.roundShown = -1;
    this.roundEndTicks = 0;
    this.finalStats = false;
    this.resetRoundHold();
    c.roundScreen.hide();
  }

  resetRoundHold(): void {
    this.roundScreenFrozen = false;
    this.roundScreenPhase = 'summary';
    this.roundScreenMs = 0;
    this.roundScreenFire = [];
  }

  beginMatch(): void {
    const c = this.client;
    void checkForUpdate();
    c.state.running = true;
    c.state.userPaused = false;
    c.state.onlinePaused = false;
    c.state.acc = 0;
    c.session?.latency.reset();
    this.sim.begin();
    this.pendingMapEdits = [];
    this.resetRoundScreen();
    c.interp.reset();
    if (c.state.game) c.replay.reset(c.state.game);
    c.history.begin(c.names);
    c.lobby.hide();
    c.over.hidden = true;
    c.input.clear();
    c.proboj.applyDefaults();
  }

  startLocalGame(args: LocalArgs): void {
    const c = this.client;
    c.closeSession();
    void c.screen.applyScreen();
    c.state.gameConfig = '';
    c.lastLocalArgs = args;
    c.state.newMatch();
    c.botPlans.clear();
    c.seed = args.config.rules!.seed >>> 0;
    c.speed = 1;
    c.locals = args.players;
    c.touch.setPlayers(c.locals);
    c.input.setPlayers(c.locals);
    c.renderer.setLocal(null);
    c.renderer.setBotSlots(null);
    const tanks = args.config.drivers.length;
    c.matchColors = args.config.colors.slice(0, tanks);
    c.renderer.setColors(c.matchColors);
    c.names = args.names.slice(0, tanks);
    c.renderer.setNames(c.names);
    c.state.game = this.newGame(args.config);
    c.syncRenderOptions();
    this.beginMatch();
    c.state.onlinePaused = false;
    c.menu.hidden = true;
    c.pause.reset();
    c.sound.resume();
    c.refreshCheats();
  }

  startClassic(): void {
    const c = this.client;
    c.matchOrigin = 'menu';
    const roster = {
      setup: faithfulSetup(randomSeed()),
      players: 2,
      bots: 0,
      teams: 2,
      teamOf: [0, 1],
      colorOf: [0, 1],
    };
    this.startLocalGame({
      config: rosterConfig(roster),
      players: 2,
      names: c.settings.names.slice(0, 2),
    });
  }

  startLocalFromSetup(): void {
    const c = this.client;
    c.matchOrigin = 'local';
    const roster = c.roster;
    this.startLocalGame({
      config: rosterConfig(roster),
      players: roster.players,
      names: rosterNames(roster, c.settings.names),
    });
    roster.setup.seed = randomSeed();
  }

  stepLocalTick(game: Game): void {
    const c = this.client;
    const started = mark();
    for (let p = 0; p < c.locals; p++) game.set_input(p, c.input.buttons(p));
    const botsAt = c.roster.bots > 0 ? mark() : 0;
    if (c.state.botsFrozen) game.observe_bots();
    else game.run_bots();
    const botsMs = add('bots', botsAt);
    const stepAt = mark();
    game.step();
    const stepMs = add('step', stepAt);
    c.replay.observe(game);
    const tickMs = add('tick', started);
    record('tick-other', Math.max(0, tickMs - botsMs - stepMs));
  }

  advanceLocal(current: Game, dt: number): void {
    const c = this.client;
    const step = this.stepMs / c.speed;
    c.state.acc += dt;
    for (let i = 0; c.state.acc >= step && i < Math.max(1, 8 * c.speed); i++) {
      this.stepLocalTick(current);
      c.state.acc -= step;
    }
    if (c.state.acc > step) c.state.acc = 0;
    c.botPlans.poll();
  }

  advanceOnline(current: Game): void {
    const c = this.client;
    if (!c.net) return;
    this.consumeOnline(current);
    this.sim.advance(current);
  }

  /// Apply a server map edit in place. The confirmed sim gets it when it
  /// reaches the edit's tick; the predicted copy picks it up on its next
  /// rebase.
  applyMapEdit(cheat: Cheat): void {
    const game = this.client.state.game;
    if (this.client.session?.detached || game === null) return;
    this.pendingMapEdits.push(cheat);
    this.applyDueMapEdits(game);
  }

  predictionRtt(): number {
    const net = this.client.net;
    const measured = net?.predictionRtt() ?? 0;
    const configured = shape.enabled ? shape.latency + shape.jitter + shape.spike : 0;
    return net?.shapedRtt === false ? measured + configured : Math.max(measured, configured);
  }

  /// The match is frozen by a pause, a round page, or a debug hold, so the copy
  /// must not advance or stamp future inputs.
  held(): boolean {
    const c = this.client;
    return c.frozen || c.roundScreen.visible || c.botPlans.enabled;
  }

  predictionOn(): boolean {
    const c = this.client;
    return (
      c.predictLocal() &&
      c.online &&
      c.state.running &&
      c.locals > 0 &&
      c.net?.ticksOnArrival === true &&
      c.net.predictsLocally !== false
    );
  }

  /// The sources for remote tanks. They never come from the predicted copy;
  /// interpolation smooths the confirmed stream. A spectator and the host of a
  /// peer room cannot predict, but still draw the room's remote tanks from the
  /// interpolated stream while the room has prediction on.
  remoteInterp(): boolean {
    const c = this.client;
    if (!c.net) return false;
    if (
      c.net.ticksOnArrival === true &&
      (c.predictLocal() || c.roomPredictLocal())
    ) {
      return true;
    }
    return c.state.game !== null && rulesOf(c.state.game).interpolateRemote;
  }

  predictedTick(): number | null {
    return this.sim.copy?.tick() ?? null;
  }

  predictedTanks(): number[] | null {
    return this.sim.copy ? Array.from(this.sim.copy.tank_data()) : null;
  }

  /// The sim to draw: the predicted copy while one is live, else the confirmed.
  predictedGame(current: Game): Game {
    return drawnGame(this.sim.copy, current, this.held());
  }

  sendInputNow(): void {
    const c = this.client;
    if (c.state.running && c.state.game && c.net) this.sim.sendInput();
  }

  consumeOnline(current: Game): void {
    this.sim.consume(current);
    if (document.hidden) current.take_sounds();
  }

  finish(): void {
    const c = this.client;
    if (!c.state.game) return;
    this.sim.resetPrediction();
    c.state.running = false;
    c.sound.stop();
    this.resetRoundScreen();
    const screen = overScreen(c.state.game, c.names, c.matchColors);
    c.overTitle.textContent = screen.title;
    c.overStats.innerHTML = screen.stats;
    drawOverview(c.overMapCtx, c.state.game, c.matchColors);
    c.over.hidden = false;
  }

  /// The overview is the first end screen; this detailed one is the second.
  showFinalStats(): void {
    const c = this.client;
    if (!c.state.game) return;
    c.over.hidden = true;
    this.finalStats = true;
    c.roundScreen.show(
      c.state.game,
      c.names,
      c.matchColors,
      overScreen(c.state.game, c.names, c.matchColors).title,
      'final stats',
      c.replay.best(),
    );
  }

  /// Cover the whole wind-down, then show the round summary once the next round
  /// is set up: the death explosion plays out first, in full. The match's last
  /// round skips it: its summary is the second end screen. A local match then
  /// holds the summary open until its clock runs out.
  updateRoundScreen(current: Game): void {
    const c = this.client;
    const state = matchState(current);
    const end = current.round_end();
    if (c.blocked) return;
    if (end > 0) {
      if (!state.over) this.roundEndTicks = Math.max(this.roundEndTicks, end);
      return;
    }
    if (state.over || this.roundEndTicks === 0 || this.roundShown === state.round) return;
    this.roundScreenPhase = 'summary';
    c.roundScreen.show(
      current,
      c.names,
      c.matchColors,
      summaryTitle(state.round),
      '',
      c.replay.best(),
    );
    this.roundShown = state.round;
    // The server cleared its queued inputs when the round ended. Drop the
    // predicted copy and make the next send carry the current buttons.
    this.sim.resetPrediction();
    if (!c.online) {
      this.roundScreenFrozen = true;
      this.roundScreenMs = ROUND_SCREEN_MS - PRE_ROUND_MS;
      this.roundScreenFire = Array.from(
        { length: c.locals },
        (_, p) => (c.input.buttons(p) & BTN_FIRE) !== 0,
      );
    }
  }

  /// While the local between-round screen is held, the sim is frozen and only
  /// the clock moves. The summary runs down first, then the short pre-round
  /// page. A fire press or any tap skips the pre-round and cuts a second off
  /// the summary.
  stepRoundScreen(dt: number): void {
    const c = this.client;
    this.roundScreenMs -= dt;
    for (let p = 0; p < c.locals; p++) {
      const fire = (c.input.buttons(p) & BTN_FIRE) !== 0;
      if (fire && !this.roundScreenFire[p]) this.advanceRoundScreen();
      this.roundScreenFire[p] = fire;
    }
    if (this.roundScreenPhase === 'summary') {
      c.roundScreen.setTimer(
        Math.max(0, Math.ceil((this.roundScreenMs + PRE_ROUND_MS) / 1000)),
      );
    }
    if (this.roundScreenMs > 0) return;
    if (this.roundScreenPhase === 'summary' && this.roundShown >= 0) {
      this.roundScreenPhase = 'pre';
      this.roundScreenMs = PRE_ROUND_MS;
      c.roundScreen.showPreRound(preRoundTitle(this.roundShown));
      return;
    }
    this.resetRoundScreen();
    c.state.acc = 0;
  }

  private advanceRoundScreen(): void {
    if (this.roundScreenPhase === 'pre') this.roundScreenMs = 0;
    else this.roundScreenMs -= ROUND_SCREEN_SKIP_MS;
  }

  tapRoundScreen(): void {
    const c = this.client;
    if (this.finalStats) this.dismissFinalStats();
    else if (this.roundScreenFrozen) this.advanceRoundScreen();
    else if (c.online && c.state.running) c.net?.skipHold();
  }

  /// Leaving the final stats screen. Online players stay in the room and drop
  /// back into its lobby; a local match returns to where it started.
  dismissFinalStats(): void {
    if (this.client.online) this.netStopped();
    else this.client.leaveLocalMatch();
  }

  netStart(config: Config): void {
    const c = this.client;
    const s = c.session;
    if (!s) return;
    c.state.game = this.newGame(config);
    c.syncRenderOptions();
    c.state.gameConfig = configKey(config);
    c.state.newMatch();
    c.botPlans.clear();
    c.seed = config.rules!.seed;
    c.speed = 1;
    c.matchColors = paletteColors(config.colors, config.teamOfTank);
    c.renderer.setColors(c.matchColors);
    if (s.net) s.net.pending.length = 0;
    s.detached = false;
    this.beginMatch();
    c.refreshCheats();
  }

  netSnapshot(config: Config, tick: number, state: Uint8Array, force = false): void {
    const c = this.client;
    const gate = this.sim.gateSnapshot(config, force);
    if (gate === 'detached') return;
    const fresh = gate === 'fresh';
    let game = c.state.game;
    if (fresh) {
      game = this.newGame(config);
      c.state.game = game;
      c.state.gameConfig = configKey(config);
      c.botPlans.clear();
      c.seed = config.rules!.seed;
      c.refreshCheats();
      c.proboj.applyDefaults();
      c.replay.flush();
      this.pendingMapEdits = [];
      this.resetRoundScreen();
    }
    if (!game) return;
    c.matchColors = paletteColors(config.colors, config.teamOfTank);
    c.renderer.setColors(c.matchColors);
    if (fresh) c.history.begin(c.names);
    const adopted = this.sim.adoptSnapshot(game, { config, tick, state, force, fresh });
    if (adopted === null) return;
    const { localTick, moved, ms } = adopted;
    this.pendingMapEdits = this.pendingMapEdits.filter((edit) => edit.tick > tick);
    c.logEvent(`snap apply ${tick} local ${localTick} ${ms.toFixed(1)}ms${force ? ' force' : ''}`);
    if (fresh) c.replay.reset(game);
    else if (moved) c.replay.jump(game);
    if (fresh || force || moved) {
      c.interp.reset();
      if (rulesOf(game).interpolateRemote) c.interp.record(game);
    }
    if (force) this.resetRoundScreen();
    c.palette.refresh();
    c.state.running = true;
    c.state.userPaused = false;
    c.state.acc = 0;
    c.botPlans.flush(game.tick());
    c.lobby.hide();
    c.over.hidden = true;
  }

  /// The view and next-round options a running match can change without a
  /// snapshot.
  applyLiveOptions(options: MatchSetup): void {
    const game = this.client.state.game;
    if (!game) return;
    const { predictLocal, interpolateRemote } = rulesOf(game);
    editRules(game, { ...options, predictLocal, interpolateRemote });
    this.client.applyRenderOptions();
  }

  netPause(paused: boolean, silent: boolean): void {
    const c = this.client;
    if (c.session?.detached) return;
    const was = c.state.onlinePaused;
    c.state.onlinePaused = paused;
    if (paused && !silent && c.state.running) {
      if (!c.pause.isOpen) c.pause.show();
    } else if (!paused && was && c.pause.isOpen && c.online) {
      c.pause.hide();
    }
    c.pause.renderButtons();
    c.palette.refresh();
  }

  /// The server's between-round page: ticks left before the next round starts,
  /// or 0 to drop it. Every client counts down the same clock. The pre-round
  /// page fills the hold's last `PRE_ROUND_TICKS`.
  netBetween(ticksLeft: number): void {
    const c = this.client;
    if (c.session?.detached) return;
    if (ticksLeft === 0) {
      c.roundScreen.hide();
      this.roundScreenPhase = 'summary';
      this.roundEndTicks = 0;
      this.finalStats = false;
    } else if (ticksLeft <= PRE_ROUND_TICKS && c.state.game) {
      if (this.roundScreenPhase === 'summary') {
        this.roundScreenPhase = 'pre';
        c.roundScreen.showPreRound(preRoundTitle(matchState(c.state.game).round));
      }
    } else if (this.roundScreenPhase === 'summary') {
      if (!c.roundScreen.visible && c.state.game) {
        const round = matchState(c.state.game).round;
        c.roundScreen.show(c.state.game, c.names, c.matchColors, summaryTitle(round), '', c.replay.best());
        this.roundShown = round;
        this.sim.resetPrediction();
      }
      c.roundScreen.setTimer(Math.ceil(ticksLeft / TICKS_PER_SECOND));
    }
  }

  netStopped(): void {
    const c = this.client;
    const s = c.session;
    if (!s) return;
    this.sim.resetPrediction();
    this.pendingMapEdits = [];
    discardShape();
    s.detached = false;
    c.state.clear();
    c.replay.flush();
    c.resetMatchView();
    c.replay.clear();
    c.history.end();
    c.pause.reset();
    c.menu.hidden = true;
    c.lobby.show();
    c.setStatus('');
    c.input.clear();
  }
}
