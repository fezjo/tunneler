import test from 'node:test';
import assert from 'node:assert/strict';
import { COLOR_COUNT, colorHex, hex, paletteColors, teamBase, teamHull, WHITE } from '../src/palette.ts';
import { TANK_ALIVE, TANK_STRIDE, TANK_TEAM } from '../src/wire.ts';
import { teamSlot } from '../src/tanks.ts';

function roster(...teams) {
  return Int32Array.from(
    teams.flatMap((team) => {
      const tank = new Array(TANK_STRIDE).fill(0);
      tank[TANK_TEAM] = team;
      tank[TANK_ALIVE] = 1;
      return tank;
    }),
  );
}

test('every team gets its own base colour', () => {
  const seen = new Set();
  for (let team = 0; team < COLOR_COUNT; team++) seen.add(hex(teamBase(team)));
  assert.equal(seen.size, COLOR_COUNT);
});

test('uneven teams keep different base colours', () => {
  const teamOf = [0, 0, 0, 0, 1, 1, 1, 1, 2];
  const colors = paletteColors([], teamOf);
  const bases = [0, 1, 2].map((team) => colorHex(colors[teamOf.indexOf(team)]));
  assert.equal(new Set(bases).size, 3);
});

test('a tank slot is its position within its team, not its index in the match', () => {
  const uneven = roster(0, 0, 1, 1, 1, 1);
  assert.deepEqual(
    [...Array(6).keys()].map((i) => teamSlot(uneven, i)),
    [0, 1, 0, 1, 2, 3],
  );

  const interleaved = roster(1, 0, 1, 0);
  assert.deepEqual(
    [...Array(4).keys()].map((i) => teamSlot(interleaved, i)),
    [0, 0, 1, 1],
  );
});

test('the four tanks of a team are told apart by colour', () => {
  for (let team = 0; team < COLOR_COUNT; team++) {
    const hulls = [0, 1, 2, 3].map((slot) => hex(teamHull(team, slot)));
    assert.equal(new Set(hulls).size, 4, `team ${team}`);
  }
});

test('a team keeps the white slot colour from its fifth tank on', () => {
  for (let team = 0; team < COLOR_COUNT; team++) {
    assert.equal(hex(teamHull(team, 4)), hex(WHITE), `team ${team}`);
  }
});

test("a team's tank colours agree with the palette sent to the match", () => {
  const teamOf = [0, 1, 1, 1, 1];
  const tanks = roster(...teamOf);
  const colors = paletteColors([], teamOf);
  teamOf.forEach((team, i) => {
    assert.equal(colorHex(colors[i]), hex(teamHull(team, teamSlot(tanks, i))));
  });
});
