import { clamp } from './math.ts';

/// The camera is always on an integer tile. Terrain is indexed by tile, so a
/// fractional camera would show a different tile under the tank than the tile
/// it is standing on.
export function viewCamera(target: number, viewSize: number, worldSize: number): number {
  return clamp(Math.round(target) - (viewSize >> 1), 0, Math.max(0, worldSize - viewSize));
}
