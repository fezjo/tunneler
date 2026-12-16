import type { Viewport } from './layout';

/// The DOS 8-way unit step, indexed by facing 0=N through 7=NW.
export const DIR_DX = [0, 1, 1, 1, 0, -1, -1, -1];
export const DIR_DY = [-1, -1, 0, 1, 1, 1, 0, -1];

/// One byte per window tile, written into `mask` when given: 1 where the flashlight cone from `(tankX, tankY)`
/// facing `dir`, `fov` degrees wide, reaches. A tile is in the cone when its
/// direction is within half the cone of the facing, `dot >= cos(half)·|d|·|f|`,
/// which widens monotonically all the way to a full turn.
export function visionMask(
  vp: Viewport,
  tankX: number,
  tankY: number,
  dir: number,
  fov: number,
  camX: number,
  camY: number,
  mask: Uint8Array = new Uint8Array(vp.viewW * vp.viewH),
): Uint8Array {
  const fx = DIR_DX[dir];
  const fy = DIR_DY[dir];
  const cos = Math.cos((fov * Math.PI) / 360) * Math.sqrt(fx * fx + fy * fy);
  const cos2 = cos * cos;
  const forward = cos >= 0;
  for (let ly = 0; ly < vp.viewH; ly++) {
    for (let lx = 0; lx < vp.viewW; lx++) {
      const dx = camX + lx - tankX;
      const dy = camY + ly - tankY;
      const dot = dx * fx + dy * fy;
      const reach = forward
        ? dot >= 0 && dot * dot >= cos2 * (dx * dx + dy * dy)
        : dot >= cos * Math.sqrt(dx * dx + dy * dy);
      mask[ly * vp.viewW + lx] = reach ? 1 : 0;
    }
  }
  return mask;
}
