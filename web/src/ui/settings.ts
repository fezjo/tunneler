import { SIM } from '../wire.ts';
import { cleanName, defaultNames } from '../names.ts';
import { ORIENT } from './orientation.ts';

export const FACE_NAMES = ['off', 'stacked', 'facing', 'opposite ends', 'side by side'];

export const TOUCH_NAMES = ['auto', 'always', 'never'];

export type PredictionSetting = 'follow' | 'on' | 'off';

export interface Binding {
  up: string;
  down: string;
  left: string;
  right: string;
  fire: string;
}

export interface CheatKeyBinding {
  code: string;
  target: string;
  value: string;
}

interface GameOptions {
  worldW: number;
  worldH: number;
  mapFamily: number;
  complexity: number;
  symmetry: number;
  basesAdjacent: boolean;
  water: boolean;
  lava: boolean;
  roundsToWin: number;
  respawnsPerTeam: number;
  friendlyFire: number;
  proportionalDigging: boolean;
  homebaseDamage: boolean;
  mines: boolean;
  mineHints: boolean;
  mineSecrecy: boolean;
  darkness: number;
  darknessFov: number;
  stainMode: number;
  /// Follow the room, turn prediction off, or override the room with a mode.
  predictionOverride: PredictionSetting;
  interpolateRemoteOverride: boolean | null;
  faceToFace: number;
  volume: number;
  muted: boolean;
  fullscreen: boolean;
  orientation: number;
  /// When the on-screen controls are offered: 0 only when the browser reports a
  /// touch screen, 1 always, 2 never.
  touchControls: number;
  showNames: boolean;
  rulesLang: number;
  probojUi: boolean;
  probojBotPlans: boolean;
  probojShowTicks: boolean;
  probojMapPane: boolean;
  probojZoomOut: boolean;
}

export interface Settings {
  bindings: Binding[];
  cheatKeys: CheatKeyBinding[];
  options: GameOptions;
  names: string[];
}

export const MAX_PLAYERS = SIM.maxTanks;
export const BINDING_ACTIONS = ['up', 'down', 'left', 'right', 'fire'] as const;
export type BindingAction = (typeof BINDING_ACTIONS)[number];

const STORAGE_KEY = 'tunneler.settings';
const PROBOJ_UI = import.meta.env?.VITE_PROBOJ_UI === '1';
const SETTINGS_KEY = PROBOJ_UI ? `${STORAGE_KEY}.proboj` : STORAGE_KEY;

const KEY_NAMES: Record<string, string> = {
  ArrowUp: '\u2191',
  ArrowDown: '\u2193',
  ArrowLeft: '\u2190',
  ArrowRight: '\u2192',

  ShiftLeft: 'LShift',
  ShiftRight: 'RShift',
  ControlLeft: 'LCtrl',
  ControlRight: 'RCtrl',
  AltLeft: 'LAlt',
  AltRight: 'RAlt',

  Space: 'Space',
  Enter: 'Enter',
  NumpadEnter: 'Enter',
  Escape: 'Esc',
  Tab: 'Tab',
  Backspace: 'Bksp',

  Minus: '-',
  Equal: '=',
  BracketLeft: '[',
  BracketRight: ']',
  Backslash: '\\',
  Semicolon: ';',
  Quote: "'",
  Comma: ',',
  Period: '.',
  Slash: '/',
  Backquote: '`',
};

export function keyLabel(code: string): string {
  if (!code) return '\u2014';
  if (KEY_NAMES[code]) return KEY_NAMES[code];
  if (code.startsWith('Key')) return code.slice(3);
  if (code.startsWith('Digit')) return code.slice(5);
  if (code.startsWith('Numpad')) return `Num${code.slice(6)}`;
  return code;
}

export function unbound(): Binding {
  return { up: '', down: '', left: '', right: '', fire: '' };
}

export function resolveOption(override: boolean | null, live: boolean): boolean {
  return override ?? live;
}

export const DEFAULT_CHEAT_KEYS: CheatKeyBinding[] = [
  { code: 'KeyR', target: 'match:restart', value: '' },
  { code: 'KeyP', target: 'match:pause', value: '' },
  { code: 'BracketLeft', target: 'sim:slower', value: '' },
  { code: 'BracketRight', target: 'sim:faster', value: '' },
  { code: 'KeyN', target: 'sim:step-ticks', value: '' },
  { code: 'KeyM', target: 'sim:step-ticks', value: '100' },
  { code: 'Comma', target: 'sim:step-ticks', value: '10' },
  { code: 'Period', target: 'sim:step-ticks', value: '1' },
];

const OLD_STEP_TARGETS = new Map([
  ['sim:step-tick', '1'],
  ['sim:step-10', '10'],
  ['sim:step-100', '100'],
]);

export function defaultSettings(): Settings {
  const bindings = Array.from({ length: MAX_PLAYERS }, unbound);
  bindings[0] = { up: 'KeyW', down: 'KeyS', left: 'KeyA', right: 'KeyD', fire: 'ShiftLeft' };
  bindings[1] = { up: 'ArrowUp', down: 'ArrowDown', left: 'ArrowLeft', right: 'ArrowRight', fire: 'Enter' };
  bindings[2] = { up: 'KeyI', down: 'KeyK', left: 'KeyJ', right: 'KeyL', fire: 'AltRight' };
  bindings[3] = { up: 'KeyG', down: 'KeyB', left: 'KeyV', right: 'KeyN', fire: 'Space' };
  bindings[4] = { up: 'Numpad8', down: 'Numpad5', left: 'Numpad4', right: 'Numpad6', fire: 'Numpad0' };
  return {
    bindings,
    cheatKeys: DEFAULT_CHEAT_KEYS.map((key) => ({ ...key })),
    options: {
      worldW: 1024,
      worldH: 512,
      mapFamily: 1,
      complexity: 25,
      symmetry: 0,
      basesAdjacent: true,
      water: false,
      lava: false,
      roundsToWin: 3,
      respawnsPerTeam: 2,
      friendlyFire: 1,
      proportionalDigging: false,
      homebaseDamage: false,
      mines: false,
      mineHints: true,
      mineSecrecy: true,
      darkness: 0,
      darknessFov: 150,
      stainMode: 0,
      predictionOverride: 'follow',
      interpolateRemoteOverride: null,
      faceToFace: 0,
      volume: 50,
      muted: false,
      fullscreen: false,
      orientation: ORIENT.auto,
      touchControls: 0,
      showNames: PROBOJ_UI,
      rulesLang: 0,
      probojUi: PROBOJ_UI,
      probojBotPlans: true,
      probojShowTicks: true,
      probojMapPane: false,
      probojZoomOut: false,
    },
    names: defaultNames(MAX_PLAYERS),
  };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function entries(value: unknown): unknown[] {
  return Array.isArray(value) ? value.slice(0, MAX_PLAYERS) : [];
}

export function parseSettings(raw: unknown): Settings {
  const settings = defaultSettings();
  if (!isObject(raw)) return settings;
  const options = settings.options as unknown as Record<string, unknown>;
  for (const [key, value] of Object.entries(isObject(raw.options) ? raw.options : {})) {
    const fits = key in options && typeof value === typeof options[key] && !Number.isNaN(value);
    if (fits || (key === 'interpolateRemoteOverride' && typeof value === 'boolean')) options[key] = value;
  }
  entries(raw.bindings).forEach((binding, i) => {
    if (isObject(binding)) settings.bindings[i] = { ...unbound(), ...binding };
  });
  entries(raw.names).forEach((name, i) => {
    if (typeof name === 'string') settings.names[i] = cleanName(name, `PLAYER ${i + 1}`);
  });
  if (Array.isArray(raw.cheatKeys)) {
    settings.cheatKeys = raw.cheatKeys
      .filter((key) => isObject(key) && key.code && key.target)
      .map((key) => {
        const ticks = OLD_STEP_TARGETS.get(key.target as string);
        return ticks === undefined ? key : { ...key, target: 'sim:step-ticks', value: ticks };
      });
  }
  return settings;
}

export function loadSettings(): Settings {
  try {
    const raw = localStorage.getItem(SETTINGS_KEY);
    return addDefaultCheatKeys(raw === null ? defaultSettings() : parseSettings(JSON.parse(raw)));
  } catch {
    return defaultSettings();
  }
}

function addDefaultCheatKeys(settings: Settings): Settings {
  const marker = `${SETTINGS_KEY}.cheat-defaults`;
  try {
    const version = localStorage.getItem(marker);
    if (version === '2') return settings;
    if (version === null) {
      for (const key of DEFAULT_CHEAT_KEYS) {
        if (!settings.cheatKeys.some((binding) => binding.code === key.code)) {
          settings.cheatKeys.push({ ...key });
        }
      }
    }
    for (const key of settings.cheatKeys) {
      if (key.code === 'KeyP' && key.target === 'sim:freeze-bots') key.target = 'match:pause';
    }
    saveSettings(settings);
    localStorage.setItem(marker, '2');
  } catch {
    return settings;
  }
  return settings;
}

export function saveSettings(settings: Settings): void {
  try {
    localStorage.setItem(SETTINGS_KEY, JSON.stringify(settings));
  } catch {
    return;
  }
}
