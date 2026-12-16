import { OVERVIEW_H, OVERVIEW_W } from '../layout';
import { BLACK, colorHull, RGB, teamHull } from '../palette';
import { BASE_CODE, TANK_ALIVE, TANK_STRIDE, TANK_TEAM, TANK_X, TANK_Y } from '../wire';
import { teamSlot } from '../tanks';

import { GameView, BASE_HALF, pack, teamColors, STAIN_OFF, NO_STAIN, stainOwners, shaded } from './art';
import { rulesOf } from '../rules';
let image: ImageData | undefined;

/// The bases and, with `showTanks`, each live tank as one pixel in its own
/// colour. Every call repaints and returns the same image.
export function overviewImage(game: GameView, colors: number[] = [], showTanks = false): ImageData {
  image ??= new ImageData(OVERVIEW_W, OVERVIEW_H);
  const img = image;
  const u32 = new Uint32Array(img.data.buffer);
  const terrain = game.terrain();
  const worldW = game.world_w();
  const worldH = game.world_h();
  const stepX = worldW / OVERVIEW_W;
  const stepY = worldH / OVERVIEW_H;
  const tanks = game.tank_data();
  const teams = teamColors(colors, tanks);
  const stainMode = rulesOf(game).stainMode;
  const stains = stainMode === STAIN_OFF ? null : game.stains();
  const stainColors = stainMode === STAIN_OFF ? [] : stainOwners(stainMode, colors, tanks, teams);

  const black = pack(BLACK);
  for (let my = 0; my < OVERVIEW_H; my++) {
    const wy = Math.min(worldH - 1, Math.floor((my + 0.5) * stepY));
    for (let mx = 0; mx < OVERVIEW_W; mx++) {
      const wx = Math.min(worldW - 1, Math.floor((mx + 0.5) * stepX));
      const i = wy * worldW + wx;
      const code = terrain[i];
      u32[my * OVERVIEW_W + mx] =
        code >= BASE_CODE
          ? black
          : pack(
              shaded(
                code,
                stains === null ? NO_STAIN : stains[i],
                teams,
                stainColors,
                wx,
                wy,
              ),
            );
    }
  }

  const centers = game.base_centers();
  for (let i = 0; i + 1 < centers.length; i += 2) {
    drawOverviewBase(u32, centers[i], centers[i + 1], i >> 1, teams, stepX, stepY);
  }
  if (showTanks) drawOverviewTanks(u32, tanks, colors, stepX, stepY);
  return img;
}

function drawOverviewTanks(
  u32: Uint32Array,
  tanks: Int32Array,
  colors: number[],
  stepX: number,
  stepY: number,
): void {
  for (let t = 0; t + TANK_STRIDE <= tanks.length; t += TANK_STRIDE) {
    if (tanks[t + TANK_ALIVE] === 0) continue;
    const mx = Math.floor(tanks[t + TANK_X] / stepX);
    const my = Math.floor(tanks[t + TANK_Y] / stepY);
    if (mx < 0 || mx >= OVERVIEW_W || my < 0 || my >= OVERVIEW_H) continue;
    const index = t / TANK_STRIDE;
    const chosen = colors[index];
    const color =
      chosen === undefined ? teamHull(tanks[t + TANK_TEAM], teamSlot(tanks, index)) : colorHull(chosen);
    u32[my * OVERVIEW_W + mx] = pack(color);
  }
}

export function drawOverview(ctx: CanvasRenderingContext2D, game: GameView, colors: number[] = []): void {
  ctx.putImageData(overviewImage(game, colors), 0, 0);
}

/// A one-pixel-thick ring with a 1 px opening gap top and bottom.
function drawOverviewBase(
  u32: Uint32Array,
  cx: number,
  cy: number,
  team: number,
  teams: RGB[],
  stepX: number,
  stepY: number,
): void {
  const sizeX = Math.round((2 * BASE_HALF + 1) / stepX);
  const sizeY = Math.round((2 * BASE_HALF + 1) / stepY);
  const left = Math.floor(cx / stepX) - (sizeX >> 1);
  const top = Math.floor(cy / stepY) - (sizeY >> 1);
  const center = sizeX >> 1;
  const hullColor = pack(teams[team] ?? BLACK);
  const black = pack(BLACK);
  for (let y = 0; y < sizeY; y++) {
    const py = top + y;
    if (py < 0 || py >= OVERVIEW_H) continue;
    for (let x = 0; x < sizeX; x++) {
      const gx = left + x;
      if (gx < 0 || gx >= OVERVIEW_W) continue;
      const edge = x === 0 || y === 0 || x === sizeX - 1 || y === sizeY - 1;
      const opening = x === center && (y === 0 || y === sizeY - 1);
      u32[py * OVERVIEW_W + gx] = edge && !opening ? hullColor : black;
    }
  }
}
