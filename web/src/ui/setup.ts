import { MAX_NAME } from '../names';
import { optionRow } from './optionrow';
import { colorHex, COLOR_COUNT, hueOf, teamHex } from '../palette';
import { MatchRules } from '../proto/tunneler';
import { default_rules, faithful_rules } from '../wasm/pkg/tunneler_wasm.js';

export function el<T extends HTMLElement = HTMLElement>(id: string): T {
  return document.getElementById(id) as T;
}

const SHUFFLE_ICON =
  '<svg viewBox="0 0 16 16" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M2 4h3l6 8h3"/><path d="M2 12h3l6-8h3"/><path d="M11.5 2.5 14 4l-2.5 1.5"/><path d="M11.5 10.5 14 12l-2.5 1.5"/></g></svg>';

/// The match setup a host can edit, whether local or in an online lobby.
export type MatchSetup = MatchRules;

type OptionGroup = 'rules' | 'map' | 'advanced';

interface Feature {
  id: string;
  label: string;
  hint: string;
  group: OptionGroup;
  kind: 'toggle' | 'choice' | 'counter';
  /// Labels for a choice; `values` are the stored numbers, defaulting to the
  /// label index.
  options?: readonly string[];
  values?: readonly number[];
  /// Bounds and step for a counter.
  min?: number;
  max?: number;
  step?: number;
  /// This client's own display choice, not a match rule shared with the room.
  local?: boolean;
  /// Render on the previous feature's line instead of a new row.
  sameLine?: boolean;
}

/// Every match option in one table, so the layout just groups by `group` and a
/// reclassification is a one-line move.
const FEATURES = [
  { id: 'worldW', label: 'map width', hint: 'World width in pixels', group: 'map', kind: 'counter', min: 512, max: 2048, step: 128 },
  { id: 'worldH', label: 'map height', hint: 'World height in pixels', group: 'map', kind: 'counter', min: 384, max: 2048, step: 128, sameLine: true },
  { id: 'mapFamily', label: 'terrain type', hint: 'The shape of the impassable walls', group: 'map', kind: 'choice', options: ['classic', 'scatter', 'maze', 'divide', 'voronoi'], values: [0, 1, 2, 3, 4] },
  { id: 'complexity', label: 'terrain complexity', hint: 'How much wall the generator lays down', group: 'map', kind: 'counter', min: 0, max: 100, step: 5 },
  { id: 'symmetry', label: 'map symmetry', hint: 'Mirror the map so both sides are fair', group: 'map', kind: 'choice', options: ['none', 'mirror', 'rotational'], values: [0, 1, 2] },
  {
    id: 'basesAdjacent',
    label: 'bases adjacent',
    hint: 'Start the bases next to each other instead of at opposite ends',
    group: 'advanced',
    kind: 'toggle',
  },
  { id: 'water', label: 'water', hint: 'Scatter pools that block tanks but not shots', group: 'map', kind: 'toggle' },
  { id: 'lava', label: 'lava', hint: 'Scatter lava that drains shield on contact', group: 'map', kind: 'toggle' },
  {
    id: 'roundsToWin',
    label: 'rounds to win',
    hint: 'Round wins needed to take the match',
    group: 'rules',
    kind: 'counter',
    min: 1,
    max: 9,
  },
  {
    id: 'respawnsPerTeam',
    label: 'respawns per team',
    hint: 'Respawns each team shares per round; a dead tank returns at its base. 0 is off',
    group: 'rules',
    kind: 'counter',
    min: 0,
    max: 9,
  },
  {
    id: 'friendlyFire',
    label: 'friendly fire',
    hint: 'What a shot does when it meets a teammate',
    group: 'rules',
    kind: 'choice',
    options: ['pass through', 'blocking', 'on'],
    values: [0, 1, 2],
  },
  {
    id: 'proportionalDigging',
    label: 'proportional digging',
    hint: 'Digging speed scales with how much dirt each move carves',
    group: 'advanced',
    kind: 'toggle',
  },
  { id: 'homebaseDamage', label: 'homebase damage', hint: 'Camping in your own base drains shield and energy', group: 'rules', kind: 'toggle' },
  { id: 'mines', label: 'mines', hint: 'Lay mines in the dirt', group: 'rules', kind: 'toggle' },
  { id: 'mineHints', label: 'mine hints', hint: "Ping your team's armed mines every few seconds", group: 'rules', kind: 'toggle' },
  { id: 'mineSecrecy', label: 'mine secrecy', hint: "Only your view and your teammates' panes show a mine being planted", group: 'rules', kind: 'toggle' },
  { id: 'darkness', label: 'darkness', hint: 'See only the cone you face', group: 'rules', kind: 'choice', options: ['off', 'players only', 'everything'], values: [0, 1, 2] },
  { id: 'darknessFov', label: 'fov', hint: 'Width of the visible cone, in degrees', group: 'rules', kind: 'counter', min: 15, max: 360, step: 15, sameLine: true },
  { id: 'stainMode', label: 'stains', hint: 'Leave a mark where shots hit', group: 'advanced', kind: 'choice', options: ['off', 'single color', 'team color', 'player color'], values: [0, 1, 2, 3] },
  { id: 'predictLocal', label: 'predict local tank', hint: 'Draw your own tank ahead of the server. The host sets it for the room; the cheat can override it for your client', group: 'advanced', kind: 'toggle', local: true },
  { id: 'interpolateRemote', label: 'interpolate remote tanks', hint: "Draw other players' tanks between ticks, a fixed two ticks behind. Always on while the room has prediction on", group: 'advanced', kind: 'toggle', local: true },
] as const satisfies readonly Feature[];

export function featureOptions(id: string): readonly string[] {
  const feature = FEATURES.find((f) => f.id === id);
  return feature !== undefined && 'options' in feature ? feature.options : [];
}

export function defaultSetup(seed = 1): MatchSetup {
  return MatchRules.decode(default_rules(seed));
}

export function faithfulSetup(seed = 1): MatchSetup {
  return MatchRules.decode(faithful_rules(seed));
}

type MatchFeature = Exclude<(typeof FEATURES)[number], { local: true }>;

const MATCH_OPTION_FIELDS = FEATURES.filter(
  (feature): feature is MatchFeature => !('local' in feature),
).map((feature) => feature.id);

type MatchOptions = Pick<MatchSetup, (typeof MATCH_OPTION_FIELDS)[number]>;

/// Copy the shared match options from `from` onto `to`, in place.
export function copyMatchOptions(to: MatchOptions, from: MatchOptions): void {
  for (const field of MATCH_OPTION_FIELDS) copyMatchOption(to, from, field);
}

function copyMatchOption<K extends keyof MatchOptions>(
  to: MatchOptions,
  from: MatchOptions,
  field: K,
): void {
  to[field] = from[field];
}

function featureValue(setup: MatchSetup, id: string): number | boolean {
  return id in setup ? setup[id as keyof MatchSetup] : false;
}

export function setFeatureValue(setup: MatchSetup, id: string, value: number | boolean): void {
  if (id in setup) (setup as unknown as Record<string, number | boolean>)[id] = value;
}

/// One tank on the board. Online a player may own several; locally each tank is
/// a player.
export interface SetupTank {
  key: string;
  name: string;
  team: number;
  color: number;
  isYou: boolean;
  isHost: boolean;
  ready: boolean;
  connected: boolean;
  locals: number;
  isBot: boolean;
  badge?: string;
}

/// A `(-)` / number / `(+)` counter on the board head.
interface Counter {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  set: (count: number) => void;
}

/// One row of the seat picker: a source of tanks and how many of it are seated.
export interface SeatRow extends Counter {
  hint: string;
  detail: string;
}

export interface SetupModel {
  tanks(): SetupTank[];
  teamCount(): number;
  setup(): MatchSetup;
  /// Whether this client may change the match setup and the team count.
  canEdit(): boolean;
  /// Whether this client may change how many teams the tanks are split into.
  /// A running match keeps the map's bases, so the team count is frozen there.
  canEditTeamCount?(): boolean;
  /// Whether this client may move the given tank.
  canMove(tank: SetupTank): boolean;
  /// Whether this option applies here; the row is hidden when it does not.
  available?(id: string): boolean;
  setTeam(key: string, team: number): void;
  setTeamCount(count: number): void;
  randomize(): void;
  setOption(id: string, value: number | boolean): void;
  setSeed(seed: number): void;
  /// Whether this client may recolour this tank (its owner, or the host).
  canColor?(tank: SetupTank): boolean;
  /// Whether this client may rename this tank.
  canName?(tank: SetupTank): boolean;
  setColor?(key: string, color: number): void;
  setName?(key: string, name: string): void;
  /// Recolour every tank on `team` from the team palette.
  recolorTeam?(team: number): void;
  /// Every source of seats, with how many of each are seated.
  seatRows?(): SeatRow[];
  /// Present only where a host can appoint another player.
  makeHost?(tank: SetupTank): void;
  /// Whether people on different teams share one computer here.
  mixedLocalTeams?(): boolean;
}

interface Mounts {
  board: HTMLElement;
  rules: HTMLElement;
  map: HTMLElement;
  advanced: HTMLElement;
}

/// A name input being typed in, captured across a board re-render.
interface NameEdit {
  key: string;
  value: string;
  start: number | null;
  end: number | null;
}

/// The team board and match options, shown by the lobby in local or online mode.
export class SetupView {
  simple = false;
  private closePopup: (() => void) | null = null;
  private boardStale = false;

  constructor(
    private mounts: Mounts,
    public model: SetupModel,
    private sprites: string[],
  ) {}

  render(): void {
    this.renderBoard();
    this.renderOptions(this.mounts.rules, 'rules');
    this.renderOptions(this.mounts.map, 'map');
    this.renderOptions(this.mounts.advanced, 'advanced');
  }

  private renderBoard(): void {
    if (this.closePopup !== null) {
      this.boardStale = true;
      return;
    }
    const editing = this.editingName();
    const tanks = this.model.tanks();
    const teams = this.model.teamCount();
    const counts = Array.from({ length: teams }, (_, team) =>
      tanks.filter((t) => t.team === team).length,
    );

    const head = document.createElement('div');
    head.className = 'board-head';
    const seats = this.model.seatRows?.() ?? [];
    const canEdit = this.model.canEdit();
    const canEditCount = this.model.canEditTeamCount?.() ?? canEdit;
    const teamsCounter = this.counter({
      label: 'teams',
      value: teams,
      min: canEditCount ? 2 : teams,
      max: canEditCount ? COLOR_COUNT : teams,
      set: (count) => this.model.setTeamCount(count),
    });
    head.classList.toggle('simple-setup', this.simple);
    if (this.simple) {
      for (const row of seats) {
        head.append(
          this.counter({
            ...row,
            label: row.label.includes('human') ? 'human' : 'bot',
          }),
        );
      }
    }
    head.append(teamsCounter);

    if (canEditCount) {
      head.append(
        this.iconButton(SHUFFLE_ICON, 'Shuffle the tanks over the teams', () =>
          this.model.randomize(),
        ),
      );
    }

    const columns = document.createElement('div');
    columns.className = 'board-columns';
    columns.style.gridTemplateColumns = `repeat(${Math.min(3, Math.max(1, teams))}, minmax(0, 1fr))`;
    for (let team = 0; team < teams; team++) {
      columns.append(this.teamColumn(team, tanks.filter((t) => t.team === team), counts[team], teams));
    }

    this.mounts.board.replaceChildren(
      ...(seats.length > 0 && !this.simple ? [this.seatPicker(seats)] : []),
      head,
      columns,
    );
    if (editing) this.restoreName(editing);
  }

  /// One compact row per source of tanks, with its count on the right. The
  /// full path, command and error live in the row's tooltip.
  private seatPicker(rows: SeatRow[]): HTMLElement {
    const list = document.createElement('div');
    list.className = 'seat-picker';
    for (const row of rows) {
      const item = document.createElement('div');
      item.className = 'seat-row';
      item.title = row.hint;
      const name = document.createElement('span');
      name.className = 'seat-name';
      name.textContent = row.label;
      const detail = document.createElement('span');
      detail.className = 'seat-detail';
      detail.textContent = row.detail;
      const count = document.createElement('span');
      count.className = 'seat-count';
      const step = row.step ?? 1;
      const set = (value: number): void => row.set(Math.min(row.max, Math.max(row.min, value)));
      const minus = this.stepButton('\u2212', `Less ${row.label}`, () => set(row.value - step));
      const plus = this.stepButton('+', `More ${row.label}`, () => set(row.value + step));
      minus.disabled = row.value <= row.min;
      plus.disabled = row.value >= row.max;
      const value = document.createElement('b');
      value.textContent = String(row.value);
      count.append(minus, value, plus);
      item.append(name, detail, count);
      list.append(item);
    }
    return list;
  }

  /// The name input being typed in, if any, so a re-render can put the caret
  /// back instead of losing the half-typed name.
  private editingName(): NameEdit | null {
    const active = document.activeElement;
    if (!(active instanceof HTMLInputElement) || !active.classList.contains('tank-name-input')) {
      return null;
    }
    return {
      key: active.dataset.key ?? '',
      value: active.value,
      start: active.selectionStart,
      end: active.selectionEnd,
    };
  }

  private restoreName(editing: NameEdit): void {
    const input = this.mounts.board.querySelector<HTMLInputElement>(
      `.tank-name-input[data-key="${editing.key}"]`,
    );
    if (!input) return;
    input.value = editing.value;
    input.focus();
    input.setSelectionRange(editing.start, editing.end);
  }

  private teamColumn(team: number, tanks: SetupTank[], count: number, teams: number): HTMLElement {
    const column = document.createElement('div');
    column.className = 'team-column';
    column.style.borderColor = teamHex(team);

    const title = document.createElement('div');
    title.className = 'team-title';
    title.style.color = teamHex(team);
    title.textContent = `TEAM ${team + 1} · ${count} tank${count === 1 ? '' : 's'}`;
    column.append(title);

    if (count > 0 && this.model.canEdit() && this.model.recolorTeam) {
      const button = this.button('RESET COLORS', `Give team ${team + 1} matching colours`, () =>
        this.model.recolorTeam!(team),
      );
      button.className = 'team-colours';
      column.append(button);
    }

    for (const tank of tanks) column.append(this.tankRow(tank, teams));
    if (count === 0) {
      const empty = document.createElement('div');
      empty.className = 'team-empty';
      empty.textContent = 'empty';
      column.append(empty);
    }
    return column;
  }

  private tankRow(tank: SetupTank, teams: number): HTMLElement {
    const row = document.createElement('div');
    row.className = 'tank-row';

    if (this.model.canColor?.(tank)) {
      row.append(this.colorPicker(tank));
    } else {
      const sprite = document.createElement('span');
      sprite.className = 'tank-sprite';
      sprite.style.backgroundImage = `url(${this.sprites[tank.color]})`;
      row.append(sprite);
    }

    if (this.model.canName?.(tank)) {
      const input = document.createElement('input');
      input.type = 'text';
      input.className = 'tank-name-input';
      input.style.color = colorHex(tank.color);
      input.maxLength = MAX_NAME;
      input.dataset.key = tank.key;
      input.value = tank.name;
      input.title = 'Tank name';
      input.addEventListener('change', () => this.model.setName?.(tank.key, input.value));
      row.append(input);
    } else {
      const name = document.createElement('span');
      name.className = 'tank-name';
      name.style.color = colorHex(tank.color);
      name.textContent = tank.name + (tank.isYou ? ' (you)' : '');
      row.append(name);
    }

    if (this.model.canMove(tank)) row.append(this.teamPicker(tank, teams));

    if (tank.isHost) row.append(this.badge('HOST', 'host'));
    else if (!tank.connected) row.append(this.badge('gone', 'gone'));
    if (tank.ready) row.classList.add('ready');
    if (tank.locals > 1) row.append(this.badge(`\u00d7${tank.locals}`, 'locals'));
    if (tank.isBot) row.append(this.badge(tank.badge ?? 'bot', 'bot'));

    if (this.model.makeHost && this.model.canEdit() && !tank.isBot && !tank.isHost) {
      const host = this.button('HOST', `Make ${tank.name} the host`, () =>
        this.model.makeHost!(tank),
      );
      host.className = 'make-host';
      row.append(host);
    }
    return row;
  }

  private teamPicker(tank: SetupTank, teams: number): HTMLElement {
    const trigger = this.button(`T${tank.team + 1}`, `Move ${tank.name} to another team`);
    trigger.className = 'team-pick';
    trigger.style.color = teamHex(tank.team);

    const menu = document.createElement('div');
    menu.className = 'team-menu';
    menu.hidden = true;

    const picker = this.popup(trigger, menu);
    for (let team = 0; team < teams; team++) {
      const option = this.button(`T${team + 1}`, `Team ${team + 1}`, () => {
        picker.close();
        this.model.setTeam(tank.key, team);
      });
      option.className = team === tank.team ? 'on' : '';
      option.style.color = teamHex(team);
      menu.append(option);
    }
    return picker.wrap;
  }

  private colorPicker(tank: SetupTank): HTMLElement {
    const trigger = this.button('', 'Tank colour');
    trigger.className = 'tank-sprite';
    trigger.style.backgroundImage = `url(${this.sprites[tank.color]})`;

    const menu = document.createElement('div');
    menu.className = 'color-menu';
    menu.hidden = true;

    const picker = this.popup(trigger, menu);
    for (let c = 0; c < COLOR_COUNT; c++) {
      const option = this.button('', `Colour ${c + 1}`, () => {
        picker.close();
        this.model.setColor?.(tank.key, c);
      });
      option.className = `tank-sprite${c === hueOf(tank.color) ? ' on' : ''}`;
      option.style.backgroundImage = `url(${this.sprites[c]})`;
      menu.append(option);
    }
    return picker.wrap;
  }

  /// A trigger that reveals `menu` when clicked and hides it again on a click
  /// outside it. Picking an option calls the returned `close`.
  private popup(trigger: HTMLElement, menu: HTMLElement): { wrap: HTMLElement; close: () => void } {
    const wrap = document.createElement('span');
    wrap.className = 'popup';
    const close = (): void => {
      menu.hidden = true;
      document.removeEventListener('pointerdown', onPointer, true);
      this.closePopup = null;
      if (this.boardStale) {
        this.boardStale = false;
        this.renderBoard();
      }
    };
    function onPointer(e: Event): void {
      if (!wrap.contains(e.target as Node)) close();
    }
    trigger.addEventListener('click', () => {
      if (!menu.hidden) {
        close();
        return;
      }
      const rect = trigger.getBoundingClientRect();
      menu.hidden = false;
      const fits = rect.bottom + menu.offsetHeight <= window.innerHeight;
      menu.style.left = `${Math.min(rect.left, window.innerWidth - menu.offsetWidth)}px`;
      menu.style.top = `${fits ? rect.bottom : Math.max(0, rect.top - menu.offsetHeight)}px`;
      this.closePopup = close;
      document.addEventListener('pointerdown', onPointer, true);
    });
    wrap.append(trigger, menu);
    return { wrap, close };
  }

  private renderOptions(mount: HTMLElement, group: OptionGroup): void {
    const setup = this.model.setup();
    const items: HTMLElement[] = [];
    for (const item of FEATURES) {
      const feature: Feature = item;
      if (feature.group !== group) continue;
      if (this.model.available?.(feature.id) === false) continue;
      const row = this.renderFeature(feature, setup);
      const previous = items[items.length - 1];
      if (feature.sameLine && previous !== undefined)
        previous.append(' ', ...Array.from(row.childNodes));
      else items.push(row);
    }
    if (group === 'map') items.push(this.renderSeed(setup.seed));
    mount.replaceChildren(...items);
  }

  private renderSeed(seed: number): HTMLElement {
    const label = document.createElement('label');
    label.className = 'opt';
    label.title = 'Map seed: the same seed always generates the same map';
    const input = document.createElement('input');
    input.type = 'number';
    input.min = '0';
    input.max = '4294967295';
    input.value = String(seed);
    input.disabled = !this.model.canEdit();
    input.addEventListener('change', () =>
      this.model.setSeed(Math.min(0xffff_ffff, Math.max(0, Math.trunc(Number(input.value)) || 0))),
    );
    const random = this.button('random', 'Pick a random seed', () =>
      this.model.setSeed(Math.floor(Math.random() * 0x1_0000_0000) >>> 0),
    );
    random.disabled = !this.model.canEdit();
    label.append('seed ', input, ' ', random);
    return label;
  }

  private renderFeature(feature: Feature, setup: MatchSetup): HTMLElement {
    if (feature.kind === 'counter') return this.renderCounter(feature, setup);
    const editable = this.model.canEdit();
    const value = featureValue(setup, feature.id);
    const set = (next: number | boolean): void => this.model.setOption(feature.id, next);
    let control: HTMLInputElement | HTMLSelectElement;
    if (feature.kind === 'choice' && feature.options) {
      const values = feature.values ?? feature.options.map((_, index) => index);
      const select = document.createElement('select');
      feature.options.forEach((option, index) => select.append(new Option(option, String(values[index]))));
      select.value = String(value);
      select.disabled = !editable;
      select.addEventListener('change', () => set(Number(select.value)));
      control = select;
    } else {
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = value === true;
      box.disabled = !editable;
      box.addEventListener('change', () => set(box.checked));
      control = box;
    }

    const label = optionRow(feature.label, feature.hint, control);
    if (
      this.model.canEdit() &&
      this.model.mixedLocalTeams?.() &&
      (feature.id === 'mineHints' || feature.id === 'mineSecrecy')
    ) {
      const warn = document.createElement('span');
      warn.className = 'warn';
      warn.textContent = '\u26a0';
      warn.title = `${feature.label} can be seen by players on other teams sharing one computer`;
      warn.addEventListener('click', (event) => event.preventDefault());
      label.append(' ', warn);
    }
    return label;
  }

  private badge(text: string, className: string): HTMLElement {
    const badge = document.createElement('span');
    badge.className = `badge ${className}`;
    badge.textContent = text;
    return badge;
  }

  private counter(c: Counter, disabled = false): HTMLElement {
    const group = document.createElement('span');
    group.className = 'board-group';
    const step = c.step ?? 1;
    const set = (count: number): void => c.set(Math.min(c.max, Math.max(c.min, count)));
    const minus = this.stepButton('\u2212', `Less ${c.label}`, () => set(c.value - step));
    const plus = this.stepButton('+', `More ${c.label}`, () => set(c.value + step));
    minus.disabled = disabled || c.value <= c.min;
    plus.disabled = disabled || c.value >= c.max;
    const value = document.createElement('b');
    value.textContent = String(c.value);
    value.style.minWidth = `${String(c.max).length}ch`;
    value.style.textAlign = 'center';
    group.append(c.label, minus, value, plus);
    return group;
  }

  private renderCounter(feature: Feature, setup: MatchSetup): HTMLElement {
    const row = document.createElement('div');
    row.className = 'opt';
    const group = this.counter(
      {
        label: feature.label,
        value: Number(featureValue(setup, feature.id)) || 0,
        min: feature.min ?? 0,
        max: feature.max ?? 0,
        step: feature.step,
        set: (count) => this.model.setOption(feature.id, count),
      },
      !this.model.canEdit(),
    );
    group.title = feature.hint;
    row.append(group);
    return row;
  }

  private iconButton(svg: string, label: string, onClick: () => void): HTMLButtonElement {
    const button = this.button('', label, onClick);
    button.className = 'icon';
    button.setAttribute('aria-label', label);
    button.innerHTML = svg;
    return button;
  }

  /// A `-`/`+` step that acts on the press, not the release. Acting rebuilds the
  /// board and replaces this button, so waiting for `click` drops rapid taps.
  /// Keyboard activation still comes as a `click` with no click count.
  private stepButton(text: string, title: string, act: () => void): HTMLButtonElement {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = text;
    button.title = title;
    button.addEventListener('pointerdown', (e) => {
      if (e.button === 0 && !button.disabled) act();
    });
    button.addEventListener('click', (e) => {
      if (e.detail === 0 && !button.disabled) act();
    });
    return button;
  }

  private button(text: string, title: string, onClick: () => void = () => {}): HTMLButtonElement {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = text;
    button.title = title;
    button.addEventListener('click', onClick);
    return button;
  }
}
