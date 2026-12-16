import { FACE } from '../layout';
import { BTN_DOWN, BTN_FIRE, BTN_LEFT, BTN_RIGHT, BTN_UP } from '../wire';

const MOVEMENT = BTN_UP | BTN_DOWN | BTN_LEFT | BTN_RIGHT;
const DEADZONE = 0.3;

/// The eight directions a full deflection picks, clockwise from east, matching
/// the screen's y-down coordinates for `Math.atan2`.
const OCTANTS = [
  BTN_RIGHT,
  BTN_RIGHT | BTN_DOWN,
  BTN_DOWN,
  BTN_LEFT | BTN_DOWN,
  BTN_LEFT,
  BTN_LEFT | BTN_UP,
  BTN_UP,
  BTN_RIGHT | BTN_UP,
];

/// A screen edge a seat can hug.
type Edge = 'top' | 'bottom' | 'left' | 'right';

/// Where a seat puts a player's controls: against one screen edge so the whole
/// control fits and the thumb has room to push, turned by `rot` so its owner
/// reads it upright. P0 is the near/south player.
///
/// - `row`: both controls in one row, centred `along` the edge as a fraction of
///   the window, or in one column when `column` is set.
/// - `spread`: both in one row, stretched from end to end of the edge.
/// - `split`: one control per letterbox bar the canvas leaves, the stick in the
///   `stickBar` one, both hugging `against` along the bars.
type Seat =
  | { row: { against: Edge; along: number; rot: number; column?: boolean } }
  | { spread: { against: Edge; rot: number } }
  | { split: { against: Edge; rot: number; stickBar: Edge } };

/// One seat per face-to-face mode and screen shape. A screen held upright leaves
/// bars above and below the canvas, one on its side leaves bars either side of
/// it, and the seats are picked to sit in whichever bars their mode leaves.
const SEATS: Record<number, Partial<Record<'portrait' | 'landscape', Seat[]>>> = {
  [FACE.stacked]: {
    portrait: [
      { row: { against: 'bottom', along: 0.5, rot: 0 } },
      { row: { against: 'top', along: 0.5, rot: 180 } },
    ],
    landscape: [
      { split: { against: 'bottom', stickBar: 'left', rot: 0 } },
      { split: { against: 'top', stickBar: 'right', rot: 180 } },
    ],
  },
  [FACE.sides]: {
    portrait: [
      { spread: { against: 'bottom', rot: 0 } },
      { spread: { against: 'top', rot: 180 } },
    ],
    landscape: [
      { row: { against: 'bottom', along: 0.25, rot: 0 } },
      { row: { against: 'top', along: 0.75, rot: 180 } },
    ],
  },
  [FACE.ends]: {
    portrait: [
      { split: { against: 'left', stickBar: 'top', rot: 90 } },
      { split: { against: 'right', stickBar: 'bottom', rot: 270 } },
    ],
    landscape: [
      { row: { against: 'left', along: 0.5, rot: 90 } },
      { row: { against: 'right', along: 0.5, rot: 270 } },
    ],
  },
  [FACE.together]: {
    portrait: [
      { row: { against: 'bottom', along: 0.25, rot: 0 } },
      { row: { against: 'bottom', along: 0.75, rot: 0 } },
    ],
    landscape: [
      { row: { against: 'left', along: 0.5, rot: 0, column: true } },
      { row: { against: 'right', along: 0.5, rot: 0, column: true } },
    ],
  },
};

/// Snap a stick deflection to one of eight directions. `dx`/`dy` are in the
/// player's own frame (y grows downward); returns those buttons, or 0 inside the
/// dead zone.
function stickButtons(dx: number, dy: number, radius: number): number {
  if (Math.hypot(dx, dy) < radius * DEADZONE) return 0;
  const octant = Math.round(Math.atan2(dy, dx) / (Math.PI / 4));
  return OCTANTS[((octant % 8) + 8) % 8];
}

/// One player's controls. A seat either moves the pair as a unit or places the
/// two halves separately, so keeping the parts apart is what allows the split.
interface Pair {
  cluster: HTMLElement;
  stick: HTMLElement;
  fire: HTMLElement;
}

/// The box the controls work in: the window as the client measures it (already
/// transposed when the page is turned to force an orientation), the centred
/// canvas inside it, and how far the page itself is turned.
interface Frame {
  w: number;
  h: number;
  canvasW: number;
  canvasH: number;
  turn: number;
}

/// One on-screen cluster (8-way stick + fire button) per local player. A lone
/// player spans the bottom, stick and fire at opposite edges. With more
/// players, a wide window puts one cluster per edge, two to a row, and a tall
/// window stacks the fire under the stick in the bottom corners instead. A
/// face-to-face mode seats each player at their own edge, turned to match their
/// rotated view.
export class TouchControls {
  private pressed: number[] = [];
  private resets: Array<() => void> = [];
  private pairs: Pair[] = [];
  private rotations: number[] = [];
  private face = FACE.none;
  private version = 0;
  private frame: Frame = {
    w: window.innerWidth,
    h: window.innerHeight,
    canvasW: 0,
    canvasH: 0,
    turn: 0,
  };

  constructor(private root: HTMLElement) {}

  setPlayers(count: number): void {
    if (count === this.pairs.length) {
      this.clear();
      return;
    }
    this.pressed = new Array(count).fill(0);
    this.resets = [];
    this.pairs = Array.from({ length: count }, (_, p) => this.cluster(p));
    this.root.replaceChildren(...this.pairs.map((pair) => pair.cluster));
    this.relayout();
  }

  setFace(face: number): void {
    if (face === this.face) return;
    this.face = face;
    this.relayout();
  }

  measure(frame: Frame): void {
    const old = this.frame;
    const same =
      frame.w === old.w &&
      frame.h === old.h &&
      frame.canvasW === old.canvasW &&
      frame.canvasH === old.canvasH &&
      frame.turn === old.turn;
    if (same) return;
    this.frame = frame;
    this.relayout();
  }

  setVisible(on: boolean): void {
    if (on === !this.root.hidden) return;
    this.root.hidden = !on;
    if (!on) this.clear();
  }

  buttons(player: number): number {
    return this.pressed[player] ?? 0;
  }

  get layoutVersion(): number {
    return this.version;
  }

  bounds(): DOMRect[] {
    return this.pairs.flatMap((pair) => [
      pair.stick.getBoundingClientRect(),
      pair.fire.getBoundingClientRect(),
    ]);
  }

  clear(): void {
    this.pressed.fill(0);
    for (const reset of this.resets) reset();
  }

  private relayout(): void {
    const frame = this.frame;
    const portrait = frame.w < frame.h;
    // A seat hugs a screen edge, so a control is never half off the screen.
    const seats =
      this.pairs.length === 2 ? SEATS[this.face]?.[portrait ? 'portrait' : 'landscape'] : undefined;
    this.rotations = this.pairs.map((pair, player) => {
      for (const control of [pair.cluster, pair.stick, pair.fire]) control.removeAttribute('style');
      pair.cluster.className = 'touch-cluster';
      if (seats) return this.seat(pair, seats[player]);
      if (this.pairs.length === 1) {
        pair.cluster.className = 'touch-cluster span';
        return 0;
      }
      const stride = portrait ? '4.6 * var(--btn) + 30px' : '2.8 * var(--btn) + 16px';
      pair.cluster.className = `touch-cluster${portrait ? ' column' : ''} ${player % 2 ? 'right' : 'left'}`;
      pair.cluster.style.bottom = `calc(10px + ${Math.floor(player / 2)} * (${stride}) + var(--safe-bottom))`;
      return 0;
    });
    this.version++;
  }

  private seat(pair: Pair, seat: Seat): number {
    if ('row' in seat) {
      const { against, along, rot, column } = seat.row;
      const side = against === 'top' || against === 'bottom' ? 'left' : 'top';
      pair.cluster.className = `touch-cluster seat${column ? ' column' : ''}`;
      this.hug(pair.cluster, against);
      pair.cluster.style[side] = `${along * 100}%`;
      this.spin(pair.cluster, rot, side === 'left' ? 'x' : 'y');
      return rot;
    }
    if ('spread' in seat) {
      const { against, rot } = seat.spread;
      pair.cluster.className = 'touch-cluster span';
      this.hug(pair.cluster, against);
      pair.cluster.style.transform = `rotate(${rot}deg)`;
      return rot;
    }
    const { against, rot, stickBar } = seat.split;
    const bars = stickBar === 'left' || stickBar === 'right';
    const size = bars ? this.frame.w : this.frame.h;
    const game = bars ? this.frame.canvasW : this.frame.canvasH;
    const bar = (size - game) / 4;
    const stickAt = stickBar === 'left' || stickBar === 'top' ? bar : size - bar;
    pair.cluster.className = 'touch-cluster split';
    for (const [control, at] of [[pair.stick, stickAt], [pair.fire, size - stickAt]] as const) {
      this.hug(control, against);
      control.style[bars ? 'left' : 'top'] = `${at}px`;
      this.spin(control, rot, bars ? 'x' : 'y');
    }
    return rot;
  }

  /// Anchor a control to one screen edge, keeping the safe area clear of it.
  private hug(el: HTMLElement, against: Edge): void {
    const vertical = against === 'top' || against === 'bottom';
    for (const edge of vertical ? (['top', 'bottom'] as const) : (['left', 'right'] as const)) {
      el.style[edge] = edge === against ? `calc(10px + var(--safe-${edge}))` : 'auto';
    }
  }

  /// Turn a control, centring it across one axis on the point it is anchored to.
  private spin(el: HTMLElement, rot: number, axis: 'x' | 'y'): void {
    el.style.transform = `translate(${axis === 'x' ? '-50%, 0' : '0, -50%'}) rotate(${rot}deg)`;
  }

  private cluster(player: number): Pair {
    const cluster = document.createElement('div');
    cluster.className = 'touch-cluster';

    const stick = document.createElement('div');
    stick.className = 'stick';
    const ticks = document.createElement('div');
    ticks.className = 'stick-ticks';
    for (let i = 0; i < 8; i++) {
      const tick = document.createElement('i');
      if (i % 2 === 0) tick.className = 'cardinal';
      tick.style.transform = `rotate(${i * 45}deg) translateY(calc(var(--btn) * -1.12))`;
      ticks.append(tick);
    }
    const knob = document.createElement('div');
    knob.className = 'stick-knob';
    stick.append(ticks, knob);
    this.joystick(stick, knob, player);

    const fire = document.createElement('div');
    fire.className = 'touch-fire';
    fire.textContent = 'FIRE';
    this.button(fire, player, BTN_FIRE);

    cluster.append(stick, fire);
    return { cluster, stick, fire };
  }

  private joystick(stick: HTMLElement, knob: HTMLElement, player: number): void {
    const track = (e: PointerEvent): void => {
      const rect = stick.getBoundingClientRect();
      const radius = rect.width / 2;
      const [dx, dy] = this.toLocal(player, e.clientX - (rect.left + radius), e.clientY - (rect.top + radius));
      const travel = radius - knob.offsetWidth / 2;
      const length = Math.hypot(dx, dy);
      const scale = length > travel && length > 0 ? travel / length : 1;
      knob.style.transform = `translate(${dx * scale}px, ${dy * scale}px)`;
      this.pressed[player] = (this.pressed[player] & ~MOVEMENT) | stickButtons(dx, dy, radius);
    };
    stick.addEventListener('pointermove', (e) => {
      if (stick.hasPointerCapture(e.pointerId)) track(e);
    });
    this.hold(stick, track, () => {
      knob.style.transform = 'translate(0, 0)';
      this.pressed[player] &= ~MOVEMENT;
    });
  }

  /// Turn a screen-space offset into the player's own frame, undoing the turn of
  /// the page and of the cluster so a push toward the player reads as "up".
  private toLocal(player: number, dx: number, dy: number): [number, number] {
    const turn = (-((this.rotations[player] ?? 0) + this.frame.turn) * Math.PI) / 180;
    const cos = Math.cos(turn);
    const sin = Math.sin(turn);
    return [dx * cos - dy * sin, dx * sin + dy * cos];
  }

  private button(el: HTMLElement, player: number, bit: number): void {
    this.hold(
      el,
      () => {
        this.pressed[player] |= bit;
      },
      () => {
        this.pressed[player] &= ~bit;
      },
    );
  }

  private hold(el: HTMLElement, add: (e: PointerEvent) => void, remove: () => void): void {
    el.addEventListener('pointerdown', (e) => {
      e.preventDefault();
      el.classList.add('held');
      add(e);
      el.setPointerCapture(e.pointerId);
    });
    const release = (): void => {
      el.classList.remove('held');
      remove();
    };
    el.addEventListener('pointerup', release);
    el.addEventListener('pointercancel', release);
    this.resets.push(release);
  }
}
