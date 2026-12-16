import { clamp } from '../../math';
import { BLACK, BULLET, PANEL, TRAIL, type RGB } from '../../palette';
import { INPUT_GLYPHS, METERS, cracksForSize, meterFraction, pack, type GameView } from '../../render/art';
import { Renderer } from '../../render/renderer';
import type { Layout, Viewport } from '../../layout';
import { TANK_STRIDE } from '../../wire';

export interface DetailView {
  tanks: number[];
  viewW: number;
  viewH: number;
  tilePx: number;
  meterPx: number;
  inputPx: number;
  gapPx: number;
  camera?: { x: number; y: number };
}

function detailLayout(view: DetailView, worldW: number, worldH: number): Layout {
  const viewW = Math.min(view.viewW, worldW);
  const viewH = Math.min(view.viewH, worldH);
  const step = viewW + view.gapPx / view.tilePx;
  const h = viewH + (view.meterPx + view.inputPx) / view.tilePx;
  const viewports = view.tanks.map(
    (tank, i): Viewport => ({
      x: i * step,
      y: 0,
      w: viewW,
      h,
      viewW,
      viewH,
      ox: 0,
      oy: 0,
      pixel: 1,
      gap: 0,
      tank,
      rotate: 0,
    }),
  );
  return { viewports, compact: true, w: viewports.length * step - view.gapPx / view.tilePx, h, q: 1 };
}

export class DetailRenderer extends Renderer {
  constructor(
    frame: HTMLElement,
    footprints: Int32Array[],
    private view: DetailView,
  ) {
    super(frame, footprints);
  }

  protected layoutFor(_replay: boolean, _tanks: number[], _local: boolean[], worldW: number, worldH: number): Layout {
    return detailLayout(this.view, worldW, worldH);
  }

  protected scaleOf(): number {
    this.whole = true;
    return this.view.tilePx;
  }

  protected detail(): number {
    return this.view.tilePx;
  }

  protected focus(vp: Viewport, tanks: Int32Array): { x: number; y: number } {
    return this.view.camera ?? super.focus(vp, tanks);
  }

  protected drawCracks(vp: Viewport, alpha: number): void {
    for (const [x, y, tone] of cracksForSize(vp.tank, vp.viewW, vp.viewH)) {
      const color = tone % 3 === 0 ? TRAIL : BULLET;
      const k = this.k;
      this.fill(this.ox + x * k, this.oy + y * k, this.ox + (x + 1) * k, this.oy + (y + 1) * k, pack(color), alpha);
    }
  }

  protected drawCompactMeters(game: GameView, tanks: Int32Array, vp: Viewport): void {
    const k = this.k;
    const width = vp.viewW * k;
    const top = vp.viewH * k;
    const { meterPx, inputPx } = this.view;
    if (meterPx > 0) {
      const barH = 6;
      const gap = 2;
      const x = 10;
      const barW = width - x - 2;
      const base = vp.tank * TANK_STRIDE;
      for (let m = 0; m < METERS.length; m++) {
        const y = top + 2 + m * (barH + gap);
        this.drawGlyphPx(2, y, METERS[m].glyph, METERS[m].color, 1);
        this.fill(x, y, x + barW, y + barH, pack(BLACK));
        this.fill(x, y, x + Math.round(barW * clamp(meterFraction(tanks, base, m, game.energy_max(), game.shield_max()), 0, 1)), y + barH, pack(METERS[m].color));
      }
    }
    if (inputPx === 0) return;
    const buttons = game.inputs()[vp.tank] ?? 0;
    const scale = 3;
    const step = 5 * scale + 2;
    let gx = Math.round((width - (INPUT_GLYPHS.length * step - 2)) / 2);
    const gy = top + meterPx + 3;
    for (const input of INPUT_GLYPHS) {
      this.drawGlyphPx(gx, gy, input.rows, this.inputColor(input.bit, buttons, PANEL), scale);
      gx += step;
    }
  }

  private drawGlyphPx(lx: number, ly: number, rows: string[], color: RGB, scale: number): void {
    const v = pack(color);
    for (let r = 0; r < rows.length; r++) {
      for (let c = 0; c < rows[r].length; c++) {
        if (rows[r][c] === '#') this.fill(lx + c * scale, ly + r * scale, lx + (c + 1) * scale, ly + (r + 1) * scale, v);
      }
    }
  }
}
