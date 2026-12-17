import { footprint, has_ai, sim_build } from './wasm/pkg/tunneler_wasm.js';
import { editRules, rulesOf } from './rules';
import { buildCheats, cheatMessage, type CheatContext } from './ui/cheats';
import { cheatContext } from './ui/cheatcontext';
import { CommandPalette, type Command } from './ui/commands';
import { replayCommands } from './ui/replaycommands';
import { armLogo } from './ui/egg';
import { Input } from './input';
import { installKeys } from './keys';
import { Interp } from './interp';
import { installDebugHooks } from './debug';
import { matchState, TANK_ALIVE, TANK_DIR, TANK_STRIDE } from './wire';
import { announceLocalRooms } from './net/lan';
import { clamp, randomSeed } from './math';
import { MAX_SPEED, MIN_SPEED } from './clock';
import { cleanName } from './names';
import { Net, type NetEvents, type NetState, type Transport } from './net/net';
import { P2p } from './net/p2p';
import {
  connectTarget,
  hostRoomId,
  roomTarget,
  setHostRoomId,
  setHostRoomKind,
  type RoomKind,
} from './net/session';
import { discardShape } from './net/shape';
import { randomRoomCode } from './net/move';
import { OnlineSession } from './onlinesession';
import { Measure } from './measure';
import { EventLog } from './eventlog';
import { enablePipeline, record } from './pipeline';
import { CheatOp, type Player } from './proto/tunneler';
import { COLOR_COUNT, TONE_COUNT } from './palette';
import { notify } from './ui/notify';
import { OVERVIEW_H, OVERVIEW_W } from './layout';
import { Renderer, tankSprite } from './render';
import { ReplayRecorder } from './replay/replay';
import { HistoryStore } from './replay/history';
import { ReplayViewer } from './ui/replayviewer';
import { RoundScreen } from './ui/roundscreen';
import { Display } from './ui/display';
import { RulesScreen } from './ui/rules';
import { chosenChoice, detectLocalServer, setChosen } from './net/server';
import {
  loadSettings,
  resolveOption,
  saveSettings,
  type PredictionSetting,
  type Settings,
} from './ui/settings';
import { copyMatchOptions, defaultSetup, el, type MatchSetup } from './ui/setup';
import { Soundboard } from './sound';
import { statsLine } from './ui/stats';
import { TouchControls } from './ui/touch';
import { Lobby } from './ui/lobby';
import { Pause } from './ui/pause';
import { Match, type LocalArgs } from './match';
import { MatchState } from './matchstate';
import { BotPlans } from './botplans';
import { Proboj } from './proboj';
import { assignTeams, type LocalRoster } from './roster';

/// How a peer match is carried, for the in-game status line.
function peerPath(net: Transport | null): string {
  if (!(net instanceof P2p) || !net.path) return '';
  return ` · ${net.path === 'lan' ? 'on the lan' : 'direct'}`;
}

export class Client {
  status: HTMLDivElement;
  menu: HTMLDivElement;
  over: HTMLDivElement;
  overTitle: HTMLHeadingElement;
  overStats: HTMLDivElement;
  overMapCtx: CanvasRenderingContext2D;

  menuReplays: HTMLButtonElement;


  screenButtons: HTMLDivElement;
  screenFullscreen: HTMLButtonElement;
  screenOrientation: HTMLButtonElement;

  settings: Settings;
  footprints: Int32Array[];
  renderer: Renderer;
  tankSprites: string[];
  roundScreen: RoundScreen;
  input: Input;
  touch: TouchControls;
  sound: Soundboard;
  params: URLSearchParams;
  /// Test/debug pages record each confirmed tick's tanks and expose them.
  debugging = false;
  pause: Pause;
  screen: Display;
  rules: RulesScreen;
  lobby: Lobby;
  match: Match;
  replay = new ReplayRecorder();
  interp = new Interp();
  private remotePose = (tank: number, now: number) =>
    this.interp.pose(tank, now) ?? this.remoteConfirmedPose(tank);
  private remoteConfirmedPose = (tank: number) => {
    const game = this.state.game;
    if (!game) return null;
    const tanks = game.tank_data();
    const base = tank * TANK_STRIDE;
    if (base + TANK_ALIVE >= tanks.length) return null;
    const positions = game.tank_draw_positions();
    const at = tank * 2;
    if (at + 1 >= positions.length) return null;
    return {
      x: positions[at],
      y: positions[at + 1],
      dir: tanks[base + TANK_DIR],
      alive: tanks[base + TANK_ALIVE] !== 0,
      interpolated: false,
    };
  };
  history = new HistoryStore();
  replays: ReplayViewer;
  palette: CommandPalette;

  readonly state = new MatchState();
  readonly botPlans = new BotPlans(this);
  readonly proboj = new Proboj(this);
  session: OnlineSession | null = null;

  get net(): Transport | null {
    return this.session?.net ?? null;
  }

  localBotCount(): number {
    return this.aiEnabled ? this.roster.bots : 0;
  }

  assignLocalTeams(): void {
    assignTeams(this.roster, this.localBotCount());
  }

  /// The prediction state last applied to the render options, so a room change
  /// resets the predicted copy.
  private renderPrediction: boolean | null = null;
  /// Where the running match was started from, so pause can quit back to it.
  matchOrigin: 'menu' | 'local' | 'lobby' = 'menu';
  private buildWarned = false;
  seed = 1;
  speed = 1;
  showOverview = false;
  overviewPane = false;
  zoomFactor = 2;
  zoomedOut = false;
  revealDarkness = false;
  showTick = false;
  showNames = false;
  private placedTouch = -1;
  private touchShown = false;
  integerScale = false;
  private statsText = '';
  private frameKey = '';
  pixelScale = 4;
  /// Quarter turns the page is turned by, so a push reaches the stick's own
  /// frame even when the whole page is sideways.
  pageTurn = 0;
  last = performance.now();
  measure: Measure | null = null;
  eventLog: EventLog | null = null;
  locals = 1;
  matchColors: number[] = [];
  gameConfig = '';
  names: string[] = ['PLAYER 1', 'PLAYER 2'];
  /// Which half of the lobby is showing: the local setup or the online room.
  lobbyMode: 'local' | 'online' = 'online';
  roster: LocalRoster;
  readonly aiEnabled = has_ai();
  lastLocalArgs: LocalArgs | null = null;

  constructor() {
    this.status = el<HTMLDivElement>('status');
    this.menu = el<HTMLDivElement>('menu');
    const logo = el<HTMLHeadingElement>('logo');
    this.over = el<HTMLDivElement>('over');
    this.overTitle = el<HTMLHeadingElement>('over-title');
    this.overStats = el<HTMLDivElement>('over-stats');
    const overMap = el<HTMLCanvasElement>('over-map');
    this.overMapCtx = overMap.getContext('2d')!;
    overMap.width = OVERVIEW_W;
    overMap.height = OVERVIEW_H;
    const roundScreenRoot = el<HTMLDivElement>('round-screen');

    const menuClassic = el<HTMLButtonElement>('menu-classic');
    const menuPlay = el<HTMLButtonElement>('menu-play');
    const menuRules = el<HTMLButtonElement>('menu-rules');
    const menuOptions = el<HTMLButtonElement>('menu-options');
    this.menuReplays = el<HTMLButtonElement>('menu-replays');

    const optionsClose = el<HTMLButtonElement>('options-close');
    const optionsReset = el<HTMLButtonElement>('options-reset');
    const touchRoot = el<HTMLDivElement>('touch');
    this.screenButtons = el<HTMLDivElement>('screen-buttons');
    this.screenFullscreen = el<HTMLButtonElement>('screen-fullscreen');
    this.screenOrientation = el<HTMLButtonElement>('screen-orientation');

    this.settings = loadSettings();
    this.footprints = Array.from({ length: 8 }, (_, dir) => footprint(dir));
    this.renderer = new Renderer(el<HTMLDivElement>('frame'), this.footprints);
    this.renderer.setLatency(() => this.session?.latency.latencyLabels() ?? null);
    this.renderer.setNames(this.names);
    this.setShowNames(this.settings.options.showNames);
    this.tankSprites = Array.from({ length: COLOR_COUNT * TONE_COUNT }, (_, color) =>
      tankSprite(color, this.footprints[0], 3),
    );
    this.replay.onRound = (log) => this.history.add(log);
    this.history.onError = (message) => notify(message, 'negative');
    this.replays = new ReplayViewer(
      el<HTMLDivElement>('replays'),
      this.footprints,
      this.history,
      () => {
        const options = this.settings.options;
        return {
          names: this.showNames || options.probojUi,
          plans: !options.probojUi || options.probojBotPlans,
          zoomOut: options.probojUi && options.probojZoomOut,
          zoomFactor: this.zoomFactor,
          mapPane: options.probojUi && options.probojMapPane,
        };
      },
    );
    this.replays.onOpen = () => this.refreshCheats();
    this.replays.onClose = () => {
      this.palette.close();
      this.refreshCheats();
      this.menu.hidden = false;
    };
    this.roundScreen = new RoundScreen(roundScreenRoot, this.footprints, () => this.showNames);
    this.input = new Input(this.settings.bindings);
    this.touch = new TouchControls(touchRoot);
    this.input.setTouch(this.touch);
    this.sound = new Soundboard();
    this.sound.setVolume(this.settings.options.volume / 100);
    this.sound.setEnabled(!this.settings.options.muted);

    this.params = new URLSearchParams(location.search);
    this.debugging = this.params.get('debug') === '1';
    const predict = this.params.get('predict');
    if (predict === 'follow' || predict === 'on' || predict === 'off') {
      this.settings.options.predictionOverride = predict;
    }
    if (this.params.get('direct') === '1') {
      setChosen({ kind: 'peer' });
      setHostRoomKind('peer');
    }
    if (this.params.has('face'))
      this.settings.options.faceToFace = clamp(Number(this.params.get('face')) || 0, 0, 4);
    if (this.params.has('orientation'))
      this.settings.options.orientation = clamp(
        Math.trunc(Number(this.params.get('orientation')) || 0),
        0,
        2,
      );
    this.renderer.setFace(this.settings.options.faceToFace);
    this.touch.setFace(this.settings.options.faceToFace);

    this.setIntegerScale(this.params.get('integer_scale') === '1');
    const setup = defaultSetup(randomSeed());
    copyMatchOptions(setup, this.settings.options);
    if (this.params.get('seed')) setup.seed = Number(this.params.get('seed')) >>> 0;
    this.roster = {
      setup,
      players: 2,
      bots: 0,
      teams: 2,
      teamOf: [],
      colorOf: [],
    };

    this.lobby = new Lobby(this);
    this.match = new Match(this);
    installDebugHooks(this);
    this.input.onChange = () => this.match.sendInputNow();
    this.pause = new Pause(this);
    this.screen = new Display(this);
    this.rules = new RulesScreen(this);

    this.palette = new CommandPalette();
    this.palette.onOpenChange = (open) => {
      this.input.clear();
      if (open) this.sound.stop();
    };

    window.addEventListener('resize', () => this.screen.layoutScreen());
    window.visualViewport?.addEventListener('resize', () => this.screen.layoutScreen());
    this.screen.layoutScreen();

    installKeys(this);

    armLogo(logo, () => this.pixelScale);
    menuClassic.addEventListener('click', () => this.match.startClassic());
    menuPlay.addEventListener('click', () => this.lobby.showLobby('online'));
    menuRules.addEventListener('click', () => this.rules.open());
    menuOptions.addEventListener('click', () => this.screen.openOptions());
    this.menuReplays.addEventListener('click', () => {
      this.menu.hidden = true;
      void this.replays.open();
    });

    if (this.params.get('proboj') === '1') {
      this.settings.options.probojUi = true;
    }
    this.lobby.wire();
    optionsClose.addEventListener('click', () => this.screen.closeOptions());
    optionsReset.addEventListener('click', () => this.screen.resetOptions());
    this.over.addEventListener('click', () => this.match.showFinalStats());
    roundScreenRoot.addEventListener('pointerdown', () => this.match.tapRoundScreen());
    this.screenFullscreen.addEventListener('click', () => this.screen.toggleFullscreen());
    this.screenOrientation.addEventListener('click', () => this.screen.cycleOrientation());

    this.assignLocalTeams();
    this.lobby.renderLobby();
    this.refreshCheats();
    this.applyUiMode();

    // A `?room` link opens its room, creating it on the server when no host is there yet.
    const room = (this.params.get('room') ?? '').trim().toUpperCase();
    const host =
      room !== '' && this.params.get('direct') === '1' && hostRoomId() === room;
    const spectate = this.params.get('spectate') === '1';
    const role = spectate ? 'join' : host ? 'host' : 'open';
    if (room) this.startOnline(room, role, undefined, spectate);
    setInterval(() => {
      void announceLocalRooms();
      void this.lobby.refreshRooms();
    }, 4000);

    document.body.dataset.ready = '1';
    requestAnimationFrame((now) => this.frame(now));
  }

  setIntegerScale(on: boolean): void {
    this.integerScale = on;
    this.renderer.setIntegerScale(on);
  }

  applyUiMode(): void {
    const on = this.settings.options.probojUi;
    this.menuReplays.hidden = !on;
    if (!on && this.replays.visible) this.replays.close();
    this.rules.refresh();
    this.lobby.applyUiMode();
  }

  setZoomedOut(on: boolean): void {
    this.zoomedOut = on;
    this.renderer.setZoom(on ? this.zoomFactor : 1);
  }

  setShowNames(on: boolean): void {
    this.showNames = on;
    this.renderer.setShowNames(on);
  }

  setBotsFrozen(on: boolean): void {
    this.state.botsFrozen = on;
    const g = this.state.game;
    if (!on || g === null) return;
    const tanks = g.tank_data().length / TANK_STRIDE;
    for (let slot = this.locals; slot < tanks; slot++) g.set_input(slot, 0);
  }

  resetMatchView(): void {
    this.match.sim.resetPrediction();
    this.state.reset();
    this.botPlans.clear();
    this.session?.latency.reset();
    this.over.hidden = true;
    this.pause.hide();
    this.sound.stop();
    this.match.resetRoundScreen();
  }

  private roomSetup(): MatchSetup {
    return this.session?.lobbyState?.options ?? this.roster.setup;
  }

  roomPredictLocal(): boolean {
    return this.roomSetup().predictLocal;
  }

  roomInterpolateRemote(): boolean {
    return this.roomSetup().interpolateRemote;
  }

  predictionOverride(): PredictionSetting {
    return this.settings.options.predictionOverride;
  }

  setPredictionOverride(value: PredictionSetting): void {
    this.settings.options.predictionOverride = value;
    saveSettings(this.settings);
    this.applyRenderOptions();
    this.match.sim.resetPrediction();
  }

  /// This client predicts when its own override says so, else when the room
  /// does.
  predictLocal(): boolean {
    const override = this.predictionOverride();
    return override === 'follow' ? this.roomPredictLocal() : override === 'on';
  }

  setRoomPredictLocal(on: boolean): void {
    if (this.session?.isHost) {
      this.net?.sendCheat(cheatMessage(CheatOp.ROOM_PREDICT_LOCAL, { value: +on }));
    } else {
      this.roomSetup().predictLocal = on;
      this.applyRenderOptions();
      this.lobby.renderLobby();
    }
    this.match.sim.resetPrediction();
  }

  interpolateRemote(): boolean {
    return resolveOption(this.settings.options.interpolateRemoteOverride, this.roomInterpolateRemote());
  }

  syncRenderOptions(): void {
    const g = this.state.game;
    if (g === null) return;
    editRules(g, { predictLocal: this.predictLocal(), interpolateRemote: this.interpolateRemote() });
    this.renderPrediction = this.predictLocal();
  }

  applyRenderOptions(): void {
    const g = this.state.game;
    if (g === null) return;
    const predict = this.predictLocal();
    if (this.renderPrediction !== null && this.renderPrediction !== predict) {
      this.match.sim.resetPrediction();
    }
    this.renderPrediction = predict;
    const rules = rulesOf(g);
    if (rules.predictLocal !== predict) {
      this.match.sim.resetPrediction();
      editRules(g, { predictLocal: predict });
    }
    const interpolate = this.interpolateRemote();
    if (rules.interpolateRemote !== interpolate) {
      editRules(g, { interpolateRemote: interpolate });
      this.interp.reset();
    }
  }

  setMeasure(on: boolean): void {
    if (!on) {
      this.measure?.setVisible(false);
      return;
    }
    this.measure ??= new Measure(this);
    this.measure.setVisible(true);
  }

  setEventLog(on: boolean): void {
    if (!on) {
      this.eventLog?.setVisible(false);
      return;
    }
    this.eventLog ??= new EventLog();
    this.eventLog.setVisible(true);
  }

  eventLogVisible(): boolean {
    return this.eventLog?.visible ?? false;
  }

  logEvent(text: string): void {
    this.eventLog?.add(text);
  }

  refreshCheats(): void {
    this.palette.setCommands(
      this.replays.visible ? replayCommands(this.replays) : buildCheats(this.cheatContext()),
    );
  }

  cheatCatalog(): Command[] {
    return [...buildCheats(this.cheatContext(), true), ...replayCommands(this.replays)];
  }

  cheatContext(): CheatContext {
    return cheatContext(this);
  }

  openCheats(): void {
    if (!this.state.running) return;
    this.pause.hide();
    this.palette.open();
  }

  leaveLocalMatch(): void {
    this.showMenu();
    if (this.matchOrigin === 'local') this.lobby.showLobby('local');
  }

  get online(): boolean {
    return this.session !== null;
  }

  closeSession(): void {
    const session = this.session;
    this.session = null;
    session?.close();
  }

  setStatus(text: string): void {
    this.statsText = '';
    this.frameKey = '';
    this.status.textContent = text;
  }

  private clearRoomUrl(): void {
    const url = new URL(location.href);
    for (const key of ['room', 'direct', 'spectate']) url.searchParams.delete(key);
    history.replaceState(null, '', url);
    setHostRoomId(null);
  }

  showMenu(): void {
    this.closeSession();
    this.clearRoomUrl();
    this.state.clear();
    this.botPlans.set(false);
    this.showTick = false;
    this.setShowNames(this.settings.options.showNames);
    this.match.sim.resetPrediction();
    this.replay.flush();
    this.replay.clear();
    this.history.end();
    discardShape();
    this.lobby.lobbyChanged();
    this.palette.close();
    this.screen.closeOptions();
    this.over.hidden = true;
    this.match.resetRoundScreen();
    this.lobby.hide();
    this.pause.reset();
    this.menu.hidden = false;
    this.setStatus('');
    this.input.clear();
    this.sound.stop();
    this.refreshCheats();
  }

  private onNetStatus(s: OnlineSession, state: NetState, detail?: string): void {
    this.logEvent(`net ${state}${detail ? ` ${detail}` : ''}`);
    if (state === 'lobby') {
      s.reconnect.connected = true;
    } else if (state === 'rejected') {
      this.setStatus(detail ? `error: ${detail}` : 'connection error');
      this.closeSession();
      this.clearRoomUrl();
      this.resetMatchView();
      this.lobby.lobbyChanged();
      this.menu.hidden = true;
      this.lobby.show();
      notify(detail ?? 'connection failed', 'negative');
    } else if (state === 'error') {
      this.setStatus(detail ? `error: ${detail}` : 'connection error');
      if (!this.state.running && s.lobbyState === null) {
        this.closeSession();
        this.clearRoomUrl();
        if (this.lobbyMode === 'online') notify(detail ?? 'connection error', 'negative');
      }
    } else if (state === 'closed') {
      if (this.match.finalStats && this.roundScreen.visible) this.match.resetRoundHold();
      else this.match.resetRoundScreen();
      if (!(s.net instanceof Net)) {
        this.showMenu();
        this.setStatus('the peer left');
        return;
      }
      const retry = s.reconnect.retry(Date.now());
      if (retry === 'never') return;
      if (retry === 'expired') {
        this.showMenu();
        this.setStatus('lost connection to the server');
        return;
      }
      this.setStatus('reconnecting\u2026');
      s.detached = false;
      this.match.sim.expectedHashes.clear();
      this.state.acc = 0;
      const net = s.net;
      setTimeout(() => {
        if (this.session === s && s.net === net) {
          net.connect(
            net.room || s.currentRoom,
            s.isHost,
            this.locals,
            undefined,
            this.settings.options.probojUi,
          );
        }
      }, retry);
    }
  }

  /// Save one of this client's tank names and tell the room, when it is the
  /// board on show.
  setPlayerName(slot: number, raw: string): void {
    this.settings.names[slot] = cleanName(raw, `PLAYER ${slot + 1}`);
    this.pushNames(slot);
  }

  pushNames(only?: number): void {
    saveSettings(this.settings);
    const s = this.session;
    const me = s?.lobbyState?.players.find((p) => p.id === s.net?.you);
    if (s && this.lobbyMode === 'online' && me) {
      for (let k = 0; k < me.locals; k++) {
        if (only !== undefined && k !== only) continue;
        me.names[k] = this.settings.names[k];
        s.net?.setName(this.settings.names[k], k);
      }
    }
    this.lobby.renderLobby();
  }

  /// `open` joins the code, creating it on the server when no one is hosting it yet.
  /// `moved` is this client's seat in the room the host moved away from.
  async startOnline(
    room: string,
    role: 'host' | 'join' | 'open' = 'join',
    peer?: boolean,
    spectate = false,
    moved: Player | null = null,
  ): Promise<void> {
    const code = room.trim().toUpperCase();
    if (role === 'join' && !code) {
      notify('enter a room code to join', 'negative');
      return;
    }
    setHostRoomId(null);
    this.closeSession();
    discardShape();
    const s = new OnlineSession(this, role !== 'join');
    this.session = s;
    this.matchOrigin = 'lobby';
    void this.screen.applyScreen();
    s.currentRoom = code;
    s.move.moved = moved;
    this.locals = moved?.locals ?? (spectate ? 0 : 1);
    this.touch.setPlayers(this.locals);
    this.input.setPlayers(this.locals);
    this.state.clear();
    this.replay.flush();
    this.replay.clear();
    this.history.end();
    this.match.sim.resetPrediction();
    this.lobby.lobbyChanged();
    this.match.sim.expectedHashes.clear();
    this.lobbyMode = 'online';
    this.lobby.lobbyView.model = this.lobby.lobbyModel;
    this.menu.hidden = true;
    this.over.hidden = true;
    this.lobby.show();
    void this.lobby.refreshEntrants(true);
    this.input.clear();
    this.sound.resume();
    this.refreshCheats();
    const events: NetEvents = {
      status: (state, detail) => {
        if (this.session === s) this.onNetStatus(s, state, detail);
      },
      welcome: (room, build, ai) => {
        s.serverAI = ai;
        s.currentRoom = room;
        s.move.syncRoomUrl(room);
        if (s.peerRoom && s.isHost) {
          s.move.advertisePeerRoom(room);
          setHostRoomId(room);
        }
        const mine = sim_build();
        if (!this.buildWarned && build !== mine) {
          this.buildWarned = true;
          notify(
            `server build ${build || 'unknown'} does not match this page (${mine}); rebuild the wasm and the server`,
            'negative',
          );
        }
      },
      kicked: () => {
        this.showMenu();
        this.setStatus('kicked from the room');
        notify('kicked from the room', 'negative');
      },

      lobby: (state) => {
        s.reconnect.connect();
        s.lobbyState = state;
        s.isHost = s.net?.you === state.host;
        if (s.peerRoom && !s.isHost) {
          s.move.stopAdvert();
          setHostRoomId(null);
        }
        this.applyRenderOptions();
        this.lobby.lobbyChanged();
        s.move.restoreSeat(state);
        const me = state.players.find((p) => p.id === s.net?.you);
        if (me && !s.namesSent) {
          s.namesSent = true;
          for (let k = 0; k < me.locals; k++) s.net?.setName(this.settings.names[k], k);
        }
        if (me) {
          this.locals = me.locals;
          this.touch.setPlayers(this.locals);
          this.input.setPlayers(this.locals);
        }
        this.names = [];
        let slot = 0;
        for (const p of state.players) {
          if (p.connected) {
            for (let i = 0; i < p.locals; i++) {
              this.names[slot + i] = p.names[i] ?? '';
            }
          }
          slot += p.locals;
        }
        state.bots.forEach((seat, i) => (this.names[slot + i] = seat.name || 'bot'));
        this.renderer.setNames(this.names);
        this.renderer.setBotSlots(new Set(state.bots.map((_, i) => slot + i)));
        this.renderer.setLocal(this.localSlots());
        this.lobby.renderLobby();
        this.refreshCheats();
      },
      options: (options) => {
        if (s.lobbyState) s.lobbyState.options = options;
        if (this.state.running && !s.detached) this.match.applyLiveOptions(options);
        this.lobby.renderLobby();
        this.refreshCheats();
      },
      moved: (moved) => s.move.follow(moved),

      start: (config) => this.match.netStart(config),
      wantsPeriodicSnapshot: (tick) => this.match.sim.wantsPeriodicSnapshot(tick),
      event: (text) => this.logEvent(text),
      snapshot: (config, tick, state, restore) => {
        this.match.netSnapshot(config, tick, state, restore);
      },
      hash: (tick, value) => {
        this.match.sim.expectedHashes.set(tick, value >>> 0);
        if (this.state.running && this.state.game?.tick() === tick) this.match.sim.compareHash(this.state.game);
      },
      pause: (paused, silent) => this.match.netPause(paused, silent),
      speed: (speed) => {
        this.speed = clamp(speed, MIN_SPEED, MAX_SPEED);
      },
      botsFrozen: (frozen) => this.setBotsFrozen(frozen),
      botDebug: (enabled, bots, tick) => this.botPlans.apply(enabled, bots, tick),
      mapEdit: (cheat) => this.match.applyMapEdit(cheat),
      between: (ticksLeft) => this.match.netBetween(ticksLeft),
      stopped: () => this.match.netStopped(),

      latency: (ms, interp, jitter, lag) => {
        if (!s.isHost) return;
        s.latency.latencies = ms;
        s.latency.latenciesInterp = interp;
        s.latency.latenciesJitter = jitter;
        s.latency.latenciesLag = lag;
      },
      inputs: () => {
        if (s.net?.ticksOnArrival && this.state.running && this.state.game) {
          this.match.consumeOnline(this.state.game);
        }
      },
    };
    s.netEvents = events;
    const choice = chosenChoice();
    const usePeer = peer ?? choice?.kind === 'peer';
    const kind: RoomKind = usePeer ? 'peer' : 'server';
    if (kind === 'peer' && !s.currentRoom) s.currentRoom = randomRoomCode();
    const targetRole =
      kind === 'peer'
        ? role === 'host'
          ? 'host'
          : 'join'
        : role === 'join'
          ? 'join'
          : 'host';
    s.isHost = targetRole === 'host';
    const proboj = this.settings.options.probojUi;
    const target = roomTarget(kind, s.currentRoom, targetRole, this.locals, proboj);
    s.peerRoom = kind === 'peer';
    if (role === 'host') setHostRoomKind(kind);
    s.net = connectTarget(target, events);
    this.lobby.renderLobby();
  }

  roomKind(): RoomKind {
    return this.session?.peerRoom ? 'peer' : 'server';
  }

  /// The global slots this client drives, in the room's slot order.
  localSlots(): number[] {
    const s = this.session;
    if (!s) return [];
    return s.latency
      .playerSlots()
      .filter((player) => player.id === (s.net?.you ?? 0))
      .flatMap((player) => player.slots);
  }

  get paused(): boolean {
    return this.state.userPaused || (!this.session && (this.pause.isOpen || this.palette.isOpen));
  }

  get frozen(): boolean {
    return this.paused || this.state.onlinePaused;
  }

  get blocked(): boolean {
    return this.paused || this.pause.isOpen;
  }

  get inPlay(): boolean {
    return this.state.running && !this.blocked;
  }

  menuOpen(): boolean {
    return (
      this.pause.isOpen ||
      this.palette.isOpen ||
      this.screen.optionsMenu.isOpen ||
      this.replays.visible ||
      this.rules.visible
    );
  }

  frame(now: number): void {
    const dt = now - this.last;
    this.last = now;
    const frameStart = performance.now();
    let simMs = 0;
    let drawMs = 0;
    const s = this.session;
    s?.net?.ping();
    s?.latency.syncLatencyEpoch();
    s?.latency.reportLatency(now);
    const touchVisible = this.screen.touchEnabled() && this.inPlay;
    this.touch.setVisible(touchVisible);
    const showScreenButtons = (this.screen.mobile() || this.screen.touchEnabled()) && this.inPlay;
    const firstShow = showScreenButtons && this.screenButtons.hidden;
    this.screenButtons.hidden = !showScreenButtons;
    const touchAppeared = touchVisible && !this.touchShown;
    if (
      showScreenButtons &&
      (firstShow || touchAppeared || this.placedTouch !== this.touch.layoutVersion)
    ) {
      this.placedTouch = this.touch.layoutVersion;
      this.screen.placeScreenButtons();
      requestAnimationFrame(() => {
        if (!this.screenButtons.hidden) this.screen.placeScreenButtons();
      });
    } else if (!showScreenButtons) {
      this.placedTouch = -1;
    }
    this.touchShown = touchVisible;
    const game = this.state.game;
    if (this.state.running && game) {
      this.match.sim.hold();
      const simAt = performance.now();
      if (this.match.roundScreenFrozen) {
        if (!this.paused) this.match.stepRoundScreen(dt);
      } else if (!this.paused) {
        if (s) this.match.advanceOnline(game);
        else this.match.advanceLocal(game, dt);
        this.match.updateRoundScreen(game);
        if (this.roundScreen.visible) {
          game.take_sounds();
          this.sound.stop();
        } else {
          this.sound.push(game.take_sounds());
        }
        if (matchState(game).over && game.round_end() === 0) this.match.finish();
      }
      simMs = performance.now() - simAt;
      const view = this.match.predictedGame(game);
      this.renderer.setRemotePose(
        this.botPlans.enabled ? null : this.match.remoteInterp() ? this.remotePose : null,
      );
      const drawAt = performance.now();
      this.renderer.draw(view, now, view === game ? null : game);
      drawMs = performance.now() - drawAt;
      if (this.showOverview) this.renderer.drawOverviewOverlay(view);
      const room = s ? `room ${s.net?.room ?? ''}${peerPath(s.net)}` : '';
      const label = [room, this.showTick ? `tick ${game.tick()}` : '']
        .filter(Boolean)
        .join(' \u00b7 ');
      const stats = statsLine(game, label, this.names, this.matchColors);
      const frame = this.renderer.frameSize();
      const frameKey = `${frame.w}x${frame.h}`;
      if (stats !== this.statsText || frameKey !== this.frameKey) {
        this.statsText = stats;
        this.frameKey = frameKey;
        this.status.innerHTML = stats;
        this.screen.resize();
      }
    } else {
      this.state.acc = 0;
    }
    const work = performance.now() - frameStart;
    if (this.state.running && (dt > 25 || work > 25)) {
      this.logEvent(
        `frame ${dt.toFixed(0)}ms work ${work.toFixed(0)} sim ${simMs.toFixed(0)} draw ${drawMs.toFixed(0)} tick ${this.state.game?.tick() ?? -1}`,
      );
    }
    if (this.state.running && this.state.game) {
      record('sim', simMs);
      record('draw', drawMs);
      record('work', work);
      record('frame-other', Math.max(0, work - simMs - drawMs));
    }
    this.measure?.frame(now, this);
    requestAnimationFrame((now) => this.frame(now));
  }
}

export async function startClient(): Promise<void> {
  await detectLocalServer();
  const client = new Client();
  const params = new URLSearchParams(location.search);
  const measure = params.get('measure');
  if (measure !== null && measure !== '0') client.setMeasure(true);
  const log = params.get('log');
  if (log !== null && log !== '0') client.setEventLog(true);
  const profile = params.get('profile');
  if (profile !== null && profile !== '0') enablePipeline();
}
