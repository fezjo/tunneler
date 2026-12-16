import { TICKS_PER_SECOND } from '../clock';
import {
  BULLET,
  colorHull,
  colorTrack,
  hex,
  partColor,
  RAINBOW,
  teamHull,
  teamTrack,
  TRAIL,
} from '../palette';
import { DIR_DX, DIR_DY } from '../vision';
import { drawFootprint, footprintBounds, rainbowTrack } from '../render';
import type { ReplayClip } from '../replay/replay';
import { ReplayPlayer } from '../replay/replayplayer';
import { matchState, TANK_DIR, TANK_STRIDE, TANK_TEAM } from '../wire';
import { teamSlot } from '../tanks';
import {
  champion,
  CROWN,
  crownWinner,
  cumulative,
  lastRound,
  roundWinner,
  shortValue,
  tableBlocks,
  tableModel,
  type Marker,
  type PlayerStats,
  type TableModel,
} from './roundtable';
import type { Game } from '../wasm/pkg/tunneler_wasm.js';
import { rulesOf } from '../rules';

const SPRITE_CELL = 4;
const PAD = 4;
const MARKER_H = 6;
const MARK = SPRITE_CELL / 2;
const MAX_TABLE_COLUMNS = 7;

const SVG_NS = 'http://www.w3.org/2000/svg';

/// End-screen sprites show the tank side-on, so the crown always sits on top.
function cardFacing(dir: number): number {
  return DIR_DX[dir & 7] < 0 ? 6 : 2;
}

/// A pictogram as an SVG of 1x1 pixels, crisp at any size.
function pictogram(marker: Marker): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('class', 'rs-icon');
  svg.setAttribute('aria-hidden', 'true');
  svg.setAttribute('viewBox', `0 0 ${marker.rows[0].length} ${marker.rows.length}`);
  svg.setAttribute('shape-rendering', 'crispEdges');
  marker.rows.forEach((row, r) => {
    for (let c = 0; c < row.length; c++) {
      const color = marker.colors[row[c]];
      if (!color) continue;
      const rect = document.createElementNS(SVG_NS, 'rect');
      rect.setAttribute('x', String(c));
      rect.setAttribute('y', String(r));
      rect.setAttribute('width', '1');
      rect.setAttribute('height', '1');
      rect.setAttribute('fill', hex(color));
      svg.append(rect);
    }
  });
  return svg;
}

/// The screen between rounds and the detailed end-of-match screen. Players are
/// columns and stats are rows; each cell carries the round value and the match
/// value.
export class RoundScreen {
  private roundEl: HTMLDivElement;
  private shellEl: HTMLDivElement;
  private subtitleEl: HTMLParagraphElement;
  private scrollEl: HTMLDivElement;
  private sideEl: HTMLDivElement;
  private timerEl: HTMLParagraphElement;
  private replay: ReplayPlayer;
  private players: PlayerStats[] = [];
  private mines = false;
  private tick = 0;
  private rainbows: { canvas: HTMLCanvasElement; player: PlayerStats }[] = [];
  private rainbowAt = 0;
  private rainbowTick = 0;
  private rafs = new Set<number>();
  private minX = 0;
  private minY = 0;
  private boxW = 1;
  private boxH = 1;

  constructor(
    private root: HTMLDivElement,
    private footprints: Int32Array[],
    private showNames: () => boolean,
  ) {
    this.roundEl = document.createElement('div');
    this.roundEl.className = 'rs-round';
    this.subtitleEl = document.createElement('p');
    this.subtitleEl.className = 'rs-subtitle';

    this.scrollEl = document.createElement('div');
    this.scrollEl.className = 'rs-scroll';
    this.scrollEl.addEventListener('pointerdown', (event) => event.stopPropagation());
    const main = document.createElement('div');
    main.className = 'rs-main';
    main.append(this.scrollEl);

    this.replay = new ReplayPlayer(footprints);
    this.sideEl = document.createElement('div');
    this.sideEl.className = 'rs-side';
    this.sideEl.append(this.replay.el);

    const body = document.createElement('div');
    body.className = 'rs-body';
    body.append(main, this.sideEl);

    this.timerEl = document.createElement('p');
    this.timerEl.className = 'rs-timer';

    this.shellEl = document.createElement('div');
    this.shellEl.className = 'rs-shell';
    this.shellEl.append(this.subtitleEl, body, this.timerEl);

    this.root.append(this.roundEl, this.shellEl);
    this.root.hidden = true;
    this.measure();
  }

  private measure(): void {
    let maxX = 0;
    let maxY = 0;
    for (const fp of this.footprints) {
      const b = footprintBounds(fp);
      this.minX = Math.min(this.minX, b.minX);
      this.minY = Math.min(this.minY, b.minY);
      maxX = Math.max(maxX, b.maxX);
      maxY = Math.max(maxY, b.maxY);
    }
    this.boxW = maxX - this.minX + 1;
    this.boxH = maxY - this.minY + 1;
  }

  get visible(): boolean {
    return !this.root.hidden;
  }

  hide(): void {
    this.root.hidden = true;
    this.replay.hide();
    this.rainbows = [];
    this.stopAnimations();
  }

  /// Seconds left on a held between-round screen, or null to hide the line.
  setTimer(seconds: number | null): void {
    this.timerEl.hidden = seconds === null;
    if (seconds === null) return;
    this.timerEl.textContent = `next round in ${seconds}s \u2014 tap outside or fire to skip`;
  }

  /// The short page between the summary and the next round: the rainbow round
  /// box alone.
  showPreRound(title: string): void {
    const rainbow = document.createElement('span');
    rainbow.className = 'rs-rainbow';
    rainbow.textContent = title;
    this.roundEl.replaceChildren(rainbow);
    this.subtitleEl.textContent = '';
    this.subtitleEl.hidden = true;
    this.players = [];
    this.replay.hide();
    this.rainbows = [];
    this.stopAnimations();
    this.sideEl.hidden = true;
    this.shellEl.hidden = true;
    this.root.classList.add('pre-round');
    this.setTimer(null);
    this.root.hidden = false;
  }

  show(
    game: Game,
    names: string[],
    colors: number[],
    title: string,
    subtitle = '',
    clip: ReplayClip | null = null,
  ): void {
    this.mines = rulesOf(game).mines;
    const stats = Array.from(game.stats());
    const last = Array.from(game.round_stats());
    const tanks = game.tank_data();
    const found = game.rainbow_flags();
    const tick = game.tick();
    this.tick = tick;
    const count = tanks.length / TANK_STRIDE;
    const wins = matchState(game).wins;

    const cards: PlayerStats[] = [];
    for (let i = 0; i < count; i++) {
      const team = tanks[i * TANK_STRIDE + TANK_TEAM];
      const slot = teamSlot(tanks, i);
      const chosen = colors[i];
      const rainbow = found[i] !== 0;
      const hull = chosen === undefined ? teamHull(team, slot) : colorHull(chosen);
      const track = rainbow
        ? RAINBOW[Math.floor(tick / 8 + i) % RAINBOW.length]
        : chosen === undefined
          ? teamTrack(team, slot)
          : colorTrack(chosen);
      cards.push({
        name: names[i] || `PLAYER ${i + 1}`,
        team,
        hull,
        track,
        facing: cardFacing(tanks[i * TANK_STRIDE + TANK_DIR]),
        total: cumulative(stats, i, wins[team] ?? 0),
        round: lastRound(last, i),
        crown: false,
        killer: false,
        rainbow,
      });
    }

    const crowned = crownWinner(cards);
    const killer = champion(cards, (c) => [c.total.kills, c.total.wins, c.total.hits]);
    if (crowned >= 0) cards[crowned].crown = true;
    if (killer >= 0 && cards[killer].total.kills > 0) cards[killer].killer = true;

    this.players = cards;
    this.roundEl.textContent = title;
    const sub = subtitle || roundWinner(last, tanks, names);
    this.subtitleEl.textContent = sub;
    this.subtitleEl.hidden = sub === '';
    this.setTimer(null);
    this.root.classList.remove('pre-round');
    this.shellEl.hidden = false;
    this.root.hidden = false;
    this.renderTable();
    this.sideEl.hidden = clip === null;
    if (clip) {
      this.replay.show(
        clip,
        colors,
        names[clip.focus] || `PLAYER ${clip.focus + 1}`,
        names,
        this.showNames(),
      );
      this.sideEl.hidden = this.replay.el.hidden;
    } else {
      this.replay.hide();
    }
  }

  private renderTable(): void {
    this.stopAnimations();
    this.rainbows = [];
    const model = tableModel(this.players, this.mines);
    for (let max = MAX_TABLE_COLUMNS; ; max--) {
      const frame = document.createElement('div');
      frame.className = 'rs-frame';
      for (const block of tableBlocks(model, max)) frame.append(this.tableElement(block));
      this.scrollEl.replaceChildren(frame);
      if (max === 1 || this.scrollEl.scrollWidth <= this.scrollEl.clientWidth) break;
    }
    const shown = new Set(Array.from(this.root.querySelectorAll('.rs-tank')));
    this.rainbows = this.rainbows.filter((entry) => shown.has(entry.canvas));
    if (this.rainbows.length > 0) this.startRainbow();
    const killer = this.players.find((player) => player.killer);
    const canvas = this.scrollEl.querySelector<HTMLCanvasElement>('.rs-killer');
    if (killer && canvas) this.animateFragments(canvas, killer);
  }

  private tableElement(model: TableModel): HTMLTableElement {
    const table = document.createElement('table');
    table.className = 'rs-grid';

    const edges = new Map<number, { color: string; first: boolean; last: boolean }>();
    let at = 0;
    for (const team of model.teams) {
      for (let i = 0; i < team.span; i++) {
        edges.set(at + i, { color: team.color, first: i === 0, last: i === team.span - 1 });
      }
      at += team.span;
    }

    const head = table.createTHead();
    const grouped = model.teams.some((team) => team.span > 1);
    const corner = document.createElement('th');
    corner.className = 'rs-corner';
    corner.scope = 'col';
    corner.textContent = 'STAT';
    if (grouped) {
      const teamRow = head.insertRow();
      corner.rowSpan = 2;
      teamRow.append(corner);
      for (const team of model.teams) {
        teamRow.append(this.gap('th'));
        const th = document.createElement('th');
        th.className = 'rs-team-head';
        th.scope = 'colgroup';
        th.colSpan = team.span;
        th.textContent = team.label;
        th.style.color = team.color;
        th.style.borderBottom = `1px solid ${team.color}`;
        teamRow.append(th);
      }
    }

    const colRow = head.insertRow();
    if (!grouped) colRow.append(corner);
    let i = 0;
    for (const team of model.teams) {
      colRow.append(this.gap('th'));
      for (let n = 0; n < team.span; n++, i++) {
        const col = model.columns[i];
        const th = document.createElement('th');
        th.className = col.player ? 'rs-col' : 'rs-col rs-total-head';
        th.scope = 'col';
        const edge = edges.get(i);
        if (edge) {
          if (!grouped) th.style.borderTop = `1px solid ${edge.color}`;
          if (edge.first) th.style.borderLeft = `1px solid ${edge.color}`;
          if (edge.last) th.style.borderRight = `1px solid ${edge.color}`;
        }
        if (col.player) {
          const name = document.createElement('span');
          name.className = col.player.rainbow ? 'rs-name rs-rainbow' : 'rs-name';
          name.textContent = col.label;
          if (!col.player.rainbow) name.style.color = col.color;
          th.append(this.sprite(col.player), name);
        } else {
          th.textContent = col.label;
          th.style.color = col.color;
        }
        colRow.append(th);
      }
    }

    const body = table.createTBody();
    model.rows.forEach((row, rowIndex) => {
      const last = rowIndex === model.rows.length - 1;
      const tr = body.insertRow();
      const th = document.createElement('th');
      th.className = 'rs-row-head';
      th.scope = 'row';
      th.append(pictogram(row.icon), row.label);
      tr.append(th);
      let i = 0;
      for (const team of model.teams) {
        tr.append(this.gap('td'));
        for (let n = 0; n < team.span; n++, i++) {
          const td = tr.insertCell();
          const pair = document.createElement('div');
          pair.className = 'rs-pair';
          const round = document.createElement('span');
          round.textContent = shortValue(row.values[i].round);
          const total = document.createElement('span');
          total.textContent = shortValue(row.values[i].total);
          pair.append(round, total);
          td.append(pair);
          const edge = edges.get(i);
          if (edge) {
            if (edge.first) td.style.borderLeft = `1px solid ${edge.color}`;
            if (edge.last) td.style.borderRight = `1px solid ${edge.color}`;
            if (last) td.style.borderBottom = `1px solid ${edge.color}`;
          }
          if (!model.columns[i].player) {
            td.classList.add('rs-team-cell');
            td.style.color = model.columns[i].color;
          }
        }
      }
    });
    return table;
  }

  private gap(tag: 'th' | 'td'): HTMLTableCellElement {
    const cell = document.createElement(tag);
    cell.className = 'rs-gap';
    return cell;
  }

  private sprite(player: PlayerStats): HTMLCanvasElement {
    const canvas = document.createElement('canvas');
    canvas.className = player.killer ? 'rs-tank rs-killer' : 'rs-tank';
    canvas.setAttribute('aria-hidden', 'true');
    canvas.width = (this.boxW + 2 * PAD) * SPRITE_CELL;
    canvas.height = (this.boxH + MARKER_H) * SPRITE_CELL;
    if (player.killer) {
      canvas.removeAttribute('aria-hidden');
      canvas.setAttribute('role', 'img');
      canvas.setAttribute('aria-label', 'top killer');
    }
    this.paint(canvas, player);
    if (player.rainbow) this.rainbows.push({ canvas, player });
    return canvas;
  }

  private paint(canvas: HTMLCanvasElement, player: PlayerStats, withCrown = true): void {
    const ctx = canvas.getContext('2d')!;
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const dir = player.facing & 7;
    const fp = this.footprints[dir];
    drawFootprint(
      ctx,
      fp,
      (PAD - this.minX) * SPRITE_CELL,
      (MARKER_H - this.minY) * SPRITE_CELL,
      SPRITE_CELL,
      (kind, x, y) =>
        player.rainbow && kind === 1
          ? rainbowTrack(this.tick, dir, x, y)
          : partColor(player.hull, player.track, kind),
    );
    if (player.crown && withCrown) this.paintCrown(ctx, fp);
  }

  private paintCrown(ctx: CanvasRenderingContext2D, fp: Int32Array): void {
    let x0 = this.boxW;
    let x1 = -this.boxW;
    let top = this.boxH;
    for (let i = 0; i + 2 < fp.length; i += 3) {
      if (fp[i + 2] === 1) continue;
      top = Math.min(top, fp[i + 1]);
      if (fp[i + 2] !== 0) continue;
      x0 = Math.min(x0, fp[i]);
      x1 = Math.max(x1, fp[i]);
    }
    const center = ((x0 + x1 + 2 * PAD - 2 * this.minX + 1) * SPRITE_CELL) >> 1;
    const base = (top - this.minY + MARKER_H) * SPRITE_CELL;
    const w = CROWN.rows[0].length * MARK;
    for (let r = 0; r < CROWN.rows.length; r++) {
      for (let c = 0; c < CROWN.rows[r].length; c++) {
        const color = CROWN.colors[CROWN.rows[r][c]];
        if (!color) continue;
        ctx.fillStyle = hex(color);
        ctx.fillRect(
          Math.round(center - w / 2) + c * MARK,
          base - CROWN.rows.length * MARK + r * MARK,
          MARK,
          MARK,
        );
      }
    }
  }

  /// The deadliest tank's turret keeps spitting fragments while its column is on
  /// screen.
  private animateFragments(canvas: HTMLCanvasElement, player: PlayerStats): void {
    const ctx = canvas.getContext('2d')!;
    const dir = player.facing & 7;
    const fp = this.footprints[dir];
    let mx = 0;
    let my = 0;
    let best = -1;
    for (let i = 0; i + 2 < fp.length; i += 3) {
      if (fp[i + 2] !== 2) continue;
      const d = fp[i] * fp[i] + fp[i + 1] * fp[i + 1];
      if (d > best) {
        best = d;
        mx = fp[i];
        my = fp[i + 1];
      }
    }
    const dx = DIR_DX[dir];
    const dy = DIR_DY[dir];
    const out = SPRITE_CELL;
    const ox = (mx - this.minX + PAD) * SPRITE_CELL + SPRITE_CELL / 2 + dx * out;
    const oy = (my - this.minY + MARKER_H) * SPRITE_CELL + SPRITE_CELL / 2 + dy * out;
    const pieces: { x: number; y: number; vx: number; vy: number; life: number }[] = [];
    let spawn = 0;
    let last = performance.now();
    const tick = (now: number): void => {
      const dt = Math.min(48, now - last) / 16.667;
      last = now;
      spawn += dt;
      while (spawn >= 4) {
        spawn -= 4;
        const a = (Math.random() - 0.5) * 1.1;
        const speed = 0.6 + Math.random() * 0.9;
        const cos = Math.cos(a);
        const sin = Math.sin(a);
        const along = (Math.random() - 0.5) * SPRITE_CELL;
        pieces.push({
          x: ox - dy * along,
          y: oy + dx * along,
          vx: (dx * cos - dy * sin) * speed,
          vy: (dx * sin + dy * cos) * speed,
          life: 10 + Math.random() * 16,
        });
      }
      this.paint(canvas, player, false);
      for (let i = pieces.length - 1; i >= 0; i--) {
        const p = pieces[i];
        p.x += p.vx * dt;
        p.y += p.vy * dt;
        p.life -= dt;
        if (p.life <= 0) {
          pieces.splice(i, 1);
          continue;
        }
        ctx.fillStyle = hex(p.life < 6 ? TRAIL : BULLET);
        ctx.fillRect(
          Math.round(p.x - SPRITE_CELL / 2),
          Math.round(p.y - SPRITE_CELL / 2),
          SPRITE_CELL,
          SPRITE_CELL,
        );
      }
      if (player.crown) this.paintCrown(ctx, fp);
      this.queue(tick);
    };
    this.queue(tick);
  }

  private queue(tick: (now: number) => void): void {
    const id = requestAnimationFrame((now) => {
      this.rafs.delete(id);
      tick(now);
    });
    this.rafs.add(id);
  }

  private stopAnimations(): void {
    for (const id of this.rafs) cancelAnimationFrame(id);
    this.rafs.clear();
  }

  private startRainbow(): void {
    this.rainbowAt = performance.now();
    this.rainbowTick = this.tick;
    const march = (now: number): void => {
      const next = this.rainbowTick + Math.floor(((now - this.rainbowAt) * TICKS_PER_SECOND) / 1000);
      if (next !== this.tick) {
        this.tick = next;
        for (const { canvas, player } of this.rainbows) {
          if (!player.killer) this.paint(canvas, player);
        }
      }
      this.queue(march);
    };
    this.queue(march);
  }
}
