import { el } from './setup';

export interface Command {
  title: string;
  /// Where this command lives, shown under the title when searched or promoted.
  hint?: string;
  /// The current setting, shown right-aligned.
  value?: string;
  /// Using one of this submenu's children promotes the submenu itself, so a
  /// setting stays one click away instead of its last value.
  recentGroup?: boolean;
  run?: () => void;
  prompt?: { label: string; initial?: () => string; submit: (value: string) => boolean | string };
  submenu?: () => Command[];
  keepOpen?: boolean;
  checked?: () => boolean;
  /// Stable identity for commands whose `title` can change. Defaults to the
  /// title, which is enough while it stays put.
  id?: string;
  /// Stays usable by a guest in an online room; every other cheat belongs to the host.
  local?: boolean;
}

export function commandKey(command: Command): string {
  return command.id ?? command.title;
}

export interface CommandPath {
  command: Command;
  path: Command[];
}

export function flatten(commands: Command[], path: Command[] = []): CommandPath[] {
  return commands.flatMap((command) => [
    { command, path },
    ...(command.submenu ? flatten(command.submenu(), [...path, command]) : []),
  ]);
}

function chainKey(commands: Command[], want: string): Command[] | null {
  for (const command of commands) {
    if (commandKey(command) === want) return [command];
    const found = command.submenu ? chainKey(command.submenu(), want) : null;
    if (found !== null) return [command, ...found];
  }
  return null;
}

export function withLiveText<T extends Command>(command: T, changes: Partial<T>): T {
  return {
    ...command,
    ...changes,
    get title() {
      return command.title;
    },
    get value() {
      return command.value;
    },
  };
}

function commandMatches(command: Command, tokens: string[], path: string[]): boolean {
  const text = `${path.join(' ')} ${command.id ?? ''} ${command.title} ${command.value ?? ''}`.toLowerCase();
  return tokens.every((token) => text.includes(token));
}

const SHORTCUTS = 9;
const RECENT_SHORTCUTS = 5;
const SEARCH_HINT = '1-9 run \u00b7 \u2191\u2193 select \u00b7 Enter run \u00b7 Esc close';
const FILTER_HINT = '\u2191\u2193 select \u00b7 Enter run \u00b7 Esc close';
const SUBMENU_HINT = '1-9 run \u00b7 \u2191\u2193 select \u00b7 Enter run \u00b7 Esc back';
const SUBMENU_FILTER_HINT = '\u2191\u2193 select \u00b7 Enter run \u00b7 Esc back';
const VALUE_HINT = 'type a value \u00b7 Enter apply \u00b7 Esc back';

export class CommandPalette {
  private commands: Command[] = [];
  private matching: Command[] = [];
  private cursor = 0;
  private opened = false;
  private prompt?: Command;
  private submenuParent?: Command;
  private submenu?: Command[];
  private parents: { parent: Command; items: Command[] }[] = [];
  /// Keys of the most recently used commands, newest first. Survives a
  /// `setCommands` rebuild so a restart does not forget the last command.
  private recent: string[] = [];
  private picker: ((command: Command, path: Command[]) => void) | null = null;
  private launcher: Command[] | null = null;
  private root = el<HTMLDivElement>('palette');
  private field = el<HTMLInputElement>('palette-input');
  private list = el<HTMLUListElement>('palette-list');
  private hint = el<HTMLParagraphElement>('palette-hint');
  onOpenChange?: (open: boolean) => void;

  constructor() {
    this.field.addEventListener('input', () => {
      if (!this.prompt) this.filter();
    });
    document.addEventListener('keydown', (e) => this.onKey(e));
    this.root.addEventListener('pointerdown', (e) => {
      if (e.target === this.root) this.close();
    });
  }

  setCommands(commands: Command[]): void {
    const sorted = commands.slice();
    this.sortByRecent(sorted);
    if (this.launcher !== null) {
      this.launcher = sorted;
      return;
    }
    this.commands = sorted;
    this.refresh();
  }

  refresh(): void {
    if (!this.opened || this.prompt) return;
    const scroll = this.list.scrollTop;
    this.refreshList();
    this.list.scrollTop = scroll;
  }

  get isOpen(): boolean {
    return this.opened;
  }

  toggle(): void {
    if (this.opened) this.close();
    else this.open();
  }

  open(): void {
    this.opened = true;
    this.root.hidden = false;
    this.toList();
    this.onOpenChange?.(true);
  }

  openPicker(commands: Command[], onPick: (command: Command, path: Command[]) => void): void {
    if (this.opened) this.close();
    this.launcher = this.commands;
    this.commands = commands;
    this.picker = onPick;
    this.opened = true;
    this.root.hidden = false;
    this.toList();
  }

  close(): void {
    const picker = this.picker !== null;
    this.picker = null;
    if (this.launcher !== null) {
      this.commands = this.launcher;
      this.launcher = null;
    }
    this.opened = false;
    this.root.hidden = true;
    if (!picker) this.onOpenChange?.(false);
  }

  private toList(): void {
    this.submenu = undefined;
    this.submenuParent = undefined;
    this.parents = [];
    this.listMode();
  }

  private listMode(): void {
    this.prompt = undefined;
    this.field.value = '';
    this.field.placeholder = this.submenuParent?.title ?? 'search cheats...';
    this.cursor = 0;
    this.filter();
    this.field.focus();
  }

  private openSubmenu(parent: Command, items: Command[]): void {
    if (this.submenuParent !== undefined && this.submenu !== undefined) {
      this.parents.push({ parent: this.submenuParent, items: this.submenu });
    }
    this.submenuParent = parent;
    this.submenu = items;
    this.sortByRecent(this.submenu);
    this.listMode();
  }

  private closeSubmenu(): void {
    const previous = this.parents.pop();
    this.submenuParent = previous?.parent;
    this.submenu = previous?.items;
    this.listMode();
  }

  private chain(target: Command): Command[] | null {
    return chainKey(this.commands, commandKey(target));
  }

  private refreshList(): void {
    if (this.submenuParent === undefined) {
      this.filter();
      return;
    }
    const path = this.chain(this.submenuParent);
    if (path === null) {
      this.resetList();
      return;
    }
    const frames: { parent: Command; items: Command[] }[] = [];
    let items = this.commands;
    for (const parent of path) {
      const found = items.find((command) => commandKey(command) === commandKey(parent));
      const children = found?.submenu?.() ?? [];
      if (found === undefined || children.length === 0) {
        this.resetList();
        return;
      }
      frames.push({ parent: found, items: children });
      items = children;
    }
    const current = frames.pop()!;
    for (const frame of frames) this.sortByRecent(frame.items);
    this.parents = frames;
    this.submenuParent = current.parent;
    this.submenu = current.items;
    this.sortByRecent(this.submenu);
    this.filter();
  }

  private resetList(): void {
    this.parents = [];
    this.submenuParent = undefined;
    this.submenu = undefined;
    this.listMode();
  }

  private toPrompt(command: Command, initial?: string): void {
    this.prompt = command;
    this.field.value = initial ?? command.prompt!.initial?.() ?? '';
    this.field.placeholder = command.prompt!.label;
    this.list.replaceChildren();
    this.hint.textContent = VALUE_HINT;
    this.field.focus();
    this.field.select();
  }

  private filter(): void {
    const tokens = this.field.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (this.picker !== null && tokens.length === 0) {
      this.matching = flatten(this.commands).map((entry) => this.promote(entry));
    } else if (this.submenu !== undefined) {
      const path = [
        ...this.parents.map(({ parent }) => parent.title),
        ...(this.submenuParent === undefined ? [] : [this.submenuParent.title]),
      ];
      this.matching = tokens.length
        ? this.submenu.filter((command) => commandMatches(command, tokens, path))
        : this.submenu.slice();
    } else if (tokens.length) {
      this.matching = flatten(this.commands)
        .filter(({ command, path }) =>
          commandMatches(command, tokens, path.map((parent) => parent.title)),
        )
        .map((entry) => this.promote(entry));
    } else {
      const recent = this.recentRoot();
      const keys = new Set(recent.map((command) => commandKey(command)));
      this.matching = [
        ...recent,
        ...this.commands.filter((command) => !keys.has(commandKey(command))),
      ];
    }
    this.cursor = Math.min(this.cursor, Math.max(0, this.matching.length - 1));
    this.hint.textContent =
      this.submenu !== undefined
        ? tokens.length
          ? SUBMENU_FILTER_HINT
          : SUBMENU_HINT
        : tokens.length
          ? FILTER_HINT
          : SEARCH_HINT;
    this.render();
  }

  private promote({ command, path }: CommandPath): Command {
    return path.length === 0
      ? command
      : withLiveText(command, { hint: path.map((parent) => parent.title).join(' \u203a ') });
  }

  private recentRoot(): Command[] {
    const leaves = flatten(this.commands);
    const shown = new Set<string>();
    const out: Command[] = [];
    for (const key of this.recent) {
      if (out.length >= RECENT_SHORTCUTS) break;
      const hit = leaves.find(({ command }) => commandKey(command) === key);
      if (
        hit === undefined ||
        hit.path.length === 0 ||
        (hit.command.submenu !== undefined && hit.command.recentGroup !== true) ||
        shown.has(key)
      ) {
        continue;
      }
      shown.add(key);
      out.push(this.promote(hit));
    }
    return out;
  }

  private render(): void {
    this.list.replaceChildren(...this.matching.map((command, i) => this.item(command, i)));
    const selected = this.list.children[this.cursor] as HTMLElement | undefined;
    selected?.scrollIntoView({ block: 'nearest' });
  }

  private item(command: Command, i: number): HTMLLIElement {
    const li = document.createElement('li');
    if (i === this.cursor) li.className = 'sel';
    if (this.field.value === '' && i < SHORTCUTS) {
      const key = document.createElement('kbd');
      key.textContent = String(i + 1);
      li.append(key);
    }
    const label = document.createElement('span');
    label.className = 'label';
    label.textContent = command.title;
    if (command.hint) {
      const hint = document.createElement('span');
      hint.className = 'hint';
      hint.textContent = command.hint;
      label.append(hint);
    }
    li.append(label);
    if (command.value !== undefined) {
      const value = document.createElement('span');
      value.className = 'value';
      value.textContent = command.value;
      li.append(value);
    } else if (command.checked) {
      const box = document.createElement('span');
      box.className = command.checked() ? 'check on' : 'check';
      li.append(box);
    }
    li.addEventListener('mousedown', (e) => {
      e.preventDefault();
      this.activate(i);
    });
    return li;
  }

  private onKey(e: KeyboardEvent): void {
    if (!this.opened) return;
    e.stopPropagation();
    if (e.key === 'Escape' || e.code === 'Backquote') {
      e.preventDefault();
      if (this.prompt) this.listMode();
      else if (this.submenu !== undefined) this.closeSubmenu();
      else this.close();
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      if (this.prompt) this.submit();
      else this.activate(this.cursor);
      return;
    }
    if (this.prompt) return;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      this.move(1);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      this.move(-1);
    } else {
      const i = this.field.value === '' ? this.shortcut(e.key) : null;
      if (i !== null) {
        e.preventDefault();
        this.activate(i);
      }
    }
  }

  private activate(i: number): void {
    const command = this.matching[i];
    if (!command) return;
    if (this.picker !== null) {
      const path = this.chain(command);
      if (path === null) return;
      const pick = this.picker;
      this.close();
      pick(command, path);
      return;
    }
    if (command.prompt) {
      this.toPrompt(command);
      return;
    }
    if (command.submenu) {
      const items = command.submenu();
      if (items.length > 0) this.openSubmenu(command, items);
      else this.hint.textContent = 'no snapshots saved';
      return;
    }
    this.invoke(command);
  }

  runBound(target: string, value: string): boolean {
    const path = chainKey(this.commands, target);
    if (path === null) return false;
    const command = path[path.length - 1];
    if (value === '') {
      if (command.submenu) {
        if (command.submenu().length === 0) return false;
        this.openAt(path);
        return true;
      }
      if (command.prompt) {
        this.openAt(path);
        return true;
      }
      if (command.run) {
        command.run();
        return true;
      }
      return false;
    }
    if (command.prompt) {
      if (command.prompt.submit(value) === true) return true;
      this.openAt(path, value);
      return true;
    }
    if (command.submenu) {
      const child = command
        .submenu()
        .find((item) => item.id === value || item.title.toLowerCase() === value.toLowerCase());
      if (child) return this.runBound(commandKey(child), '');
      this.openAt(path);
      return true;
    }
    if (command.run) {
      command.run();
      return true;
    }
    return false;
  }

  private openAt(path: Command[], initial?: string): void {
    this.open();
    for (const parent of path.slice(0, -1)) {
      const children = parent.submenu?.() ?? [];
      if (children.length === 0) return;
      this.openSubmenu(parent, children);
    }
    const target = path[path.length - 1];
    if (target.submenu) {
      const children = target.submenu();
      if (children.length > 0) this.openSubmenu(target, children);
    } else if (target.prompt) {
      this.toPrompt(target, initial);
    } else {
      target.run?.();
    }
  }

  private submit(): void {
    const command = this.prompt;
    if (!command?.prompt) return;
    const result = command.prompt.submit(this.field.value.trim());
    if (result !== true) {
      this.hint.textContent = typeof result === 'string' ? result : VALUE_HINT;
      this.field.select();
      return;
    }
    this.touchPath(command);
    if (command.keepOpen) this.listMode();
    else this.close();
  }

  private invoke(command: Command): void {
    this.touchPath(command);
    if (!command.keepOpen) {
      this.close();
      command.run?.();
      return;
    }
    command.run?.();
    this.filter();
    const index = this.matching.findIndex((item) => commandKey(item) === commandKey(command));
    this.cursor = Math.max(0, index);
    this.render();
  }

  private touchPath(command: Command): void {
    this.touch(command, true);
    for (const frame of this.parents) this.touch(frame.parent);
    if (this.submenuParent !== undefined) this.touch(this.submenuParent);
  }

  private recentTarget(command: Command): string {
    const parent = this.submenuParent;
    return parent?.recentGroup === true && parent.submenu !== undefined
      ? commandKey(parent)
      : commandKey(command);
  }

  /// Moves a used command to the top of the list, so the palette reads like a
  /// stack of the most recently used commands and the digits follow it.
  private touch(command: Command, leaf = false): void {
    const key = leaf ? this.recentTarget(command) : commandKey(command);
    this.recent = [key, ...this.recent.filter((k) => k !== key)];
    this.sortByRecent(this.commands);
    for (const frame of this.parents) this.sortByRecent(frame.items);
    if (this.submenu !== undefined) this.sortByRecent(this.submenu);
  }

  private sortByRecent(commands: Command[]): void {
    const rank = new Map(this.recent.map((key, i) => [key, i]));
    commands.sort((a, b) => {
      const ra = rank.get(commandKey(a)) ?? Infinity;
      const rb = rank.get(commandKey(b)) ?? Infinity;
      return ra === rb ? 0 : ra - rb;
    });
  }

  private move(step: number): void {
    if (!this.matching.length) return;
    this.cursor = (this.cursor + step + this.matching.length) % this.matching.length;
    this.render();
  }

  private shortcut(key: string): number | null {
    const n = key.length === 1 ? Number(key) - 1 : NaN;
    return Number.isInteger(n) && n >= 0 && n < Math.min(SHORTCUTS, this.matching.length) ? n : null;
  }
}
