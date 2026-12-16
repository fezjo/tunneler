import test from 'node:test';
import assert from 'node:assert/strict';
import { configKey } from '../src/configkey.ts';

const rules = {
  seed: 1,
  worldW: 1024,
  worldH: 512,
  mapFamily: 0,
  complexity: 0,
  symmetry: 0,
  basesAdjacent: false,
  water: false,
  lava: false,
  roundsToWin: 3,
  respawnsPerTeam: 0,
  friendlyFire: 0,
  proportionalDigging: false,
  homebaseDamage: false,
  mines: false,
  mineHints: true,
  mineSecrecy: false,
  darkness: 0,
  darknessFov: 90,
  stainMode: 0,
  predictLocal: false,
  interpolateRemote: false,
};

function config(over = {}) {
  const { rules: ruleOver = {}, ...rest } = over;
  return {
    rules: { ...rules, ...ruleOver },
    teams: 2,
    teamOfTank: [0, 1],
    colors: [2, 3],
    drivers: [],
    ...rest,
  };
}

test('a roster change forces a fresh game', () => {
  assert.notEqual(configKey(config()), configKey(config({ teamOfTank: [0, 1, 0] })));
});

test('a seed or map change forces a fresh game', () => {
  for (const ruleOver of [{ seed: 2 }, { worldW: 2048 }, { mapFamily: 4 }]) {
    assert.notEqual(configKey(config()), configKey(config({ rules: ruleOver })));
  }
});

test('a live view option does not rebuild the match', () => {
  assert.equal(
    configKey(config()),
    configKey(
      config({
        rules: {
          darkness: 2,
          darknessFov: 45,
          stainMode: 2,
          predictLocal: true,
          interpolateRemote: true,
        },
      }),
    ),
  );
});
