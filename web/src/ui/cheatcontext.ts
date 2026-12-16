import { MAX_SPEED, MIN_SPEED } from '../clock';
import { copyConfig, importConfig } from '../configio';
import { clamp } from '../math';
import { Config } from '../proto/tunneler';
import type { Client } from '../client';
import type { CheatContext } from './cheats';
import { ORIENT } from './orientation';
import { FACE_NAMES, saveSettings } from './settings';

export function cheatContext(c: Client): CheatContext {
  return {
    game: () => c.state.game,
    seed: () => c.seed,
    paused: () => c.state.onlinePaused || c.state.userPaused,
    setPaused: (on) => {
      if (c.session) c.net?.sendPause(on, true);
      else c.state.userPaused = on;
    },
    restart: (next) => {
      c.seed = next >>> 0;
      const last = c.lastLocalArgs;
      if (last)
        c.match.startLocalGame({
          ...last,
          config: { ...last.config, rules: { ...last.config.rules!, seed: c.seed } },
        });
    },
    speed: () => c.speed,
    setSpeed: (next) => {
      c.speed = Math.min(MAX_SPEED, Math.max(MIN_SPEED, next));
    },
    setSeed: (next) => {
      c.seed = next >>> 0;
    },
    roundHold: () => c.match.roundScreenFrozen,
    resetRoundScreen: () => c.match.resetRoundScreen(),
    botsFrozen: () => c.state.botsFrozen,
    setBotsFrozen: (on) => c.setBotsFrozen(on),
    botDebug: () => c.botPlans.enabled,
    setBotDebug: (on) => c.botPlans.set(on),
    stepTicks: (ticks) => {
      const g = c.state.game;
      if (g === null) return;
      for (let i = 0; i < ticks; i++) c.match.stepLocalTick(g);
      c.botPlans.poll();
    },
    snapshots: () =>
      [...c.state.snapshots.entries()]
        .map(([slot, snap]) => ({ slot, tick: Math.round(snap.tick) }))
        .sort((a, b) => a.slot - b.slot),
    saveSnapshot: (slot) => {
      if (c.state.game !== null) {
        c.state.snapshots.set(slot, { tick: c.state.game.tick(), state: c.state.game.save_state() });
      }
    },
    restoreSnapshot: (slot) => {
      const snap = c.state.snapshots.get(slot);
      if (c.state.game !== null && snap !== undefined) {
        c.state.game.restore_state(snap.state);
        c.replay.reset(c.state.game);
        c.match.resetRoundScreen();
      }
    },
    clearSnapshots: () => {
      c.state.snapshots.clear();
    },
    snapshotState: (slot) => c.state.snapshots.get(slot)?.state ?? null,
    refreshCheats: () => c.refreshCheats(),
    syncMapSetup: () => {
      const g = c.state.game;
      const args = c.lastLocalArgs;
      if (g === null || args === null) return;
      args.config = Config.decode(g.config_bytes());
    },
    cheatApplied: () => {
      if (c.state.game !== null) c.replay.jump(c.state.game);
    },
    copyConfig: () => copyConfig(c),
    importConfig: (text) => importConfig(c, text),
    adjacent: () => c.settings.options.basesAdjacent,
    setAdjacent: (on) => {
      c.settings.options.basesAdjacent = on;
      saveSettings(c.settings);
    },
    proportional: () => c.settings.options.proportionalDigging,
    setProportional: (on) => {
      c.settings.options.proportionalDigging = on;
      saveSettings(c.settings);
    },
    roomPredictLocal: () => c.roomPredictLocal(),
    setRoomPredictLocal: (on) => c.setRoomPredictLocal(on),
    predictionOverride: () => c.predictionOverride(),
    setPredictionOverride: (value) => c.setPredictionOverride(value),
    integerScale: () => c.integerScale,
    setIntegerScale: (on) => {
      c.setIntegerScale(on);
    },
    overview: () => c.showOverview,
    setOverview: (on) => {
      c.showOverview = on;
    },
    overviewPane: () => c.overviewPane,
    setOverviewPane: (on) => {
      c.overviewPane = on;
      c.renderer.setOverviewPane(on);
    },
    zoomFactor: () => c.zoomFactor,
    setZoomFactor: (factor) => {
      c.zoomFactor = clamp(Math.trunc(factor), 2, 10);
      if (c.zoomedOut) c.renderer.setZoom(c.zoomFactor);
    },
    zoomedOut: () => c.zoomedOut,
    setZoomedOut: (on) => {
      c.setZoomedOut(on);
    },
    revealDarkness: () => c.revealDarkness,
    setRevealDarkness: (on) => {
      c.revealDarkness = on;
      c.renderer.setRevealDarkness(on);
    },
    grid: () => c.renderer.grid(),
    setGrid: (on) => c.renderer.setDebugGrid(on),
    measure: () => c.measure?.visible ?? false,
    setMeasure: (on) => c.setMeasure(on),
    eventLog: () => c.eventLogVisible(),
    setEventLog: (on) => c.setEventLog(on),
    sound: () => c.sound.enabled(),
    setSound: (on) => c.screen.setSound(on),
    showLatency: () => c.state.showLatency,
    setShowLatency: (on) => {
      c.state.showLatency = on;
    },
    showTick: () => c.showTick,
    setShowTick: (on) => {
      c.showTick = on;
    },
    showNames: () => c.showNames,
    setShowNames: (on) => c.setShowNames(on),
    fullscreen: () => !!document.fullscreenElement,
    setFullscreen: (on) => {
      c.settings.options.fullscreen = on;
      saveSettings(c.settings);
      void c.screen.applyScreen(true);
    },
    orientation: () => c.settings.options.orientation,
    setOrientation: (mode) => {
      c.settings.options.orientation = clamp(Math.trunc(mode), ORIENT.auto, ORIENT.landscape);
      saveSettings(c.settings);
      void c.screen.applyScreen(true);
    },
    volume: () => c.settings.options.volume,
    setVolume: (value) => {
      c.screen.setVolume(clamp(Math.trunc(value), 0, 100));
      saveSettings(c.settings);
    },
    faceToFace: () => c.settings.options.faceToFace,
    setFaceToFace: (index) => {
      c.screen.setFaceToFace(clamp(Math.trunc(index), 0, FACE_NAMES.length - 1));
    },
    touchControls: () => c.settings.options.touchControls,
    setTouchControls: (mode) => {
      c.settings.options.touchControls = clamp(Math.trunc(mode), 0, 2);
      saveSettings(c.settings);
    },
    online: () => c.online,
    host: () => c.session?.isHost ?? false,
    slot: () => c.localSlots()[0] ?? 0,
    names: () => c.names,
    players: () => c.session?.lobbyState?.players ?? [],
    me: () => c.net?.you ?? 0,
    sendCheat: (cheat) => c.net?.sendCheat(cheat),
  };
}
