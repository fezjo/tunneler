import test from 'node:test';
import assert from 'node:assert/strict';
import { assignTeams, relocateTanks, rosterConfig, rosterFromConfig } from '../src/roster.ts';

test('a config survives a trip through a roster', () => {
  const roster = {
    setup: { seed: 7, worldW: 300 },
    players: 2,
    bots: 2,
    teams: 3,
    teamOf: [0, 1, 0, 2],
    colorOf: [5, undefined, 9, 2],
  };
  const config = rosterConfig(roster);
  assert.deepEqual(rosterConfig(rosterFromConfig(config)), config);
});

test('changing the player count keeps each bot on its team and fills new players evenly', () => {
  const roster = { teams: 2, players: 1, teamOf: [0, 1, 1], colorOf: [3, 4, 5] };
  relocateTanks(roster, 2, 1, 2);
  roster.players = 2;
  assignTeams(roster, 2);
  assert.deepEqual(roster.teamOf, [0, 0, 1, 1]);
  assert.deepEqual(roster.colorOf, [3, undefined, 4, 5]);
});
