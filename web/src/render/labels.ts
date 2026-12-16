import type { BotPlan } from '../proto/tunneler';
import type { RGB } from '../palette';
import { eachGlyph, GLYPH_H, textWidth } from './art';

export interface LatencyLabel {
  text: string;
  detail?: string;
  lost: boolean;
}

interface Box {
  left: number;
  top: number;
  width: number;
  height: number;
}

function widest(ctx: CanvasRenderingContext2D, lines: string[]): number {
  let width = 0;
  for (const line of lines) width = Math.max(width, ctx.measureText(line).width);
  return width;
}

export function drawLatencyLabel(ctx: CanvasRenderingContext2D, label: LatencyLabel, box: Box, cell: number, pad: number): void {
  const tw = textWidth(label.text) * cell;
  const detail = label.detail;
  const dw = detail === undefined ? 0 : textWidth(detail) * cell;
  const line = GLYPH_H * cell;
  const detailH = detail === undefined ? 0 : line + cell;
  const width = Math.max(tw, dw);
  const height = line + detailH;
  if (width + pad * 2 > box.width || height + pad * 2 > box.height) return;
  const x = Math.round(box.left + box.width - pad - width);
  const y = Math.round(box.top + pad);
  ctx.fillStyle = 'rgba(0,0,0,0.75)';
  ctx.fillRect(x - cell, y - cell, width + 2 * cell, height + 2 * cell);
  if (detail !== undefined) {
    ctx.fillStyle = '#0aa';
    eachGlyph(detail, cell, (gx, gy, gw, gh) => ctx.fillRect(x + width - dw + gx, y + detailH + gy, gw, gh));
  }
  ctx.fillStyle = label.lost ? '#f00' : '#0ff';
  eachGlyph(label.text, cell, (gx, gy, gw, gh) => ctx.fillRect(x + width - tw + gx, y + gy, gw, gh));
}

/// The plan text in a bot's own pane, top-left, in its tank colour.
export function drawBotLabel(ctx: CanvasRenderingContext2D, plan: BotPlan, box: Box, color: RGB, dpr: number): void {
  const lines = plan.text;
  if (lines.length === 0) return;
  const base = Math.max(10, Math.round(10 * dpr));
  const pad = Math.max(2, Math.round(3 * dpr));
  const maxWidth = box.width - 2 * pad;
  const maxHeight = box.height - 2 * pad;
  if (maxWidth <= 0 || maxHeight <= 0) return;
  ctx.font = `${base}px monospace`;
  const scale = Math.min(1, maxWidth / widest(ctx, lines), maxHeight / (base * 1.2 * lines.length));
  const size = Math.max(4, base * scale);
  const lineHeight = size * 1.2;
  ctx.font = `${size}px monospace`;
  ctx.textBaseline = 'top';
  ctx.textAlign = 'left';
  const x = Math.round(box.left + pad);
  const y = Math.round(box.top + pad);
  const width = Math.min(maxWidth, widest(ctx, lines));
  ctx.save();
  ctx.beginPath();
  ctx.rect(box.left, box.top, box.width, box.height);
  ctx.clip();
  ctx.fillStyle = 'rgba(0,0,0,0.75)';
  ctx.fillRect(x - pad / 2, y - pad / 2, width + pad, lineHeight * lines.length + pad);
  ctx.fillStyle = `rgb(${color[0]},${color[1]},${color[2]})`;
  for (let i = 0; i < lines.length; i++) {
    ctx.fillText(lines[i], x, y + i * lineHeight);
  }
  ctx.restore();
}
