import { centeredTankSprite } from '../render/art';
import { DIRT_A, DIRT_B } from '../palette';

/// One badge sprite pixel in CSS pixels; the tank steps this far at a time.
const TILE = 3;

/// Badge margin: half the tank's painted width, so the tracks hug the badge.
const RIM = 2.5 * TILE;

/// Corner cut, two cells, so the badge corner sits between the tracks.
const CUT = 2 * TILE;

/// Half a badge sprite box (seven cells wide), used to centre it on the path.
const HALF = 3.5 * TILE;

/// Cells the tanks cross per second.
const BADGE_SPEED = 18;

/// Two tanks, one blue and one green, always opposite each other on the orbit.
const BADGE_COLORS = [0, 1];

export class BadgeOrbit {
  private style: HTMLStyleElement | null = null;
  private tanks: HTMLElement[] = [];
  private size = '';
  private nudge = { x: 0, y: 0 };

  constructor(
    public readonly wrap: HTMLElement,
    public readonly badge: HTMLElement,
    private readonly title: HTMLElement,
    private readonly footprints: Int32Array[],
  ) {}

  /// How far a pixel font's caps sit below the centre of their line box.
  private inkOffset(): number {
    const cs = getComputedStyle(this.title);
    const ctx = document.createElement('canvas').getContext('2d')!;
    ctx.font = cs.font;
    const m = ctx.measureText(this.title.textContent ?? '');
    const box = (m.fontBoundingBoxAscent ?? 0) - (m.fontBoundingBoxDescent ?? 0);
    const ink = (m.actualBoundingBoxAscent ?? 0) - (m.actualBoundingBoxDescent ?? 0);
    return (box - ink) / 2;
  }

  createTanks(): void {
    this.tanks = BADGE_COLORS.map((color) => {
      const tank = document.createElement('span');
      tank.className = 'badge-tank';
      tank.setAttribute('aria-hidden', 'true');
      for (let dir = 0; dir < 8; dir++) {
        tank.style.setProperty(`--tank-${dir}`, `url("${centeredTankSprite(color, this.footprints[dir], TILE)}")`);
      }
      this.wrap.append(tank);
      return tank;
    });
  }

  /// Snap the badge box to whole cells and its position to whole pixels.
  private badgeBox(): { left: number; top: number; width: number; height: number } | null {
    const rect = this.badge.getBoundingClientRect();
    if (rect.width < TILE || rect.height < TILE) return null;
    const snap = (size: number): number => Math.ceil((size - 0.5) / TILE) * TILE;
    const width = snap(this.badge.offsetWidth);
    const height = snap(this.badge.offsetHeight);
    if (this.badge.offsetWidth !== width || this.badge.offsetHeight !== height) {
      this.badge.style.width = `${width}px`;
      this.badge.style.height = `${height}px`;
    }
    const x = Math.round(rect.left - this.nudge.x) - (rect.left - this.nudge.x);
    const y = Math.round(rect.top - this.nudge.y) - (rect.top - this.nudge.y);
    if (x !== this.nudge.x || y !== this.nudge.y) {
      this.nudge = { x, y };
      this.wrap.style.transform = x || y ? `translate(${x}px, ${y}px)` : '';
    }
    const box = this.badge.getBoundingClientRect();
    return { left: Math.round(box.left), top: Math.round(box.top), width, height };
  }

  build(): void {
    this.wrap.style.top = `${this.inkOffset()}px`;
    const badge = this.badgeBox();
    if (!badge) return;
    const w = badge.width + 2 * RIM;
    const h = badge.height + 2 * RIM;
    const left = badge.left - RIM;
    const top = badge.top - RIM;
    const key = `${w}x${h}@${left},${top}`;
    if (w < 2 * CUT + TILE || this.size === key) return;
    this.size = key;
    const dirt = document.createElement('canvas');
    dirt.width = badge.width;
    dirt.height = badge.height;
    const dctx = dirt.getContext('2d')!;
    for (let y = 0; y < badge.height; y += TILE) {
      for (let x = 0; x < badge.width; x += TILE) {
        const c = Math.random() < 0.5 ? DIRT_A : DIRT_B;
        dctx.fillStyle = `rgb(${c[0]},${c[1]},${c[2]})`;
        dctx.fillRect(x, y, TILE, TILE);
      }
    }
    this.badge.style.backgroundImage = `url("${dirt.toDataURL()}")`;
    this.badge.style.backgroundSize = `${badge.width}px ${badge.height}px`;
    const corners: [number, number][] = [
      [CUT, 0], [w - CUT, 0], [w, CUT], [w, h - CUT],
      [w - CUT, h], [CUT, h], [0, h - CUT], [0, CUT], [CUT, 0],
    ];
    const faces = [2, 3, 4, 5, 6, 7, 0, 1];
    const steps: { x: number; y: number; face: number }[] = [];
    const push = (x: number, y: number, face: number): void => {
      const last = steps[steps.length - 1];
      if (last && last.x === x && last.y === y) return;
      steps.push({ x, y, face });
    };
    for (let i = 0; i < faces.length; i++) {
      const [x0, y0] = corners[i];
      const [x1, y1] = corners[i + 1];
      const n = i % 2 === 0 ? (i % 4 === 0 ? w - 2 * CUT : h - 2 * CUT) / TILE : CUT / TILE;
      for (let k = 0; k < n; k++) {
        push(x0 + ((x1 - x0) * k) / n, y0 + ((y1 - y0) * k) / n, faces[i]);
      }
      push(x1, y1, faces[i]);
    }
    const first = steps[0];
    const last = steps[steps.length - 1];
    if (steps.length > 1 && first.x === last.x && first.y === last.y) steps.pop();
    const period = steps.length / BADGE_SPEED;
    this.wrap.style.setProperty('--badge-period', `${period}s`);
    this.tanks.forEach((tank, i) => {
      tank.style.animationDelay = `${(-i * period) / this.tanks.length}s`;
    });
    const origin = this.wrap.getBoundingClientRect();
    const frames = steps.map(({ x, y, face }, i) => {
      const at = `${(i / steps.length) * 100}%`;
      const turn = face === steps[i - 1]?.face ? '' : ` background-image: var(--tank-${face});`;
      const px = Math.round(left + x - HALF) - origin.left;
      const py = Math.round(top + y - HALF) - origin.top;
      return `${at} { translate: ${px}px ${py}px;${turn} }`;
    });
    this.style ??= document.head.appendChild(document.createElement('style'));
    this.style.textContent = `@keyframes badge-orbit { ${frames.join(' ')} }`;
  }
}
