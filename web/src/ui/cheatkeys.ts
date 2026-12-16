import type { Client } from '../client';
import { commandKey, flatten, type Command, type CommandPath } from './commands';
import { keyLabel, saveSettings, type CheatKeyBinding } from './settings';

function commandLabel({ command, path }: CommandPath): string {
  return [...path.map((parent) => parent.title), command.title].join(' \u203a ');
}

export class CheatKeysSettings {
  constructor(
    private client: Client,
    private listen: (button: HTMLButtonElement, current: () => string, apply: (code: string) => void) => void,
    private cancel: () => void,
  ) {}

  render(box: HTMLElement): void {
    this.cancel();
    box.querySelector('.cheat-keys')?.remove();
    const labels = new Map(
      flatten(this.client.cheatCatalog()).map((entry) => [
        commandKey(entry.command),
        commandLabel(entry),
      ]),
    );
    const container = document.createElement('div');
    container.className = 'cheat-keys';
    const title = document.createElement('h3');
    title.textContent = 'CHEAT KEYBOARD SHORTCUTS';
    const list = document.createElement('div');
    list.className = 'cheat-key-list';
    const head = document.createElement('div');
    head.className = 'cheat-key-row cheat-key-head';
    for (const text of ['key', 'action', 'value (optional)', '']) {
      const cell = document.createElement('span');
      cell.textContent = text;
      head.append(cell);
    }
    list.append(head);
    const entries = this.client.settings.cheatKeys;
    entries.forEach((binding, index) => list.append(this.row(binding, index, box, labels)));
    const add = document.createElement('button');
    add.type = 'button';
    add.className = 'cheat-key-add';
    add.textContent = 'ADD';
    add.addEventListener('click', () => this.pick(box, (command) => entries.push({ code: '', target: commandKey(command), value: '' })));
    container.append(title, list, add);
    box.append(container);
  }

  private pick(box: HTMLElement, done: (command: Command) => void): void {
    this.cancel();
    this.client.palette.openPicker(this.client.cheatCatalog(), (command) => {
      done(command);
      saveSettings(this.client.settings);
      this.render(box);
    });
  }

  private row(
    binding: CheatKeyBinding,
    index: number,
    box: HTMLElement,
    labels: Map<string, string>,
  ): HTMLElement {
    const row = document.createElement('div');
    row.className = 'cheat-key-row';

    const key = document.createElement('button');
    key.type = 'button';
    key.className = 'bind-key';
    key.textContent = keyLabel(binding.code);
    key.title = 'Bind a key';
    key.addEventListener('click', () => {
      this.listen(key, () => binding.code, (code) => {
        for (const other of this.client.settings.cheatKeys) {
          if (other !== binding && other.code === code) other.code = '';
        }
        binding.code = code;
        saveSettings(this.client.settings);
        this.render(box);
      });
    });

    const target = document.createElement('button');
    target.type = 'button';
    target.className = 'cheat-key-target';
    target.textContent = binding.target === '' ? 'choose\u2026' : (labels.get(binding.target) ?? binding.target);
    target.title = 'Choose a cheat or folder';
    target.addEventListener('click', () => {
      this.pick(box, (command) => {
        binding.target = commandKey(command);
      });
    });

    const value = document.createElement('input');
    value.type = 'text';
    value.value = binding.value;
    value.placeholder = 'value / choice';
    value.title = 'Value for a prompt cheat, or a choice inside a folder';
    value.addEventListener('focus', () => this.cancel());
    value.addEventListener('input', () => {
      binding.value = value.value;
      saveSettings(this.client.settings);
    });

    const remove = document.createElement('button');
    remove.type = 'button';
    remove.className = 'bind-clear';
    remove.textContent = '\u00d7';
    remove.title = 'Remove this shortcut';
    remove.addEventListener('click', () => {
      this.client.settings.cheatKeys.splice(index, 1);
      saveSettings(this.client.settings);
      this.render(box);
    });

    row.append(key, target, value, remove);
    return row;
  }
}
