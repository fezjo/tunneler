import type { Client } from './client';
import { TICKS_PER_SECOND } from './clock';

interface Sent {
  before: number[];
  after: number[];
  at: number;
}

interface Sample {
  at: number;
  p50: number | null;
  p95: number | null;
  last: number | null;
  frameMax: number | null;
}

const SAMPLE_MS = 500;
const WINDOW_MS = 60_000;
const HISTORY = WINDOW_MS / SAMPLE_MS + 2;
const FRAME_WINDOW_MS = 10_000;
const LAG_WINDOW_MS = 10_000;
const INPUT_WINDOW_MS = 10_000;
const GRAPH_W = 352;
const GRAPH_H = 120;
const PLOT_L = 32;
const PLOT_R = GRAPH_W - 4;
const RTT_TOP = 14;
const RTT_H = 62;
const GAP_TOP = 88;
const GAP_H = 26;

export class Measure {
  private root: HTMLDivElement;
  private box: HTMLPreElement;
  private canvas: HTMLCanvasElement;
  private graph: CanvasRenderingContext2D;
  private frames: number[] = [];
  private frameAt: number[] = [];
  private lags: number[] = [];
  private lagAt: number[] = [];
  private inputs: number[] = [];
  private inputAt: number[] = [];
  private bucket: number[] = [];
  private history: Sample[] = [];
  private lastFrame = 0;
  private lastAt = 0;
  private lastTick = 0;
  private game: unknown = null;
  private lastSent: number[] = [];
  private lastApplied: number[] = [];
  private pending: Sent | null = null;
  private keyAt = 0;
  private active = false;
  private started = false;
  private startedAt = 0;
  private reportedAt = 0;
  private lastPingAt = 0;

  constructor(private client: Client) {
    this.root = document.createElement('div');
    this.root.id = 'measure';
    this.root.hidden = true;
    this.root.style.cssText =
      'position:fixed;left:0;top:0;z-index:99999;padding:6px 8px;background:#000c;' +
      'color:#0f0;font:12px monospace;line-height:1.25;pointer-events:none';
    this.box = document.createElement('pre');
    this.box.style.cssText = 'margin:0;font:inherit;white-space:pre';
    this.canvas = document.createElement('canvas');
    this.canvas.width = GRAPH_W;
    this.canvas.height = GRAPH_H;
    this.canvas.style.cssText = 'display:block;margin-top:4px;image-rendering:pixelated';
    this.root.append(this.box, this.canvas);
    document.body.append(this.root);
    this.graph = this.canvas.getContext('2d')!;
    window.addEventListener('keydown', () => (this.keyAt = performance.now()), true);
  }

  get visible(): boolean {
    return !this.root.hidden;
  }

  setVisible(on: boolean): void {
    this.root.hidden = !on;
    if (!on) return;
    const now = performance.now();
    while (this.history.length > 0 && this.history[0].at < now - WINDOW_MS) this.history.shift();
    this.reportedAt = 0;
    this.lastFrame = now;
    this.lastAt = now;
    this.lastTick = this.client.state.game?.tick() ?? 0;
    this.bucket = [];
    this.pending = null;
    this.lastSent = [];
    this.lastApplied = [];
    if (!this.started) this.box.textContent = 'MEASURE\nwaiting for a match';
    this.draw(now);
  }

  sent(buttons: number[]): void {
    if (!this.visible) return;
    if (buttons.length === this.lastSent.length && buttons.every((b, i) => b === this.lastSent[i])) {
      return;
    }
    this.pending = { before: this.lastSent.slice(), after: buttons.slice(), at: performance.now() };
    this.lastSent = buttons.slice();
  }

  applied(buttons: number[]): void {
    if (!this.visible) return;
    const pending = this.pending;
    if (pending) {
      for (let i = 0; i < pending.after.length; i++) {
        const before = pending.before[i] ?? 0;
        const after = pending.after[i];
        if (after === before) continue;
        const slot = buttons.findIndex(
          (value, at) => value === after && (this.lastApplied[at] ?? 0) === before,
        );
        if (slot < 0) continue;
        const at = pending.at - this.keyAt < 100 ? this.keyAt : pending.at;
        this.inputs.push(performance.now() - at);
        this.inputAt.push(performance.now());
        this.pending = null;
        break;
      }
    }
    this.lastApplied = buttons.slice();
  }

  frame(now: number, client: Client): void {
    if (!this.visible) return;
    const game = client.state.game;
    const running =
      client.inPlay &&
      !client.frozen &&
      !client.match.roundScreenFrozen;
    if (!running || !game) {
      if (this.active) {
        this.active = false;
        this.report(now, client);
        this.bucket = [];
      }
      return;
    }
    if (!this.started || this.game !== game) {
      this.started = true;
      this.game = game;
      this.frames = [];
      this.frameAt = [];
      this.lags = [];
      this.lagAt = [];
      this.inputs = [];
      this.inputAt = [];
      this.bucket = [];
      this.history = [];
      this.lastPingAt = 0;
      this.startedAt = now;
      this.reportedAt = 0;
      this.lastFrame = now;
      this.lastAt = now;
      this.lastTick = game.tick();
    } else if (!this.active) {
      this.bucket = [];
      this.lastFrame = now;
      this.lastAt = now;
      this.lastTick = game.tick();
    }
    this.active = true;

    const gap = now - this.lastFrame;
    this.lastFrame = now;
    this.frames.push(gap);
    this.frameAt.push(now);
    this.bucket.push(gap);

    const tick = game.tick();
    const dt = now - this.lastAt;
    const ticks = tick - this.lastTick;
    this.lastAt = now;
    this.lastTick = tick;
    const lag = Math.min(50, (dt * TICKS_PER_SECOND * client.speed) / 1000 - ticks);
    if (lag >= -5) {
      this.lags.push(lag);
      this.lagAt.push(now);
    }
    this.report(now, client);
  }

  private report(now: number, client: Client): void {
    if (now - this.reportedAt < SAMPLE_MS) return;
    this.reportedAt = now;
    trim(this.frames, this.frameAt, now - FRAME_WINDOW_MS);
    trim(this.lags, this.lagAt, now - LAG_WINDOW_MS);
    trim(this.inputs, this.inputAt, now - INPUT_WINDOW_MS);
    while (this.history.length > 0 && this.history[0].at < now - WINDOW_MS) this.history.shift();

    const rtt = client.net?.gameLatency() ?? null;
    const ping = rtt !== null && rtt.age !== null && rtt.age <= 2000 ? rtt : null;
    if (rtt !== null && rtt.age !== null) this.lastPingAt = now - rtt.age;
    const base = this.lastPingAt > 0 ? this.lastPingAt : this.startedAt;
    const stall = (client.net?.measuresPings() ?? false) && base > 0 ? now - base : 0;
    const frameMax = this.bucket.length ? max(this.bucket) : null;
    this.bucket = [];
    this.history.push({
      at: now,
      p50: ping?.p50 ?? null,
      p95: ping?.p95 ?? null,
      last: ping?.last ?? null,
      frameMax,
    });
    if (this.history.length > HISTORY) this.history.shift();

    const mean = this.frames.length
      ? this.frames.reduce((sum, value) => sum + value, 0) / this.frames.length
      : 0;
    const fps = mean > 0 ? 1000 / mean : 0;
    const over = (values: number[], n: number): number => values.filter((v) => v > n).length;
    const spikes = this.history.filter(isSpike).length;
    let lastSpike: number | null = null;
    for (let i = this.history.length - 1; i >= 0; i--) {
      if (isSpike(this.history[i])) {
        lastSpike = now - this.history[i].at;
        break;
      }
    }

    const report = {
      room: client.net?.room ?? '',
      origin: location.origin,
      rtt,
      frames: {
        p50: pct(this.frames, 0.5),
        p95: pct(this.frames, 0.95),
        p99: pct(this.frames, 0.99),
        p997: pct(this.frames, 0.997),
        max: max(this.frames),
        fps,
        over25: over(this.frames, 25),
        over50: over(this.frames, 50),
        over100: over(this.frames, 100),
      },
      tick: {
        p50: pct(this.lags, 0.5),
        p95: pct(this.lags, 0.95),
        p99: pct(this.lags, 0.99),
        p997: pct(this.lags, 0.997),
        max: max(this.lags),
        over2: over(this.lags, 2),
        over5: over(this.lags, 5),
      },
      input: {
        p50: pct(this.inputs, 0.5),
        p95: pct(this.inputs, 0.95),
        p99: pct(this.inputs, 0.99),
        p997: pct(this.inputs, 0.997),
        max: max(this.inputs),
        n: this.inputs.length,
      },
      spikes,
      lastSpike,
      stall,
    };
    (window as any).__measure = report;

    const ms = (v: number | null | undefined): string =>
      v === null || v === undefined ? '-' : `${Math.round(v)}`;
    const ticks = (v: number | null): string => (v === null ? '-' : v.toFixed(1));
    this.box.textContent = this.started
      ? [
          `MEASURE ${report.room} ${report.origin}`,
          `rtt     p50 ${ms(rtt?.p50)}  p95 ${ms(rtt?.p95)}  p99 ${ms(rtt?.p99)}  last ${ms(rtt?.last)} ms  (${rtt?.samples ?? 0})  spikes ${spikes}${lastSpike === null ? '' : ` (${(lastSpike / 1000).toFixed(0)}s ago)`}${stall > 2000 ? `  NO PING ${(stall / 1000).toFixed(0)}s` : ''}`,
          `frames  p50 ${ms(report.frames.p50)}  p95 ${ms(report.frames.p95)}  p99 ${ms(report.frames.p99)}  p997 ${ms(report.frames.p997)}  p100 ${ms(report.frames.max)} ms  ${Math.round(fps)} fps  gaps >25 ${report.frames.over25}  >50 ${report.frames.over50}  >100 ${report.frames.over100}`,
          `tick    p50 ${ticks(report.tick.p50)}  p95 ${ticks(report.tick.p95)}  p99 ${ticks(report.tick.p99)}  p997 ${ticks(report.tick.p997)}  p100 ${ticks(report.tick.max)} ticks/frame  >2 ${report.tick.over2}  >5 ${report.tick.over5}`,
          `input   p50 ${ms(report.input.p50)}  p95 ${ms(report.input.p95)}  p99 ${ms(report.input.p99)}  p997 ${ms(report.input.p997)}  p100 ${ms(report.input.max)} ms  (${report.input.n})`,
        ].join('\n')
      : 'MEASURE\nwaiting for a match';
    this.draw(now);
  }

  private draw(now: number): void {
    const g = this.graph;
    g.imageSmoothingEnabled = false;
    g.fillStyle = '#000';
    g.fillRect(0, 0, GRAPH_W, GRAPH_H);
    let top = 20;
    let gapMax = 50;
    for (const sample of this.history) {
      top = Math.max(top, sample.p95 ?? 0, sample.last ?? 0);
      gapMax = Math.max(gapMax, sample.frameMax ?? 0);
    }
    top = Math.ceil(top / 10) * 10;
    gapMax = Math.ceil(gapMax / 50) * 50;

    g.font = '10px monospace';
    g.textBaseline = 'alphabetic';
    g.strokeStyle = '#063';
    g.fillStyle = '#0a3';
    g.lineWidth = 1;
    for (const part of [0, 0.5, 1]) {
      const y = Math.round(RTT_TOP + RTT_H * (1 - part)) + 0.5;
      g.beginPath();
      g.moveTo(PLOT_L, y);
      g.lineTo(PLOT_R, y);
      g.stroke();
      g.fillText(`${Math.round(top * part)}`, 2, y + 3);
    }
    g.fillText('RTT ms', 2, 10);

    const span = PLOT_R - PLOT_L;
    const x = (at: number): number => PLOT_R - ((now - at) / WINDOW_MS) * span;
    const y = (ms: number): number => RTT_TOP + RTT_H * (1 - Math.min(1, ms / top));
    const line = (pick: (sample: Sample) => number | null, color: string): void => {
      g.strokeStyle = color;
      g.beginPath();
      let pen = false;
      let previous = -Infinity;
      for (const sample of this.history) {
        const value = pick(sample);
        const px = x(sample.at);
        if (value === null || px < PLOT_L || sample.at - previous > 2 * SAMPLE_MS) pen = false;
        previous = sample.at;
        if (value === null || px < PLOT_L) continue;
        if (pen) g.lineTo(px, y(value));
        else g.moveTo(px, y(value));
        pen = true;
      }
      g.stroke();
    };
    line((sample) => sample.p95, '#a33');
    line((sample) => sample.p50, '#063');
    line((sample) => sample.last, '#3f3');
    g.fillStyle = '#f55';
    for (const sample of this.history) {
      if (sample.last !== null && isSpike(sample)) {
        g.fillRect(Math.round(x(sample.at)) - 1, Math.round(y(sample.last)) - 1, 3, 3);
      }
    }

    g.strokeStyle = '#063';
    g.beginPath();
    g.moveTo(PLOT_L, GAP_TOP - 2.5);
    g.lineTo(PLOT_R, GAP_TOP - 2.5);
    g.stroke();
    const bar = Math.max(1, Math.round((SAMPLE_MS / WINDOW_MS) * span));
    for (const sample of this.history) {
      const value = sample.frameMax;
      const px = x(sample.at);
      if (value === null || px < PLOT_L) continue;
      const height = Math.max(1, Math.round(Math.min(1, value / gapMax) * GAP_H));
      g.fillStyle = value > 50 ? '#f55' : value > 25 ? '#fa0' : '#063';
      g.fillRect(Math.round(px), GAP_TOP + GAP_H - height, bar, height);
    }
    g.fillStyle = '#0a3';
    g.fillText('frame ms', 2, GAP_TOP + 8);
    g.fillText(`${gapMax}`, 2, GAP_TOP + GAP_H);
    g.fillText('0', 2, GAP_TOP + 4);
    g.strokeStyle = '#222';
    g.strokeRect(0.5, 0.5, GRAPH_W - 1, GRAPH_H - 1);
  }
}

function isSpike(sample: Sample): boolean {
  return (
    sample.last !== null &&
    sample.p50 !== null &&
    sample.last > sample.p50 + Math.max(50, sample.p50 / 2)
  );
}

function trim(values: number[], at: number[], before: number): void {
  let drop = 0;
  while (drop < at.length && at[drop] < before) drop++;
  if (drop > 0) {
    values.splice(0, drop);
    at.splice(0, drop);
  }
}

function pct(values: number[], q: number): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
}

function max(values: number[]): number | null {
  return values.length ? Math.max(...values) : null;
}
