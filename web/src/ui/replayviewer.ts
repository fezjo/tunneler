import { TICKS_PER_SECOND } from '../clock';
import { collectRecordings } from '../replay/history';
import type { HistoryStore, RecordingFile, RoundRecord } from '../replay/history';
import { applyRecorded } from '../replay/replay';
import { forgetFolder, loadFolder, saveFolder } from '../replay/folders';
import { loadNotes, saveNote, type Note } from '../replay/notes';
import { clamp, dpr } from '../math';
import { paletteColors } from '../palette';
import { OVERVIEW_H, OVERVIEW_W } from '../layout';
import { Renderer } from '../render';
import { drawOverview } from '../render/overview';
import { Game } from '../wasm/pkg/tunneler_wasm.js';

const SPEEDS = [0.1, 0.25, 0.5, 0.75, 1, 1.5, 2, 4, 8];
const WATCH_MS = 2000;

function div(className: string): HTMLDivElement {
  const el = document.createElement('div');
  el.className = className;
  return el;
}

function button(label: string, className: string, click: () => void): HTMLButtonElement {
  const el = document.createElement('button');
  el.type = 'button';
  el.className = className;
  el.textContent = label;
  el.addEventListener('click', click);
  return el;
}

export interface ReplayDefaults {
  names: boolean;
  plans: boolean;
  zoomOut: boolean;
  zoomFactor: number;
  mapPane: boolean;
}

export class ReplayViewer {
  readonly root: HTMLDivElement;
  onOpen: (() => void) | null = null;
  onClose: (() => void) | null = null;
  private gamesEl: HTMLDivElement;
  private titleEl: HTMLParagraphElement;
  private view: HTMLDivElement;
  private renderer: Renderer;
  private viewFrame: HTMLDivElement;
  private mapCanvas: HTMLCanvasElement;
  private mapCtx: CanvasRenderingContext2D;
  private timeline: HTMLInputElement;
  private killsEl: HTMLDivElement;
  private statusEl: HTMLParagraphElement;
  private importEl: HTMLParagraphElement;
  private playBtn: HTMLButtonElement;
  private speedBtn: HTMLButtonElement;
  private toggles: { button: HTMLButtonElement; on: () => boolean; usable: () => boolean }[] = [];
  private showSays = true;
  private showPlans = true;
  private namesOn = false;
  private zoomOut = false;
  private zoomFactor = 2;
  private mapPane = false;
  private fullMap = false;
  private full = false;
  private rounds: RoundRecord[] = [];
  private signature: string | null = null;
  private selectedGame = '';
  private record: RoundRecord | null = null;
  private game: Game | null = null;
  private tick = 0;
  private playing = false;
  private reverse = false;
  private speed = 1;
  private raf = 0;
  private last = 0;
  private acc = 0;
  private folder: FileSystemDirectoryHandle | null = null;
  private collapsed = new Set<string>();
  private scanning = false;
  private notes = new Map<string, Note>();
  private noteInput: HTMLInputElement;
  private watcher = 0;

  constructor(
    root: HTMLDivElement,
    footprints: Int32Array[],
    private history: HistoryStore,
    private defaults: () => ReplayDefaults,
  ) {
    this.root = root;
    this.gamesEl = div('replays-games');
    this.titleEl = document.createElement('p');
    this.titleEl.className = 'replays-title';
    this.titleEl.textContent = 'select a round';
    this.view = div('replays-view');
    this.viewFrame = div('frame');
    this.view.append(this.viewFrame);
    this.renderer = new Renderer(this.viewFrame, footprints);
    this.renderer.setInputOverlay(true);
    this.mapCanvas = document.createElement('canvas');
    this.mapCanvas.width = OVERVIEW_W;
    this.mapCanvas.height = OVERVIEW_H;
    this.mapCanvas.style.cssText =
      'width:100%;height:100%;object-fit:contain;image-rendering:pixelated';
    this.mapCtx = this.mapCanvas.getContext('2d')!;
    this.view.append(this.mapCanvas);
    this.fullMap = new URLSearchParams(location.search).get('overview') === '1';
    this.showMap();
    window.addEventListener('resize', () => this.relayout());
    document.addEventListener('fullscreenchange', () => {
      if (this.full && document.fullscreenElement !== this.root) this.setFullscreen(false);
    });
    this.timeline = document.createElement('input');
    this.timeline.type = 'range';
    this.timeline.className = 'replays-timeline';
    this.timeline.min = '0';
    this.timeline.max = '1';
    this.timeline.step = '1';
    this.timeline.addEventListener('input', () => {
      const target = this.start() + Number(this.timeline.value);
      this.pause();
      this.seek(target);
    });
    this.timeline.addEventListener('change', () => this.timeline.blur());
    this.killsEl = div('replays-kills');
    this.statusEl = document.createElement('p');
    this.statusEl.className = 'replays-status';
    this.importEl = document.createElement('p');
    this.importEl.className = 'replays-status';
    this.playBtn = button('PLAY', 'replays-play', () => this.togglePlay());

    const restart = button('RESTART', 'replays-btn', () => this.restart());
    const prevTick = button('-1 TICK', 'replays-btn', () => this.stepTick(-1));
    const nextTick = button('+1 TICK', 'replays-btn', () => this.stepTick(1));
    const rewindBtn = button('REWIND', 'replays-btn', () => this.rewind());
    const slower = button('SLOWER', 'replays-btn', () => this.stepSpeed(-1));
    const faster = button('FASTER', 'replays-btn', () => this.stepSpeed(1));
    const prevKillBtn = button('PREV KILL', 'replays-btn', () => this.prevKill());
    const nextBtn = button('NEXT KILL', 'replays-btn', () => this.nextKill());
    const plansBtn = this.toggle(
      'PLANS',
      () => this.showPlans,
      (on) => this.setShowPlans(on),
      () => this.record?.plans != null,
    );
    const namesBtn = this.toggle('NAMES', () => this.namesOn, (on) => this.setNamesShown(on));
    const saysBtn = this.toggle(
      'SAYS',
      () => this.showSays,
      (on) => this.setSaysShown(on),
      () => this.record?.says != null,
    );
    const zoomBtn = this.toggle('ZOOM OUT', () => this.zoomOut, (on) => this.setZoomOut(on));
    const paneBtn = this.toggle('MAP PANE', () => this.mapPane, (on) => this.setMapPane(on));
    const mapBtn = this.toggle('FULL MAP', () => this.fullMap, (on) => this.setFullMap(on));
    const fullBtn = this.toggle('FULLSCREEN', () => this.full, (on) => this.setFullscreen(on));
    const hasRecord = (): boolean => this.record !== null;
    const starBtn = this.toggle(
      'STAR',
      () => this.noteOf()?.starred ?? false,
      (on) => this.annotate({ starred: on }),
      hasRecord,
    );
    const noteBtn = this.toggle(
      'NOTE',
      () => !this.noteInput.hidden,
      (on) => this.showNoteField(on),
      hasRecord,
    );
    this.noteInput = document.createElement('input');
    this.noteInput.className = 'replays-note-input';
    this.noteInput.placeholder = 'note for this replay';
    this.noteInput.hidden = true;
    this.noteInput.addEventListener('change', () =>
      this.annotate({ text: this.noteInput.value.trim() }),
    );
    this.noteInput.addEventListener('keydown', (event) => {
      event.stopPropagation();
      if (event.key !== 'Enter' && event.key !== 'Escape') return;
      if (event.key === 'Escape') this.noteInput.value = this.noteOf()?.text ?? '';
      this.noteInput.blur();
      this.showNoteField(false);
    });
    this.speedBtn = button('1x', 'replays-speed', () => this.setSpeed(1));

    const controls = div('replays-controls');
    controls.append(
      this.playBtn,
      restart,
      rewindBtn,
      prevTick,
      nextTick,
      slower,
      faster,
      this.speedBtn,
      prevKillBtn,
      nextBtn,
      plansBtn,
      namesBtn,
      saysBtn,
      zoomBtn,
      paneBtn,
      mapBtn,
      fullBtn,
      starBtn,
      noteBtn,
    );

    const head = div('replays-head');
    head.append(this.titleEl, this.statusEl);
    const stage = div('replays-stage');
    stage.append(this.view, controls);
    const main = div('replays-main');
    main.append(head, this.noteInput, stage, this.timeline, this.killsEl);

    const body = div('replays-body');

    const clear = button('CLEAR YOUR GAMES', 'replays-close', () => {
      this.pause();
      this.drop();
      void this.history.clear().then(() => this.refresh());
    });
    const clearImported = button('CLEAR IMPORTS', 'replays-close', () => {
      if (this.record?.source === 'imported') {
        this.pause();
        this.drop();
      }
      this.folder = null;
      void forgetFolder();
      void this.history.clearImports().then(() => this.refresh());
    });
    const close = button('BACK', 'replays-close', () => this.close());
    const filePicker = this.picker(false);
    const folderPicker = this.picker(true);
    const importFile = button('IMPORT FILE', 'replays-close', () => filePicker.click());
    const importFolder = button('IMPORT FOLDER', 'replays-close', () => {
      if (window.showDirectoryPicker) void this.pickFolder();
      else folderPicker.click();
    });
    for (const picker of [filePicker, folderPicker]) {
      picker.addEventListener('change', () => void this.importPicked(picker));
    }
    const actions = div('replays-actions');
    actions.append(
      importFile,
      importFolder,
      clearImported,
      clear,
      close,
      this.importEl,
      filePicker,
      folderPicker,
    );
    const side = div('replays-side');
    side.append(this.gamesEl, actions);
    body.append(side, main);

    this.root.replaceChildren(body);
    this.root.hidden = true;
  }

  private picker(folder: boolean): HTMLInputElement {
    const picker = document.createElement('input');
    picker.type = 'file';
    picker.multiple = true;
    picker.hidden = true;
    if (folder) picker.webkitdirectory = true;
    else picker.accept = '.tun,.gz';
    return picker;
  }

  private async importPicked(picker: HTMLInputElement): Promise<void> {
    const files = Array.from(picker.files ?? [], (file) => ({
      file,
      path: file.webkitRelativePath || file.name,
    }));
    picker.value = '';
    await this.import(files);
  }

  private async import(files: RecordingFile[]): Promise<void> {
    await this.history.importFiles(files);
    await this.refresh();
  }

  private async pickFolder(): Promise<void> {
    let folder: FileSystemDirectoryHandle;
    try {
      folder = await window.showDirectoryPicker!({ mode: 'read' });
    } catch {
      return;
    }
    this.folder = folder;
    void saveFolder(folder);
    await this.rescan();
    this.watch();
  }

  private async rescan(): Promise<void> {
    const folder = this.folder;
    if (!folder) return;
    if (this.scanning) return;
    this.scanning = true;
    try {
      const files = await collectRecordings(folder, folder.name);
      if (this.folder === folder) await this.import(files);
    } catch {
      return;
    } finally {
      this.scanning = false;
    }
  }

  private watch(): void {
    if (this.watcher !== 0) return;
    this.watcher = window.setInterval(() => {
      if (!this.visible) return;
      void this.rescan();
      void this.refresh();
    }, WATCH_MS);
  }

  private unwatch(): void {
    if (this.watcher === 0) return;
    window.clearInterval(this.watcher);
    this.watcher = 0;
  }

  get visible(): boolean {
    return !this.root.hidden;
  }

  async open(): Promise<void> {
    this.root.hidden = false;
    const defaults = this.defaults();
    this.namesOn = defaults.names;
    this.showPlans = defaults.plans;
    this.zoomOut = defaults.zoomOut;
    this.zoomFactor = defaults.zoomFactor;
    this.mapPane = defaults.mapPane;
    this.applyView();
    this.onOpen?.();
    this.resize();
    this.notes = await loadNotes();
    await this.refresh();
    this.resize();
    this.watch();
    if (!this.folder) this.folder = await loadFolder();
    await this.resumeFolder();
  }

  private async resumeFolder(): Promise<void> {
    const folder = this.folder;
    if (!folder) return;
    try {
      if ((await folder.queryPermission({ mode: 'read' })) !== 'granted') {
        this.folder = null;
        this.importEl.textContent = 'press IMPORT FOLDER to reconnect the recorded folder';
        return;
      }
    } catch {
      this.folder = null;
      return;
    }
    await this.rescan();
  }

  private resize(): void {
    const scale = dpr();
    const width = (this.view.clientWidth || 640) * scale;
    const height = (this.view.clientHeight || 400) * scale;
    this.renderer.setWindow(width, height);
  }

  close(): void {
    if (this.full) this.setFullscreen(false);
    this.pause();
    this.drop();
    this.unwatch();
    this.signature = null;
    this.root.hidden = true;
    this.onClose?.();
  }

  private async refresh(): Promise<void> {
    const rounds = await this.history.rounds();
    if (!this.visible) return;
    this.rounds = rounds;
    const signature = rounds
      .map((round) => `${round.id}:${round.createdAt}:${round.endTick}`)
      .join('|');
    if (signature === this.signature) return;
    this.signature = signature;
    if (this.rounds.length === 0) {
      this.selectedGame = '';
      this.renderGames();
      return;
    }
    if (!this.rounds.some((round) => round.gameId === this.selectedGame)) {
      this.selectedGame = this.games()[0][1][0].gameId;
    }
    this.renderGames();
    if (!this.record) {
      const latest = this.games()[0][1];
      this.select(latest[latest.length - 1]);
    }
  }

  private games(): [string, RoundRecord[]][] {
    const grouped = new Map<string, RoundRecord[]>();
    for (const round of this.rounds) {
      const list = grouped.get(round.gameId);
      if (list) list.push(round);
      else grouped.set(round.gameId, [round]);
    }
    const games = [...grouped.entries()];
    for (const [, records] of games) records.sort((a, b) => a.round - b.round);
    games.sort((a, b) => b[1][0].createdAt - a[1][0].createdAt);
    return games;
  }

  private renderGames(): void {
    this.gamesEl.replaceChildren();
    const games = this.games();
    if (games.length === 0) {
      const empty = document.createElement('p');
      empty.className = 'replays-empty';
      empty.textContent = 'no replays yet';
      this.gamesEl.append(empty);
      return;
    }
    for (const [title, source] of [
      ['IMPORTED FILES', 'imported'],
      ['YOUR GAMES', 'local'],
    ] as const) {
      const group = games.filter(([, records]) => records[0].source === source);
      if (group.length === 0) continue;
      const folded = this.collapsed.has(source);
      const heading = button(
        `${folded ? '▸' : '▾'} ${title} (${group.length})`,
        'replays-section',
        () => {
          if (folded) this.collapsed.delete(source);
          else this.collapsed.add(source);
          this.renderGames();
        },
      );
      this.gamesEl.append(heading);
      if (!folded) for (const [gameId, records] of group) this.renderGame(gameId, records);
    }
  }

  private renderGame(gameId: string, records: RoundRecord[]): void {
    const first = records[0];
    const count = records.length;
    const game = div('replays-game');
    const date = new Date(first.createdAt).toLocaleString();
    const name = first.gameId.slice(first.gameId.lastIndexOf('/') + 1);
    const starred = records.some((record) => this.notes.get(record.id)?.starred);
    const label =
      first.source === 'imported'
        ? `${name} \u00b7 ${date}${count > 1 ? ` \u00b7 ${count} replays` : ''}`
        : `${date} \u00b7 ${count} round${count === 1 ? '' : 's'}`;
    const head = button(`${starred ? '* ' : ''}${label}`, 'replays-game-head', () => {
      this.selectedGame = gameId;
      this.renderGames();
    });
    if (first.source === 'imported') head.title = first.gameId;
    game.classList.toggle('open', gameId === this.selectedGame);
    game.append(head);
    if (gameId !== this.selectedGame) {
      this.gamesEl.append(game);
      return;
    }
    const list = div('replays-rounds');
    for (const record of records) {
      const names = record.names.filter(Boolean).join(' vs ') || `${record.tanks} tanks`;
      const from = record.startTick
        ? ` from ${(record.startTick / TICKS_PER_SECOND).toFixed(1)}s`
        : '';
      let roundLabel: string;
      if (record.source === 'imported') {
        roundLabel = count > 1 ? `MATCH ${record.round + 1} \u00b7 ${names}` : names;
      } else {
        roundLabel = `ROUND ${record.round + 1}${from} \u00b7 ${names}`;
      }
      const note = this.notes.get(record.id);
      const roundBtn = button(
        `${note?.starred ? '* ' : ''}${roundLabel}`,
        'replays-round',
        () => this.select(record),
      );
      roundBtn.classList.toggle('on', record.id === this.record?.id);
      list.append(roundBtn);
      if (note?.text) {
        const line = document.createElement('p');
        line.className = 'replays-round-note';
        line.textContent = note.text;
        list.append(line);
      }
    }
    if (first.source === 'local') {
      list.append(
        button('DELETE GAME', 'replays-round', () => {
          if (records.some((record) => record.id === this.record?.id)) {
            this.pause();
            this.drop();
          }
          void this.history.remove(gameId).then(() => this.refresh());
        }),
      );
    }
    game.append(list);
    this.gamesEl.append(game);
  }

  private start(): number {
    return this.record?.startTick ?? 0;
  }

  private end(): number {
    const record = this.record;
    if (!record) return 0;
    const recorded = Math.floor(record.inputs.length / record.tanks);
    return Math.min(record.endTick, record.startTick + recorded);
  }

  private select(record: RoundRecord): void {
    this.pause();
    this.drop();
    this.record = record;
    this.reverse = false;
    this.noteInput.hidden = true;
    try {
      this.game = Game.from_config(record.config);
    } catch {
      this.record = null;
      this.titleEl.textContent = 'this round cannot be replayed';
      this.statusEl.textContent = '';
      this.killsEl.replaceChildren();
      this.timeline.disabled = true;
      this.renderGames();
      return;
    }
    this.renderer.setColors(paletteColors(record.colors, record.teams));
    this.renderer.setNames(record.names);
    this.renderer.setShowNames(this.namesOn);
    this.renderer.setReplayTank(null);
    this.renderer.setLocal(null);
    this.titleEl.textContent = record.direct ? 'MATCH' : `ROUND ${record.round + 1}`;
    this.titleEl.title = record.setup ?? '';
    this.resize();
    this.buildKills();
    this.timeline.max = String(Math.max(1, this.end() - record.startTick));
    this.timeline.disabled = this.end() <= record.startTick;
    this.seek(record.startTick);
    this.renderGames();
  }

  private drop(): void {
    this.game?.free();
    this.game = null;
    this.record = null;
  }

  private seek(target: number): void {
    const record = this.record;
    const game = this.game;
    if (!record || !game) return;
    const wanted = clamp(target, record.startTick, this.end());
    let key = record.keyframes[0];
    for (const frame of record.keyframes) {
      if (frame.tick > wanted) break;
      key = frame;
    }
    try {
      if (game.tick() > wanted || game.tick() < key.tick) game.restore_state(key.state);
      let guard = 0;
      while (game.tick() < wanted && guard++ <= wanted - key.tick) {
        const at = (game.tick() - record.startTick) * record.tanks;
        if (at < 0 || at + record.tanks > record.inputs.length) break;
        const inputs = record.inputs.subarray(at, at + record.tanks);
        applyRecorded(game, inputs, record.directMask);
        game.step();
      }
      game.take_sounds();
      this.tick = game.tick();
      const at = (this.tick - record.startTick) * record.tanks;
      if (at >= 0 && at + record.tanks <= record.inputs.length) {
        applyRecorded(game, record.inputs.subarray(at, at + record.tanks), record.directMask);
      }
      this.renderer.setBotPlans(this.showPlans ? (record.plans?.at(this.tick) ?? null) : null);
      this.renderer.setSays(this.showSays ? this.sayings(record) : null);
      if (this.fullMap) {
        drawOverview(this.mapCtx, game, paletteColors(record.colors, record.teams));
      } else {
        this.renderer.draw(game);
      }
      this.updateHud();
    } catch (error) {
      console.error(error);
      this.titleEl.textContent = 'this round cannot be replayed';
      this.pause();
    }
  }

  private play(): void {
    if (!this.game || !this.record) return;
    this.playing = true;
    this.last = performance.now();
    this.acc = 0;
    if (this.raf === 0) this.raf = requestAnimationFrame(this.frame);
    this.updateHud();
  }

  private pause(): void {
    this.playing = false;
    if (this.raf !== 0) cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.updateHud();
  }

  togglePlay(): void {
    if (!this.game || !this.record) return;
    if (this.playing) {
      this.pause();
      return;
    }
    if (this.reverse) this.reverse = false;
    if (this.tick >= this.end()) this.seek(this.start());
    this.play();
  }

  rewind(): void {
    if (!this.game || !this.record) return;
    if (this.playing && this.reverse) {
      this.pause();
      return;
    }
    this.reverse = true;
    if (this.tick <= this.start()) this.seek(this.end());
    this.play();
  }

  setShowPlans(on: boolean): void {
    this.showPlans = on;
    if (this.game) this.seek(this.tick);
  }

  setSpeed(factor: number): void {
    this.speed = clamp(factor, SPEEDS[0], SPEEDS[SPEEDS.length - 1]);
    this.updateHud();
  }

  stepSpeed(direction: number): void {
    let index = SPEEDS.indexOf(this.speed);
    if (index < 0) index = SPEEDS.findIndex((speed) => speed > this.speed);
    if (index < 0) index = SPEEDS.length - 1;
    this.setSpeed(SPEEDS[clamp(index + direction, 0, SPEEDS.length - 1)]);
  }

  stepTick(direction: number): void {
    if (!this.record) return;
    this.pause();
    this.seek(clamp(this.tick + direction, this.start(), this.end()));
  }

  private leadIn(kill: { tick: number }): number {
    return Math.max(this.start(), kill.tick - TICKS_PER_SECOND);
  }

  nextKill(): void {
    const record = this.record;
    if (!record) return;
    const kill =
      record.kills.find((entry) => this.leadIn(entry) > this.tick) ??
      record.kills.find((entry) => entry.tick > this.tick);
    if (!kill) return;
    this.pause();
    const target = this.leadIn(kill);
    this.seek(target > this.tick ? target : kill.tick);
  }

  prevKill(): void {
    const kill = this.record?.kills.filter((entry) => this.leadIn(entry) < this.tick).pop();
    if (kill) this.seekKill(kill);
  }

  seekKill(kill: { tick: number }): void {
    this.pause();
    this.seek(this.leadIn(kill));
  }

  kills(): { tick: number; label: string }[] {
    const record = this.record;
    if (!record) return [];
    const name = (slot: number): string => record.names[slot] || `P${slot + 1}`;
    return record.kills.map((kill) => {
      const seconds = Math.floor((kill.tick - record.startTick) / TICKS_PER_SECOND);
      const time = `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
      return { tick: kill.tick, label: `${time} ${name(kill.killer)} → ${name(kill.victim)}` };
    });
  }

  restart(): void {
    this.pause();
    this.seek(this.start());
  }

  skip(seconds: number): void {
    this.seek(this.tick + Math.round(seconds * TICKS_PER_SECOND));
  }

  seekSeconds(seconds: number): void {
    this.seek(this.start() + Math.round(seconds * TICKS_PER_SECOND));
  }

  get isPlaying(): boolean {
    return this.playing;
  }

  get currentSpeed(): number {
    return this.speed;
  }

  private sayings(record: RoundRecord): Map<number, string> {
    const latest = new Map<number, string>();
    for (const say of record.says?.at(this.tick) ?? []) latest.set(say.from, say.text);
    return latest;
  }

  setSaysShown(on: boolean): void {
    this.showSays = on;
    if (this.game) this.seek(this.tick);
  }

  get saysShown(): boolean {
    return this.showSays;
  }

  setNamesShown(on: boolean): void {
    this.namesOn = on;
    this.applyView();
  }

  private noteOf(): Note | undefined {
    return this.record ? this.notes.get(this.record.id) : undefined;
  }

  private annotate(change: Partial<Note>): void {
    const record = this.record;
    if (!record) return;
    const note = { starred: false, text: '', ...this.notes.get(record.id), ...change };
    if (note.starred || note.text) this.notes.set(record.id, note);
    else this.notes.delete(record.id);
    void saveNote(record.id, note);
    this.renderGames();
    this.syncToggles();
  }

  showNoteField(on: boolean): void {
    this.noteInput.hidden = !on;
    if (on) {
      this.noteInput.value = this.noteOf()?.text ?? '';
      this.noteInput.focus();
    }
    this.syncToggles();
    this.relayout();
  }

  get starred(): boolean {
    return this.noteOf()?.starred ?? false;
  }

  get note(): string {
    return this.noteOf()?.text ?? '';
  }

  setStarred(on: boolean): void {
    this.annotate({ starred: on });
  }

  setNote(text: string): void {
    this.annotate({ text: text.trim() });
  }

  setZoomOut(on: boolean): void {
    this.zoomOut = on;
    this.applyView();
  }

  setZoomFactor(factor: number): void {
    this.zoomFactor = clamp(Math.trunc(factor), 2, 10);
    this.applyView();
  }

  setMapPane(on: boolean): void {
    this.mapPane = on;
    this.applyView();
  }

  setFullMap(on: boolean): void {
    this.fullMap = on;
    this.showMap();
    if (this.game) this.seek(this.tick);
  }

  setFullscreen(on: boolean): void {
    this.full = on;
    this.root.classList.toggle('full', on);
    if (on) void this.root.requestFullscreen?.().catch(() => undefined);
    else if (document.fullscreenElement === this.root) void document.exitFullscreen();
    requestAnimationFrame(() => this.relayout());
  }

  get zoomedOut(): boolean {
    return this.zoomOut;
  }

  get zoomFactorValue(): number {
    return this.zoomFactor;
  }

  get mapPaneShown(): boolean {
    return this.mapPane;
  }

  get fullMapShown(): boolean {
    return this.fullMap;
  }

  get fullscreen(): boolean {
    return this.full;
  }

  private toggle(
    label: string,
    on: () => boolean,
    set: (on: boolean) => void,
    usable: () => boolean = () => true,
  ): HTMLButtonElement {
    const toggle = button(label, 'replays-btn', () => {
      set(!on());
      this.syncToggles();
    });
    this.toggles.push({ button: toggle, on, usable });
    return toggle;
  }

  private syncToggles(): void {
    for (const { button, on, usable } of this.toggles) {
      button.classList.toggle('on', on());
      button.disabled = !usable();
    }
  }

  private showMap(): void {
    this.viewFrame.hidden = this.fullMap;
    this.mapCanvas.hidden = !this.fullMap;
  }

  private applyView(): void {
    this.renderer.setShowNames(this.namesOn);
    this.renderer.setZoom(this.zoomOut ? this.zoomFactor : 1);
    this.renderer.setOverviewPane(this.mapPane);
    this.syncToggles();
    if (this.game) this.seek(this.tick);
  }

  private relayout(): void {
    if (!this.visible) return;
    this.resize();
    if (this.game) this.seek(this.tick);
  }

  get namesShown(): boolean {
    return this.namesOn;
  }

  get plansShown(): boolean {
    return this.showPlans;
  }

  get hasPlans(): boolean {
    return this.record?.plans != null;
  }

  get hasRecord(): boolean {
    return this.record !== null;
  }

  private frame = (now: number): void => {
    this.raf = 0;
    if (!this.playing || !this.record || !this.game) return;
    const dt = Math.min(100, now - this.last);
    this.last = now;
    const direction = this.reverse ? -1 : 1;
    this.acc += (dt / 1000) * TICKS_PER_SECOND * this.speed * direction;
    const whole = Math.trunc(this.acc);
    if (whole !== 0) {
      this.acc -= whole;
      const limit = this.reverse ? this.start() : this.end();
      const next = this.tick + whole;
      if ((this.reverse && next <= limit) || (!this.reverse && next >= limit)) {
        this.seek(limit);
        this.pause();
        return;
      }
      this.seek(next);
    }
    this.raf = requestAnimationFrame(this.frame);
  };

  private updateHud(): void {
    this.syncToggles();
    const record = this.record;
    if (!record) {
      this.statusEl.textContent = '';
      this.playBtn.textContent = 'PLAY';
      return;
    }
    const seconds = (this.tick - record.startTick) / TICKS_PER_SECOND;
    const total = (this.end() - record.startTick) / TICKS_PER_SECOND;
    this.timeline.value = String(this.tick - record.startTick);
    this.statusEl.textContent =
      `${seconds.toFixed(2)} / ${total.toFixed(2)}s \u00b7 tick ${this.tick}` +
      (this.reverse ? ' \u00b7 rewinding' : '') +
      (this.playing ? '' : ' \u00b7 paused');
    this.playBtn.textContent = this.playing ? 'PAUSE' : 'PLAY';
    this.speedBtn.textContent = `${this.speed}x`;
  }

  private buildKills(): void {
    this.killsEl.replaceChildren();
    const record = this.record;
    const end = this.end();
    if (!record || end <= record.startTick) return;
    for (const kill of record.kills) {
      const mark = document.createElement('button');
      mark.type = 'button';
      mark.className = 'replays-kill';
      mark.style.left = `${((kill.tick - record.startTick) / (end - record.startTick)) * 100}%`;
      mark.title = `${record.names[kill.killer] || `P${kill.killer + 1}`} \u2192 ${record.names[kill.victim] || `P${kill.victim + 1}`}`;
      mark.addEventListener('click', () => {
        this.pause();
        this.seek(kill.tick);
      });
      this.killsEl.append(mark);
    }
  }
}
