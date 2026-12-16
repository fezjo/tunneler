import { import_error } from './wasm/pkg/tunneler_wasm.js';
import { encodeSpeed, MAX_SPEED, MIN_SPEED } from './clock';
import { clamp } from './math';
import { applyShape, shape } from './net/shape';
import { rosterConfig, rosterFromConfig, rosterNames } from './roster';
import { CheatOp, Config, Driver } from './proto/tunneler';
import { cheatMessage } from './ui/cheats';
import { copyText } from './ui/clipboard';
import { notify } from './ui/notify';
import { seatSource } from './ui/onlinemodel';
import { ORIENT } from './ui/orientation';
import { FACE_NAMES, saveSettings } from './ui/settings';
import type { Client } from './client';

export function copyConfig(c: Client): void {
  const game = c.state.game;
  const config = game === null ? null : Config.decode(game.config_bytes());
  const dump = {
    url: location.href,
    userAgent: navigator.userAgent,
    viewport: [window.innerWidth, window.innerHeight, window.devicePixelRatio],
    match: {
      online: c.online,
      kind: c.roomKind(),
      origin: c.matchOrigin,
      host: c.session?.isHost,
      room: c.session?.currentRoom,
      you: c.net?.you,
      locals: c.locals,
      detached: c.session?.detached,
      paused: c.frozen,
      tick: game?.tick() ?? 0,
      speed: c.speed,
      players: c.session?.lobbyState?.players,
      bots: botSeats(c, config),
    },
    config,
    view: exportedView(c),
    network: { ...shape },
  };
  void copyText(JSON.stringify(dump, null, 2)).then((copied) => {
    notify(
      copied ? 'configuration copied' : 'the configuration could not be copied',
      copied ? 'positive' : 'negative',
    );
  });
}

function botSeats(
  c: Client,
  config: Config | null,
): {
  slot: number;
  name: string;
  source: string;
  external: boolean;
  path?: string;
  command?: string;
}[] {
  const state = c.session?.lobbyState;
  if (state) {
    const first = state.players.reduce((slots, player) => slots + player.locals, 0);
    return state.bots.map((seat, i) => {
      const source = seatSource(seat);
      const entry = c.lobby.entrant(source);
      return {
        slot: first + i,
        name: seat.name || c.names[first + i] || 'bot',
        source,
        external: seat.driver === Driver.DRIVER_EXTERNAL,
        ...(entry?.path ? { path: entry.path } : {}),
        ...(entry?.command ? { command: entry.command } : {}),
      };
    });
  }
  if (config === null) return [];
  return config.drivers.flatMap((driver, slot) =>
    driver === Driver.DRIVER_HUMAN || driver === Driver.DRIVER_EXTERNAL
      ? []
      : [{ slot, name: c.names[slot] || 'bot', source: seatSource({ driver, source: '' }), external: false }],
  );
}

function exportedView(c: Client) {
  return {
    overview: c.showOverview,
    overviewPane: c.overviewPane,
    zoomFactor: c.zoomFactor,
    zoomedOut: c.zoomedOut,
    revealDarkness: c.revealDarkness,
    showLatency: c.state.showLatency,
    showTick: c.showTick,
    predict: c.predictLocal(),
    interpolate: c.interpolateRemote(),
    botsFrozen: c.state.botsFrozen,
    botDebug: c.botPlans.enabled,
    integerScale: c.integerScale,
    pixelScale: c.pixelScale,
    pageTurn: c.pageTurn,
    grid: c.renderer.grid(),
    measure: c.measure?.visible ?? false,
    eventLog: c.eventLog?.visible ?? false,
    fullscreen: !!document.fullscreenElement,
    sound: c.sound.enabled(),
    volume: c.settings.options.volume,
    orientation: c.settings.options.orientation,
    faceToFace: c.settings.options.faceToFace,
    touchControls: c.settings.options.touchControls,
  };
}

function applyImportedView(c: Client, view: Record<string, unknown>): void {
  c.setIntegerScale(view.integerScale === true);
  c.showOverview = view.overview === true;
  c.overviewPane = view.overviewPane === true;
  c.renderer.setOverviewPane(c.overviewPane);
  c.zoomFactor = clamp(Math.trunc(Number(view.zoomFactor) || 2), 2, 10);
  c.zoomedOut = view.zoomedOut === true;
  c.renderer.setZoom(c.zoomedOut ? c.zoomFactor : 1);
  c.revealDarkness = view.revealDarkness === true;
  c.renderer.setRevealDarkness(c.revealDarkness);
  c.state.showLatency = view.showLatency === true;
  c.showTick = view.showTick === true;
  c.renderer.setDebugGrid(view.grid === true);
  c.setMeasure(view.measure === true);
  c.setEventLog(view.eventLog === true);
  if (typeof view.volume === 'number') c.screen.setVolume(clamp(view.volume, 0, 100));
  if (typeof view.sound === 'boolean') c.screen.setSound(view.sound);
  if (typeof view.orientation === 'number') {
    c.settings.options.orientation = clamp(
      Math.trunc(view.orientation),
      ORIENT.auto,
      ORIENT.landscape,
    );
  }
  if (typeof view.faceToFace === 'number') {
    c.screen.setFaceToFace(clamp(Math.trunc(view.faceToFace), 0, FACE_NAMES.length - 1));
  }
  if (typeof view.touchControls === 'number') {
    c.settings.options.touchControls = clamp(Math.trunc(view.touchControls), 0, 2);
  }
  if (typeof view.fullscreen === 'boolean') c.settings.options.fullscreen = view.fullscreen;
  if (typeof view.predict === 'boolean') {
    c.settings.options.predictionOverride = view.predict ? 'follow' : 'off';
  }
  if (typeof view.interpolate === 'boolean') {
    c.settings.options.interpolateRemoteOverride = view.interpolate;
  }
  c.applyRenderOptions();
  saveSettings(c.settings);
  void c.screen.applyScreen(true);
}

export function importConfig(c: Client, text: string): boolean | string {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return 'the text is not valid JSON';
  }
  if (typeof raw !== 'object' || raw === null) return 'the text is not a copied configuration';
  const dump = raw as {
    config?: unknown;
    match?: { speed?: unknown };
    view?: Record<string, unknown>;
    network?: Record<string, unknown>;
  };
  if (dump.config === undefined || dump.config === null) {
    return 'the configuration has no match';
  }
  let config: Config;
  try {
    config = Config.decode(Config.encode(dump.config as Config).finish());
  } catch {
    return 'the configuration has an unreadable match';
  }
  const error = import_error(Config.encode(config).finish());
  if (error !== undefined) return error;

  const network = dump.network;
  if (typeof network === 'object' && network !== null) {
    applyShape(network);
  }

  const view = dump.view ?? {};
  const speed = clamp(Number(dump.match?.speed) || 1, MIN_SPEED, MAX_SPEED);

  const session = c.session;
  if (session) {
    applyImportedView(c, view);
    if (!session.isHost) {
      notify('view and network imported; the host changes the match', 'positive');
      return true;
    }
    session.net?.sendCheat(
      cheatMessage(CheatOp.MATCH_IMPORT_CONFIG, { state: Config.encode(config).finish() }),
    );
    session.net?.sendCheat(cheatMessage(CheatOp.SIM_SET_SPEED, { value: encodeSpeed(speed) }));
    session.net?.sendCheat(
      cheatMessage(CheatOp.SIM_FREEZE_BOTS, { value: +(view.botsFrozen === true) }),
    );
    session.net?.sendCheat(
      cheatMessage(CheatOp.SIM_BOT_DEBUG, { value: +(view.botDebug === true) }),
    );
    notify('configuration imported', 'positive');
    return true;
  }

  startImportedMatch(c, config);
  c.speed = speed;
  applyImportedView(c, view);
  c.setBotsFrozen(view.botsFrozen === true);
  c.botPlans.set(view.botDebug === true);
  notify('configuration imported', 'positive');
  return true;
}

function startImportedMatch(c: Client, config: Config): void {
  c.roster = rosterFromConfig(config);
  c.match.startLocalGame({
    config: rosterConfig(c.roster),
    players: c.roster.players,
    names: rosterNames(c.roster, c.settings.names),
  });
}
