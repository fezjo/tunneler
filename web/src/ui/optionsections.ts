import type { Client } from '../client';
import type { Display } from './display';
import { ORIENTATION_NAMES } from './orientation';
import type { OptionSection } from './options';
import { FACE_NAMES, TOUCH_NAMES } from './settings';
import { el } from './setup';

function screenSection(client: Client, display: Display): OptionSection {
  return {
    box: el<HTMLDivElement>('options-screen'),
    toggles: [
      {
        label: 'fullscreen',
        hint: 'Fill the whole screen, hiding the browser bars',
        get: () => !!document.fullscreenElement,
        set: (on) => {
          client.settings.options.fullscreen = on;
          void display.applyScreen(true);
        },
      },
      {
        label: 'integer scaling',
        hint: 'Whole-number pixel scaling, so the pixels stay square',
        get: () => client.integerScale,
        set: (on) => {
          client.setIntegerScale(on);
          display.resize();
        },
      },
      {
        label: 'player names',
        hint: 'Show each player’s name above their tank',
        get: () => client.showNames,
        set: (on) => {
          client.settings.options.showNames = on;
          client.setShowNames(on);
        },
      },
    ],
    choices: [
      {
        label: 'orientation',
        hint: 'Auto follows the display; a forced orientation turns the page a quarter turn',
        options: ORIENTATION_NAMES,
        get: () => client.settings.options.orientation,
        set: (mode) => {
          client.settings.options.orientation = mode;
          void display.applyScreen(true);
        },
      },
      {
        label: 'face-to-face layout',
        hint: 'Two players in landscape: turn each view so they can sit facing or alongside each other',
        options: FACE_NAMES,
        get: () => client.settings.options.faceToFace,
        set: (index) => {
          client.settings.options.faceToFace = index;
        },
      },
      {
        label: 'on-screen controls',
        hint: 'The joystick and fire button: on a touch screen, always, or never',
        options: TOUCH_NAMES,
        get: () => client.settings.options.touchControls,
        set: (mode) => {
          client.settings.options.touchControls = mode;
        },
      },
    ],
  };
}

function soundSection(client: Client, display: Display): OptionSection {
  return {
    box: el<HTMLDivElement>('options-sound'),
    toggles: [
      {
        label: 'sound',
        hint: 'Tank engines, shots and explosions',
        get: () => client.sound.enabled(),
        set: (on) => display.setSound(on),
      },
    ],
    sliders: [
      {
        label: 'volume',
        hint: 'Loudness of tank engines, shots and explosions',
        min: 0,
        max: 100,
        step: 5,
        get: () => client.settings.options.volume,
        set: (value) => display.setVolume(value),
      },
    ],
  };
}

function probojSection(client: Client, renderCheatKeys: (box: HTMLElement) => void): OptionSection {
  return {
    box: el<HTMLDivElement>('options-proboj'),
    visible: () => client.settings.options.probojUi,
    toggles: [
      {
        label: 'show bot plans',
        hint: 'Draw each bot’s route, target and text, and turn it on by default',
        get: () => client.settings.options.probojBotPlans,
        set: (on) => client.proboj.setBotPlans(on),
      },
      {
        label: 'show ticks',
        hint: 'Show the simulation tick in the status line by default',
        get: () => client.settings.options.probojShowTicks,
        set: (on) => client.proboj.setShowTicks(on),
      },
      {
        label: 'live map pane',
        hint: 'Show the live map pane by default',
        get: () => client.settings.options.probojMapPane,
        set: (on) => client.proboj.setMapPane(on),
      },
      {
        label: 'zoom out panes',
        hint: 'Show several times more world in each player view by default',
        get: () => client.settings.options.probojZoomOut,
        set: (on) => client.proboj.setZoomOut(on),
      },
    ],
    render: renderCheatKeys,
  };
}

export function optionSections(
  client: Client,
  display: Display,
  renderCheatKeys: (box: HTMLElement) => void,
): OptionSection[] {
  return [screenSection(client, display), soundSection(client, display), probojSection(client, renderCheatKeys)];
}
