import { BLACK, BULLET, TRAIL } from '../palette';
import { DEATH_LIVES, SIM } from '../wire';

/// Taps on the title logo before it blows up.
const TAPS = 7;
/// Death-explosion constants (`FUN_1000_111c`, `FUN_1000_1f9c`): fragments
/// advance once per 18 Hz DOS frame, positions in 1/32 px subpixels, velocity
/// `Random(32) - Random(32)` per axis, and four lives.
const {
  dosFramesPerSecond: DOS_FPS,
  subpixel: SUBPIXEL,
  impactFragments: IMPACT_FRAGMENTS,
  impactLife: IMPACT_LIFE,
  bulletPxPerDosFrame: BULLET_STEP,
  maxShots: MAX_SHOTS,
} = SIM;
const LIVES = DEATH_LIVES;

interface Particle {
  /// Screen position, px.
  x: number;
  y: number;
  /// Motion since spawn, in 1/32 px subpixels.
  mx: number;
  my: number;
  vx: number;
  vy: number;
  age: number;
  life: number;
  size: number;
  color: string;
  /// Impact fragments punch a hole in the logo as they move; shards do not.
  carve: boolean;
}

interface Bullet {
  x: number;
  y: number;
  /// Aim point (a lit pixel of the logo) and unit direction, px per DOS frame.
  tx: number;
  ty: number;
  ux: number;
  uy: number;
  step: number;
  killer: boolean;
}

/// Subpixel (1/32 px) to pixel, rounding half away from zero.
function subpixel(v: number): number {
  return v >= 0 ? Math.floor((v + SUBPIXEL / 2) / SUBPIXEL) : -Math.floor((-v + SUBPIXEL / 2) / SUBPIXEL);
}

function randomVelocity(): number {
  return Math.floor(Math.random() * SUBPIXEL) - Math.floor(Math.random() * SUBPIXEL);
}

/// Render the logo with its own font, colour and shadow, then sample it into
/// one pixel per `cell`, so the shards at rest read as the text. Sizes come from
/// the caller's layout box, not the (possibly rotated) on-screen rect.
function sample(logo: HTMLElement, cell: number, w: number, h: number): { x: number; y: number; color: string }[] {
  const canvas = document.createElement('canvas');
  canvas.width = w;
  canvas.height = h;
  const ctx = canvas.getContext('2d')!;
  const style = getComputedStyle(logo);
  ctx.font = `${style.fontWeight} ${style.fontSize} ${style.fontFamily}`;
  (ctx as unknown as { letterSpacing: string }).letterSpacing = style.letterSpacing;
  ctx.textBaseline = 'middle';
  ctx.fillStyle = style.color;
  const shadow = style.textShadow.match(/(rgba?\([^)]*\))\s+(-?[\d.]+)px\s+(-?[\d.]+)px/);
  if (shadow) {
    ctx.shadowColor = shadow[1];
    ctx.shadowOffsetX = Number(shadow[2]);
    ctx.shadowOffsetY = Number(shadow[3]);
  }
  ctx.fillText(logo.textContent ?? '', 0, h / 2);
  const data = ctx.getImageData(0, 0, w, h).data;

  const pixels: { x: number; y: number; color: string }[] = [];
  for (let gy = 0; gy < h; gy += cell) {
    for (let gx = 0; gx < w; gx += cell) {
      let r = 0;
      let g = 0;
      let b = 0;
      let n = 0;
      for (let y = gy; y < Math.min(h, gy + cell); y++) {
        for (let x = gx; x < Math.min(w, gx + cell); x++) {
          const i = (y * w + x) * 4;
          if (data[i + 3] > 32) {
            r += data[i];
            g += data[i + 1];
            b += data[i + 2];
            n++;
          }
        }
      }
      if (n > 0) {
        pixels.push({ x: gx, y: gy, color: `rgb(${Math.round(r / n)},${Math.round(g / n)},${Math.round(b / n)})` });
      }
    }
  }
  return pixels;
}

function advance(particles: Particle[]): void {
  for (let i = 0; i < particles.length; i++) {
    const p = particles[i];
    if (p.age >= p.life) {
      particles.splice(i--, 1);
      continue;
    }
    p.age += 1;
    p.mx += p.vx;
    p.my += p.vy;
  }
}

/// The overlay that owns one volley: bullets in flight, impact puffs, and the
/// final death-explosion shatter. `onDone()` fires when it empties.
function createBlast(logo: HTMLElement, pixelSize: () => number, onDone: () => void) {
  // Layout box relative to the overlay the logo sits in, so the effect rotates
  // and scales with that overlay (the on-screen rect would not).
  const host = logo.parentElement ?? document.body;
  const left = logo.offsetLeft;
  const top = logo.offsetTop;
  const width = Math.max(1, logo.offsetWidth);
  const height = Math.max(1, logo.offsetHeight);
  // Shards are half a game pixel so the text breaks into enough pieces; shots
  // and impacts stay a whole game pixel, the DOS size.
  const pixel = Math.max(2, Math.round(pixelSize()));
  const cell = Math.max(2, Math.round(pixel / 2));
  const pixels = sample(logo, cell, width, height);

  const canvas = document.createElement('canvas');
  canvas.className = 'logo-blast';
  canvas.width = Math.max(1, host.clientWidth);
  canvas.height = Math.max(1, host.clientHeight);
  host.append(canvas);
  const ctx = canvas.getContext('2d')!;

  const bullets: Bullet[] = [];
  const particles: Particle[] = [];
  /// Holes (keyed by grid cell) chewed into the logo, in px.
  const holes = new Set<string>();
  let exploded = false;

  function position(p: Particle): [number, number] {
    return [p.x + subpixel(p.mx) * pixel, p.y + subpixel(p.my) * pixel];
  }

  function carve(x: number, y: number): void {
    holes.add(`${Math.round(x / pixel)},${Math.round(y / pixel)}`);
  }

  function aim() {
    const target = pixels.length > 0 ? pixels[Math.floor(Math.random() * pixels.length)] : null;
    return {
      x: target ? left + target.x + cell / 2 : left + width / 2,
      y: target ? top + target.y + cell / 2 : top + height / 2,
    };
  }

  function burst(x: number, y: number, count: number): void {
    carve(x, y);
    for (let i = 0; i < count; i++) {
      particles.push({
        x,
        y,
        mx: 0,
        my: 0,
        vx: randomVelocity(),
        vy: randomVelocity(),
        age: 0,
        life: IMPACT_LIFE,
        size: pixel,
        color: `rgb(${BULLET.join(',')})`,
        carve: true,
      });
    }
  }

  function shatter(): void {
    exploded = true;
    logo.style.visibility = 'hidden';
    for (let i = 0; i < pixels.length; i++) {
      const p = pixels[i];
      particles.push({
        x: left + p.x,
        y: top + p.y,
        mx: 0,
        my: 0,
        vx: randomVelocity(),
        vy: randomVelocity(),
        age: 0,
        life: LIVES[i % LIVES.length],
        size: cell,
        color: p.color,
        carve: false,
      });
    }
  }

  function step(): void {
    for (let i = 0; i < bullets.length; i++) {
      const b = bullets[i];
      const dx = b.tx - b.x;
      const dy = b.ty - b.y;
      if (Math.hypot(dx, dy) > b.step) {
        b.x += b.ux * b.step;
        b.y += b.uy * b.step;
        continue;
      }
      bullets.splice(i--, 1);
      burst(b.tx, b.ty, IMPACT_FRAGMENTS);
      if (b.killer) shatter();
    }
    advance(particles);
    for (const p of particles) if (p.carve) carve(...position(p));
  }

  const stepMs = 1000 / DOS_FPS;
  let acc = 0;
  let last = 0;
  let running = false;
  let destroyed = false;
  const draw = (now: number): void => {
    if (destroyed) return;
    acc += now - last;
    last = now;
    while (acc >= stepMs) {
      acc -= stepMs;
      step();
    }
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = `rgb(${BLACK.join(',')})`;
    for (const key of holes) {
      const [hx, hy] = key.split(',');
      ctx.fillRect(Number(hx) * pixel, Number(hy) * pixel, pixel, pixel);
    }
    for (const b of bullets) {
      ctx.fillStyle = `rgb(${TRAIL.join(',')})`;
      ctx.fillRect(Math.round(b.x - b.ux * pixel), Math.round(b.y - b.uy * pixel), pixel, pixel);
      ctx.fillStyle = `rgb(${BULLET.join(',')})`;
      ctx.fillRect(Math.round(b.x), Math.round(b.y), pixel, pixel);
    }
    for (const p of particles) {
      ctx.globalAlpha = Math.max(0, 1 - p.age / p.life);
      ctx.fillStyle = p.color;
      const [x, y] = position(p);
      ctx.fillRect(x, y, p.size, p.size);
    }
    ctx.globalAlpha = 1;
    if (bullets.length > 0 || particles.length > 0) {
      requestAnimationFrame(draw);
      return;
    }
    running = false;
    if (!exploded) return;
    // The holes and shards are done: drop the overlay so the logo shows again.
    canvas.remove();
    logo.style.visibility = '';
    onDone();
  };

  function fire(killer: boolean): boolean {
    if (bullets.length >= MAX_SHOTS) return false;
    const to = aim();
    const from = { x: Math.random() * canvas.width, y: canvas.height };
    const dx = to.x - from.x;
    const dy = to.y - from.y;
    const len = Math.hypot(dx, dy) || 1;
    bullets.push({
      x: from.x,
      y: from.y,
      tx: to.x,
      ty: to.y,
      ux: dx / len,
      uy: dy / len,
      step: BULLET_STEP * pixel,
      killer,
    });
    if (running) return true;
    running = true;
    last = performance.now();
    acc = 0;
    requestAnimationFrame(draw);
    return true;
  }

  function destroy(): void {
    destroyed = true;
    canvas.remove();
    logo.style.visibility = '';
  }

  return { fire, destroy };
}

/// Tap the logo: each shot is aimed at a lit pixel of the text, chews a hole
/// there, and the seventh shot blows the logo into death-explosion fragments.
/// Taps are ignored while six shots are already in flight.
export function armLogo(logo: HTMLElement, pixelSize: () => number): void {
  let shots = 0;
  let blast: { fire(killer: boolean): boolean; destroy(): void } | null = null;
  const menu = logo.parentElement ?? logo;
  new MutationObserver(() => {
    if (!menu.hidden) return;
    blast?.destroy();
    blast = null;
    shots = 0;
  }).observe(menu, { attributes: true, attributeFilter: ['hidden'] });
  logo.addEventListener('click', (e) => {
    e.stopPropagation();
    if (shots >= TAPS) return;
    if (!blast) blast = createBlast(logo, pixelSize, () => {
      blast = null;
      shots = 0;
    });
    if (blast.fire(shots + 1 >= TAPS)) shots += 1;
  });
}
