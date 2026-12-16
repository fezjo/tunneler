import type { Command } from './commands';

export interface ReplayControls {
  readonly isPlaying: boolean;
  readonly currentSpeed: number;
  readonly plansShown: boolean;
  readonly namesShown: boolean;
  readonly saysShown: boolean;
  readonly zoomedOut: boolean;
  readonly zoomFactorValue: number;
  readonly mapPaneShown: boolean;
  readonly fullMapShown: boolean;
  readonly fullscreen: boolean;
  readonly starred: boolean;
  readonly note: string;
  togglePlay(): void;
  restart(): void;
  rewind(): void;
  nextKill(): void;
  prevKill(): void;
  seekKill(kill: { tick: number }): void;
  kills(): { tick: number; label: string }[];
  skip(seconds: number): void;
  seekSeconds(seconds: number): void;
  stepTick(direction: number): void;
  stepSpeed(direction: number): void;
  setSpeed(factor: number): void;
  setShowPlans(on: boolean): void;
  setNamesShown(on: boolean): void;
  setSaysShown(on: boolean): void;
  setZoomOut(on: boolean): void;
  setZoomFactor(factor: number): void;
  setMapPane(on: boolean): void;
  setFullMap(on: boolean): void;
  setFullscreen(on: boolean): void;
  setStarred(on: boolean): void;
  setNote(text: string): void;
}

function parseTime(text: string): number | null {
  const match = /^(?:(\d+):)?(\d+(?:\.\d+)?)$/.exec(text.trim());
  return match ? Number(match[1] ?? 0) * 60 + Number(match[2]) : null;
}

export function replayCommands(replay: ReplayControls): Command[] {
  const action = (id: string, title: string, run: () => void, keepOpen = false): Command => ({
    id: `replay:${id}`,
    title,
    run,
    keepOpen,
  });
  const toggle = (
    id: string,
    title: string,
    on: () => boolean,
    set: (on: boolean) => void,
  ): Command => ({ ...action(id, title, () => set(!on()), true), checked: on });
  return [
    {
      ...action('play', 'Play / pause', () => replay.togglePlay()),
      get value() {
        return replay.isPlaying ? 'playing' : 'paused';
      },
    },
    action('restart', 'Restart', () => replay.restart()),
    action('next-kill', 'Next kill', () => replay.nextKill()),
    action('prev-kill', 'Previous kill', () => replay.prevKill()),
    {
      id: 'replay:kill',
      title: 'Go to kill',
      submenu: () =>
        replay.kills().map((kill) => action(`kill:${kill.tick}`, kill.label, () => replay.seekKill(kill))),
    },
    {
      id: 'replay:goto',
      title: 'Go to time',
      prompt: {
        label: 'seconds or m:ss from the round start',
        submit: (value) => {
          const seconds = parseTime(value);
          if (seconds === null) return 'enter seconds or m:ss';
          replay.seekSeconds(seconds);
          return true;
        },
      },
    },
    {
      id: 'replay:skip',
      title: 'Skip',
      prompt: {
        label: 'seconds, negative goes back',
        submit: (value) => {
          const seconds = Number(value);
          if (value.trim() === '' || !Number.isFinite(seconds)) return 'enter a number of seconds';
          replay.skip(seconds);
          return true;
        },
      },
    },
    action('step-back', 'Back one tick', () => replay.stepTick(-1), true),
    action('step-forward', 'Forward one tick', () => replay.stepTick(1), true),
    action('rewind', 'Rewind', () => replay.rewind()),
    {
      id: 'replay:speed',
      title: 'Speed',
      get value() {
        return `${replay.currentSpeed}x`;
      },
      prompt: {
        label: 'playback speed, 0.1 to 8',
        initial: () => String(replay.currentSpeed),
        submit: (value) => {
          const speed = Number(value);
          if (value.trim() === '' || !Number.isFinite(speed) || speed <= 0) return 'enter a speed';
          replay.setSpeed(speed);
          return true;
        },
      },
    },
    action('faster', 'Faster', () => replay.stepSpeed(1), true),
    action('slower', 'Slower', () => replay.stepSpeed(-1), true),
    toggle('plans', 'Bot plans', () => replay.plansShown, (on) => replay.setShowPlans(on)),
    toggle('names', 'Player names', () => replay.namesShown, (on) => replay.setNamesShown(on)),
    toggle('says', 'Say bubbles', () => replay.saysShown, (on) => replay.setSaysShown(on)),
    toggle('zoom-out', 'Zoom out', () => replay.zoomedOut, (on) => replay.setZoomOut(on)),
    {
      id: 'replay:zoom-factor',
      title: 'Zoom factor',
      get value() {
        return `x${replay.zoomFactorValue}`;
      },
      prompt: {
        label: 'panes show 2-10 times as much world',
        initial: () => String(replay.zoomFactorValue),
        submit: (value) => {
          const factor = Number(value);
          if (value.trim() === '' || !Number.isFinite(factor) || factor < 2 || factor > 10) {
            return 'enter a factor 2-10';
          }
          replay.setZoomFactor(factor);
          return true;
        },
      },
    },
    toggle('map-pane', 'Live map pane', () => replay.mapPaneShown, (on) => replay.setMapPane(on)),
    toggle('full-map', 'Full map', () => replay.fullMapShown, (on) => replay.setFullMap(on)),
    toggle('fullscreen', 'Fullscreen', () => replay.fullscreen, (on) => replay.setFullscreen(on)),
    toggle('star', 'Star replay', () => replay.starred, (on) => replay.setStarred(on)),
    {
      id: 'replay:note',
      title: 'Replay note',
      prompt: {
        label: 'a note for this replay, empty clears it',
        initial: () => replay.note,
        submit: (value) => {
          replay.setNote(value);
          return true;
        },
      },
    },
  ];
}
