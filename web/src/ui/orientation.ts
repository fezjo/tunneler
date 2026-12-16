export const ORIENT = { auto: 0, portrait: 1, landscape: 2 } as const;

export const ORIENTATION_NAMES = ['auto', 'force portrait', 'force landscape'];

/// The orientation the game is shown in: a forced mode is fixed, auto follows
/// the shape of the display.
export function shownOrientation(mode: number, w: number, h: number): number {
  if (mode === ORIENT.portrait) return ORIENT.portrait;
  if (mode === ORIENT.landscape) return ORIENT.landscape;
  return w >= h ? ORIENT.landscape : ORIENT.portrait;
}

/// A forced mode turns the page only when the display has the other shape.
export function shouldTurnPage(mode: number, w: number, h: number): boolean {
  if (mode === ORIENT.portrait) return w > h;
  if (mode === ORIENT.landscape) return w < h;
  return false;
}

export function nextOrientation(mode: number): number {
  return (mode + 1) % ORIENTATION_NAMES.length;
}
