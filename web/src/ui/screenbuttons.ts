import { FACE } from '../layout';

type ScreenPlace =
  | 'top-right'
  | 'top-left'
  | 'top-center'
  | 'top-right-column'
  | 'top-left-column'
  | 'top-center-column'
  | 'left-middle-column'
  | 'right-middle-column';

/// Places to try, best first, in each face-to-face layout. The first one that
/// clears the real touch controls wins, so a seat that grows or turns still
/// keeps its buttons free.
const SCREEN_PLACES: Record<number, Partial<Record<'portrait' | 'landscape', ScreenPlace[]>>> = {
  [FACE.stacked]: {
    portrait: ['top-left-column', 'top-right-column', 'top-center-column'],
    landscape: ['left-middle-column', 'right-middle-column', 'top-center'],
  },
  [FACE.sides]: {
    portrait: ['top-center-column', 'top-left-column', 'top-right-column'],
    landscape: ['top-left', 'top-right', 'top-center'],
  },
  [FACE.ends]: {
    portrait: ['top-center', 'top-left', 'top-right'],
    landscape: ['top-center', 'top-left', 'top-right'],
  },
  [FACE.together]: {
    portrait: ['top-center', 'top-left', 'top-right'],
    landscape: ['top-center', 'top-left', 'top-right'],
  },
};

const SCREEN_PLACE_NAMES: ScreenPlace[] = [
  'top-right',
  'top-left',
  'top-center',
  'top-right-column',
  'top-left-column',
  'top-center-column',
  'left-middle-column',
  'right-middle-column',
];

function overlapArea(a: DOMRect, b: DOMRect): number {
  const w = Math.min(a.right, b.right) - Math.max(a.left, b.left);
  const h = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
  return w > 0 && h > 0 ? w * h : 0;
}

/// Put the group where it covers the least of the touch controls. The preferred
/// places come from the face-to-face layout; the rest are a fallback order. When
/// nothing is clear, the least-covered place wins.
export function arrangeScreenButtons(
  buttons: HTMLElement,
  controls: DOMRect[],
  face: number,
  portrait: boolean,
): void {
  const preferred = SCREEN_PLACES[face]?.[portrait ? 'portrait' : 'landscape'] ?? [];
  const order = [...new Set([...preferred, ...SCREEN_PLACE_NAMES])];
  let best = order[0];
  let bestOverlap = Infinity;
  for (const place of order) {
    setScreenPlace(buttons, place);
    const box = buttons.getBoundingClientRect();
    const overlap = controls.reduce((sum, control) => sum + overlapArea(box, control), 0);
    if (overlap === 0) {
      best = place;
      break;
    }
    if (overlap < bestOverlap) {
      best = place;
      bestOverlap = overlap;
    }
  }
  setScreenPlace(buttons, best);
}

function setScreenPlace(buttons: HTMLElement, place: ScreenPlace): void {
  for (const name of SCREEN_PLACE_NAMES) {
    buttons.classList.toggle(name, name === place);
  }
}
