import { SIM } from './wire.ts';

export const TICKS_PER_SECOND = SIM.ticksPerSecond;
const SPEED_SCALE = SIM.speedScale;
export const MIN_SPEED = SIM.minSpeed / SPEED_SCALE;
export const MAX_SPEED = SIM.maxSpeed / SPEED_SCALE;

export function stepSpeed(speed: number, direction: number): number {
  const next = direction > 0 ? speed * 2 : speed / 2;
  return next < MIN_SPEED || next > MAX_SPEED ? speed : next;
}

/// The wire carries a multiplier in millionths, so slow motion survives the
/// trip without a float.
export function decodeSpeed(value: number): number {
  return value === 0 ? 1 : value / SPEED_SCALE;
}

export function encodeSpeed(speed: number): number {
  return Math.round(speed * SPEED_SCALE);
}
