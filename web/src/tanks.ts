import { TANK_STRIDE, TANK_TEAM } from './wire.ts';

export function teamSlot(tanks: Int32Array, index: number): number {
  const team = tanks[index * TANK_STRIDE + TANK_TEAM];
  let slot = 0;
  for (let i = 0; i < index; i++) if (tanks[i * TANK_STRIDE + TANK_TEAM] === team) slot++;
  return slot;
}
