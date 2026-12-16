import type { Binding } from './ui/settings';
import { BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP } from './wire.ts';

const DEADZONE = 0.4;
const GAMEPAD_DPAD = { up: 12, down: 13, left: 14, right: 15 };
const GAMEPAD_FIRE = [0, 7];

interface ButtonSource {
  buttons(player: number): number;
}

function gamepadButtons(pad: Gamepad): number {
  const [lx = 0, ly = 0] = pad.axes;
  const held = (i: number) => pad.buttons[i]?.pressed ?? false;
  let out = 0;
  if (ly < -DEADZONE || held(GAMEPAD_DPAD.up)) out |= BTN_UP;
  if (ly > DEADZONE || held(GAMEPAD_DPAD.down)) out |= BTN_DOWN;
  if (lx < -DEADZONE || held(GAMEPAD_DPAD.left)) out |= BTN_LEFT;
  if (lx > DEADZONE || held(GAMEPAD_DPAD.right)) out |= BTN_RIGHT;
  if (GAMEPAD_FIRE.some(held)) out |= BTN_FIRE;
  return out;
}

export class Input {
  private pressed = new Set<string>();
  private touch: ButtonSource | null = null;
  private players = 1;
  onChange: (() => void) | null = null;

  constructor(private bindings: Binding[]) {
    window.addEventListener('keydown', (e) => {
      const target = e.target;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLSelectElement ||
        target instanceof HTMLTextAreaElement
      ) {
        return;
      }
      this.pressed.add(e.code);
      if (e.code.startsWith('Arrow')) e.preventDefault();
      this.onChange?.();
    });
    window.addEventListener('keyup', (e) => {
      this.pressed.delete(e.code);
      this.onChange?.();
    });
    window.addEventListener('blur', () => {
      this.pressed.clear();
      this.onChange?.();
    });
  }

  setBindings(bindings: Binding[]): void {
    this.bindings = bindings;
  }

  setPlayers(count: number): void {
    this.players = count;
  }

  setTouch(touch: ButtonSource | null): void {
    this.touch = touch;
  }

  clear(): void {
    this.pressed.clear();
  }

  buttons(player: number): number {
    let out = this.gamepad(player) | (this.touch?.buttons(player) ?? 0);
    if (this.players === 1) {
      for (const b of this.bindings) out |= this.keys(b);
    } else {
      const b = this.bindings[player];
      if (b) out |= this.keys(b);
    }
    return out;
  }

  private keys(b: Binding): number {
    let out = 0;
    if (b.up && this.pressed.has(b.up)) out |= BTN_UP;
    if (b.down && this.pressed.has(b.down)) out |= BTN_DOWN;
    if (b.left && this.pressed.has(b.left)) out |= BTN_LEFT;
    if (b.right && this.pressed.has(b.right)) out |= BTN_RIGHT;
    if (b.fire && this.pressed.has(b.fire)) out |= BTN_FIRE;
    return out;
  }

  private gamepad(player: number): number {
    const pad = navigator.getGamepads?.()[player];
    return pad ? gamepadButtons(pad) : 0;
  }
}
