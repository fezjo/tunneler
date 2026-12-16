import { MAX_NAME } from '../names';
import { optionRow } from './optionrow';
import { teamHex } from '../palette';
import {
  BINDING_ACTIONS,
  keyLabel,
  MAX_PLAYERS,
  unbound,
  type BindingAction,
  type Settings,
} from './settings';

interface OptionToggle {
  label: string;
  hint: string;
  get: () => boolean;
  set: (on: boolean) => void;
}

interface OptionChoice {
  label: string;
  hint: string;
  options: string[];
  get: () => number;
  set: (index: number) => void;
}

interface OptionSlider {
  label: string;
  hint: string;
  min: number;
  max: number;
  step: number;
  get: () => number;
  set: (value: number) => void;
}

/// One titled block of settings: the box it fills and the rows in it.
export interface OptionSection {
  box: HTMLElement;
  visible?: () => boolean;
  toggles?: OptionToggle[];
  choices?: OptionChoice[];
  sliders?: OptionSlider[];
  render?: (box: HTMLElement) => void;
}

interface Listening {
  button: HTMLButtonElement;
  current: () => string;
  apply: (code: string) => void;
}

export class OptionsMenu {
  private listening: Listening | null = null;
  private typed = '';

  constructor(
    private root: HTMLElement,
    private controlsBox: HTMLElement,
    private settings: Settings,
    private sections: OptionSection[],
    private onChange: () => void,
    private onName: (slot: number, name: string) => void,
    private onSecret: () => void,
  ) {
    window.addEventListener('keydown', (e) => this.capture(e), true);
  }

  get isOpen(): boolean {
    return !this.root.hidden;
  }

  open(): void {
    this.cancelListening();
    this.renderControls();
    this.renderSections();
    this.root.hidden = false;
  }

  close(): void {
    this.cancelListening();
    this.typed = '';
    this.root.hidden = true;
  }

  refresh(): void {
    if (!this.isOpen) return;
    this.cancelListening();
    this.renderSections();
  }

  private renderSections(): void {
    for (const section of this.sections) {
      const visible = section.visible?.() ?? true;
      const wrapper = section.box.parentElement;
      if (wrapper instanceof HTMLElement) wrapper.hidden = !visible;
      if (visible) this.renderSection(section);
    }
  }

  private capture(event: KeyboardEvent): void {
    const palette = document.getElementById('palette');
    if (palette !== null && !palette.hidden) return;
    if (this.listening) {
      const target = event.target;
      if (
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target instanceof HTMLSelectElement
      ) {
        this.cancelListening();
        return;
      }
      event.preventDefault();
      event.stopPropagation();
      if (event.code === 'Escape') this.cancelListening();
      else this.bind(event.code);
      return;
    }
    if (!this.isOpen) return;
    if (event.code === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.close();
      return;
    }
    const target = event.target;
    const editing =
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement ||
      (target instanceof HTMLInputElement && target.type !== 'checkbox' && target.type !== 'radio' && target.type !== 'range');
    if (editing || event.ctrlKey || event.metaKey || event.altKey) {
      this.typed = '';
      return;
    }
    const key = event.key.toLowerCase();
    if (!/^[a-z]$/.test(key)) {
      this.typed = '';
      return;
    }
    event.stopPropagation();
    this.typed = `${this.typed}${key}`.slice(-6);
    if (this.typed !== 'proboj') return;
    this.typed = '';
    this.onSecret();
  }

  listen(button: HTMLButtonElement, current: () => string, apply: (code: string) => void): void {
    this.cancelListening();
    this.listening = { button, current, apply };
    button.classList.add('listening');
    button.textContent = 'press\u2026';
  }

  private startListening(player: number, action: BindingAction, button: HTMLButtonElement): void {
    this.listen(button, () => this.settings.bindings[player][action], (code) => {
      this.settings.bindings[player][action] = code;
      this.restore(button, code);
      this.onChange();
    });
  }

  cancelListening(): void {
    const target = this.listening;
    if (!target) return;
    this.listening = null;
    this.restore(target.button, target.current());
  }

  private bind(code: string): void {
    const target = this.listening;
    if (!target) return;
    this.listening = null;
    target.button.classList.remove('listening');
    target.apply(code);
  }

  private restore(button: HTMLButtonElement, code: string): void {
    button.classList.remove('listening');
    button.textContent = keyLabel(code);
  }

  private renderControls(): void {
    const rows = this.settings.bindings.slice(0, MAX_PLAYERS).map((binding, player) => {
      const row = document.createElement('div');
      row.className = 'bind-row';

      const name = document.createElement('span');
      name.className = 'bind-player';
      name.style.color = teamHex(player);
      name.append(`P${player + 1} `);
      const input = document.createElement('input');
      input.type = 'text';
      input.className = 'bind-name';
      input.style.color = teamHex(player);
      input.maxLength = MAX_NAME;
      input.value = this.settings.names[player];
      input.title = `Player ${player + 1} name`;
      input.addEventListener('focus', () => this.cancelListening());
      input.addEventListener('change', () => {
        this.onName(player, input.value);
        input.value = this.settings.names[player];
      });
      name.append(input);
      row.append(name);

      for (const action of BINDING_ACTIONS) {
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'bind-key';
        button.textContent = keyLabel(binding[action]);
        button.addEventListener('click', () => this.startListening(player, action, button));
        row.append(button);
      }

      const clear = document.createElement('button');
      clear.type = 'button';
      clear.className = 'bind-clear';
      clear.textContent = 'clear';
      clear.title = `unbind every key of player ${player + 1}`;
      clear.addEventListener('click', () => {
        this.cancelListening();
        this.settings.bindings[player] = unbound();
        this.renderControls();
        this.onChange();
      });
      row.append(clear);

      return row;
    });
    const head = document.createElement('div');
    head.className = 'bind-row bind-head';
    for (const label of ['player', ...BINDING_ACTIONS, '']) {
      const cell = document.createElement('span');
      cell.textContent = label;
      head.append(cell);
    }
    this.controlsBox.replaceChildren(head, ...rows);
  }

  private renderSection(section: OptionSection): void {
    const items: HTMLElement[] = (section.toggles ?? []).map((toggle) => {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = toggle.get();
      box.addEventListener('change', () => {
        toggle.set(box.checked);
        this.onChange();
      });
      return optionRow(toggle.label, toggle.hint, box);
    });
    for (const choice of section.choices ?? []) {
      const select = document.createElement('select');
      for (let i = 0; i < choice.options.length; i++) {
        select.append(new Option(choice.options[i], String(i)));
      }
      select.value = String(choice.get());
      select.addEventListener('change', () => {
        choice.set(Number(select.value));
        this.onChange();
      });
      items.push(optionRow(choice.label, choice.hint, select));
    }
    for (const slider of section.sliders ?? []) {
      const range = document.createElement('input');
      range.type = 'range';
      range.min = String(slider.min);
      range.max = String(slider.max);
      range.step = String(slider.step);
      range.value = String(slider.get());
      range.addEventListener('input', () => slider.set(Number(range.value)));
      range.addEventListener('change', () => this.onChange());
      items.push(optionRow(slider.label, slider.hint, range));
    }
    section.box.replaceChildren(...items);
    section.render?.(section.box);
  }
}
