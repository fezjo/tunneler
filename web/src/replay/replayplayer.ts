import { dpr } from '../math';
import { TICKS_PER_SECOND } from '../clock';
import { Renderer } from '../render';
import { applyRecorded, type ReplayClip } from './replay';
import { Game } from '../wasm/pkg/tunneler_wasm.js';

export class ReplayPlayer {
  readonly el: HTMLDivElement;
  private who: HTMLSpanElement;
  private badges: HTMLDivElement;
  private view: HTMLDivElement;
  private renderer: Renderer;
  private game: Game | null = null;
  private loopState: Uint8Array | null = null;
  private inputs = new Uint8Array();
  private resyncs = new Map<number, Uint8Array>();
  private keyTick = 0;
  private tanks = 1;
  private directMask = 0;
  private start = 0;
  private end = 0;
  private raf = 0;
  private last = 0;
  private acc = 0;

  constructor(footprints: Int32Array[]) {
    this.el = document.createElement('div');
    this.el.className = 'rs-replay';
    this.el.hidden = true;
    const title = document.createElement('span');
    title.className = 'rs-replay-title';
    title.textContent = 'BEST PLAY';
    this.who = document.createElement('span');
    this.who.className = 'rs-replay-who';
    this.badges = document.createElement('div');
    this.badges.className = 'rs-replay-badges';
    const head = document.createElement('div');
    head.className = 'rs-replay-head';
    head.append(title, this.who, this.badges);
    this.view = document.createElement('div');
    this.view.className = 'rs-replay-view';
    const frame = document.createElement('div');
    frame.className = 'frame';
    this.view.append(frame);
    this.el.append(head, this.view);
    this.renderer = new Renderer(frame, footprints);
  }

  show(
    clip: ReplayClip,
    colors: number[],
    focusName: string,
    names: string[],
    showNames: boolean,
  ): void {
    this.hide();
    this.who.textContent = focusName;
    this.badges.replaceChildren();
    for (const badge of clip.badges) {
      const el = document.createElement('span');
      el.className = 'rs-replay-badge';
      el.dataset.kind = badge.kind;
      el.textContent = badge.label;
      this.badges.append(el);
    }
    this.renderer.setColors(colors);
    this.renderer.setNames(names);
    this.renderer.setShowNames(showNames);
    this.renderer.setReplayTank(clip.focus);

    let game: Game | null = null;
    try {
      game = Game.from_config(clip.config);
      game.restore_state(clip.keyframe);
      this.inputs = Uint8Array.from(clip.inputs);
      this.resyncs = new Map(clip.resyncs.map((key) => [key.tick, key.state]));
      this.keyTick = clip.keyframeTick;
      this.tanks = clip.tanks;
      this.directMask = clip.directMask;
      this.start = Math.max(clip.startTick, clip.keyframeTick);
      const lastState = clip.keyframeTick + Math.floor(this.inputs.length / this.tanks);
      this.end = Math.min(clip.endTick, lastState);
      if (this.end <= this.start) return;
      while (game.tick() < this.start) {
        this.step(game);
        this.resync(game);
      }
      game.take_sounds();
      this.loopState = game.save_state();
      const replay = game;
      this.game = replay;
      game = null;
      this.el.hidden = false;
      this.resize();
      this.renderer.draw(replay);
      this.last = performance.now();
      this.acc = 0;
      this.raf = requestAnimationFrame(this.frame);
    } catch {
      this.hide();
    } finally {
      game?.free();
    }
  }

  /// The window can change between clips (a browser zoom, a moved window), so
  /// measure before every drawn frame, like a live match does.
  private resize(): void {
    const scale = dpr();
    this.renderer.setWindow(this.view.clientWidth * scale, this.view.clientHeight * scale);
  }

  hide(): void {
    if (this.raf !== 0) cancelAnimationFrame(this.raf);
    this.raf = 0;
    this.game?.free();
    this.game = null;
    this.loopState = null;
    this.resyncs.clear();
    this.el.hidden = true;
  }

  private step(game: Game): void {
    const at = (game.tick() - this.keyTick) * this.tanks;
    if (at < 0 || at + this.tanks > this.inputs.length) return;
    const inputs = this.inputs.subarray(at, at + this.tanks);
    applyRecorded(game, inputs, this.directMask);
    game.step();
  }

  private resync(game: Game): void {
    const state = this.resyncs.get(game.tick());
    if (state) game.restore_state(state);
  }

  private frame = (now: number): void => {
    const game = this.game;
    if (!game) return;
    const stepMs = 1000 / TICKS_PER_SECOND;
    this.acc += Math.min(100, now - this.last);
    this.last = now;
    let steps = 0;
    while (this.acc >= stepMs && steps < 8) {
      if (game.tick() >= this.end) {
        if (this.loopState) game.restore_state(this.loopState);
        this.acc = 0;
        break;
      }
      this.step(game);
      this.resync(game);
      this.acc -= stepMs;
      steps += 1;
    }
    game.take_sounds();
    this.resize();
    this.renderer.draw(game);
    this.raf = requestAnimationFrame(this.frame);
  };
}
