import test from 'node:test';
import assert from 'node:assert/strict';
import { crownWinner, cumulative, lastRound, shortValue, tableBlocks, tableModel } from '../src/ui/roundtable.ts';

function line(values = {}) {
  return {
    wins: 0,
    kills: 0,
    assists: 0,
    deaths: 0,
    mineHits: 0,
    mineTriggers: 0,
    mines: 0,
    hits: 0,
    shots: 0,
    tunnel: 0,
    moved: 0,
    ...values,
  };
}

function player(name, team, round, total = round, hull = [255, 255, 255]) {
  return {
    name,
    team,
    hull,
    track: [0, 0, 0],
    facing: 0,
    round,
    total,
    crown: false,
    killer: false,
    rainbow: false,
  };
}

test('a free-for-all crowns the player with the most round wins', () => {
  const cards = [
    player('A', 0, line({ wins: 1, kills: 1 })),
    player('B', 1, line({ wins: 0, kills: 9, assists: 4 })),
  ];
  assert.equal(crownWinner(cards), 0);
});

test('a team game can crown the best player on the losing team', () => {
  const cards = [
    player('A', 0, line({ wins: 2, kills: 1, hits: 2 })),
    player('B', 0, line({ wins: 2 })),
    player('C', 1, line({ kills: 5, assists: 3, hits: 10 })),
  ];
  assert.equal(crownWinner(cards), 2);
});

test('cumulative and round stats read kills, assists and deaths in order', () => {
  const total = new Array(20).fill(0);
  const round = new Array(22).fill(0);
  total[4] = 3;
  total[5] = 2;
  total[6] = 1;
  total[14] = 9;
  total[15] = 8;
  total[16] = 7;
  round[4] = 4;
  round[5] = 3;
  round[6] = 2;
  round[10] = 1;
  round[15] = 10;
  round[16] = 9;
  round[17] = 8;
  round[21] = 2;

  const match = cumulative(total, 0, 5);
  const last = lastRound(round, 0);
  const otherMatch = cumulative(total, 1, 6);
  const otherLast = lastRound(round, 1);
  assert.deepEqual([match.kills, match.assists, match.deaths, match.wins], [3, 2, 1, 5]);
  assert.deepEqual([last.kills, last.assists, last.deaths, last.wins], [4, 3, 2, 1]);
  assert.deepEqual(
    [otherMatch.kills, otherMatch.assists, otherMatch.deaths, otherMatch.wins],
    [9, 8, 7, 6],
  );
  assert.deepEqual(
    [otherLast.kills, otherLast.assists, otherLast.deaths, otherLast.wins],
    [10, 9, 8, 2],
  );
});

test('multi-player teams end in their total; a solo team has no duplicate total', () => {
  const model = tableModel(
    [
      player('A', 0, line()),
      player('B', 0, line()),
      player('C', 1, line()),
    ],
    false,
  );
  assert.deepEqual(
    model.teams.map((team) => [team.label, team.span]),
    [
      ['TEAM 1', 3],
      ['TEAM 2', 1],
    ],
  );
  assert.deepEqual(
    model.columns.map((column) => column.label),
    ['A', 'B', 'TOTAL', 'C'],
  );
  assert.equal(model.columns[2].player, null);
  assert.equal(model.columns[3].player?.name, 'C');
});

test('each row maps its values to the same player column', () => {
  const a = line({ kills: 2, shots: 4, wins: 1 });
  const b = line({ kills: 7, shots: 9, wins: 1 });
  const c = line({ kills: 11, shots: 13, wins: 2 });
  const model = tableModel([player('A', 0, a), player('B', 0, b), player('C', 1, c)], false);
  const kills = model.rows.find((row) => row.key === 'kills').values;
  const shots = model.rows.find((row) => row.key === 'shots').values;
  assert.deepEqual(kills.map((cell) => cell.round), [2, 7, 9, 11]);
  assert.deepEqual(kills.map((cell) => cell.total), [2, 7, 9, 11]);
  assert.deepEqual(shots.map((cell) => cell.round), [4, 9, 13, 13]);
});

test('a cell carries both the round and the match value', () => {
  const playerStats = player(
    'A',
    0,
    line({ kills: 3, shots: 5 }),
    line({ kills: 20, shots: 50 }),
  );
  const model = tableModel([playerStats], false);
  const kills = model.rows.find((row) => row.key === 'kills').values;
  assert.deepEqual(kills, [{ round: 3, total: 20 }]);
});

test('each player column keeps its own hull colour', () => {
  const a = player('A', 0, line(), undefined, [1, 2, 3]);
  const b = player('B', 0, line(), undefined, [4, 5, 6]);
  const model = tableModel([a, b], false);
  assert.equal(model.columns[0].color, '#010203');
  assert.equal(model.columns[1].color, '#040506');
  assert.equal(model.columns[2].color, '#010203');
});

test('a team total sums its members but takes wins once', () => {
  const a = line({ kills: 2, deaths: 3, wins: 1 });
  const b = line({ kills: 4, deaths: 5, wins: 1 });
  const model = tableModel([player('A', 0, a), player('B', 0, b)], false);
  const kills = model.rows.find((row) => row.key === 'kills').values;
  const deaths = model.rows.find((row) => row.key === 'deaths').values;
  const wins = model.rows.find((row) => row.key === 'wins').values;
  assert.deepEqual(kills.map((cell) => cell.round), [2, 4, 6]);
  assert.deepEqual(deaths.map((cell) => cell.round), [3, 5, 8]);
  assert.deepEqual(wins.map((cell) => cell.round), [1, 1, 1]);
});

test('a five-digit value is shortened to thousands', () => {
  assert.equal(shortValue(9999), '9999');
  assert.equal(shortValue(12345), '12k');
  assert.equal(shortValue(99999), '100k');
});

test('wide tables split into repeated blocks without breaking a team', () => {
  const sizes = [4, 2, 1, 2];
  const players = [];
  sizes.forEach((size, team) => {
    for (let i = 0; i < size; i++) players.push(player(`P${players.length}`, team, line({ kills: players.length })));
  });
  const model = tableModel(players, false);
  const blocks = tableBlocks(model, 8);
  assert.deepEqual(
    blocks.map((block) => block.teams.map((team) => team.span)),
    [
      [5, 3],
      [1, 3],
    ],
  );
  for (const block of blocks) {
    assert.deepEqual(
      block.rows.map((row) => row.key),
      model.rows.map((row) => row.key),
    );
    assert.equal(block.columns.length, block.teams.reduce((n, team) => n + team.span, 0));
  }
});

test('a team larger than the column budget gets a block of its own', () => {
  const model = tableModel(
    [player('A', 0, line()), player('B', 0, line()), player('C', 1, line())],
    false,
  );
  const blocks = tableBlocks(model, 2);
  assert.deepEqual(
    blocks.map((block) => block.teams.map((team) => team.span)),
    [[3], [1]],
  );
});

test('mine rows follow the match setting', () => {
  const playerStats = player('A', 0, line({ mines: 2 }));
  const plain = tableModel([playerStats], false);
  const mined = tableModel([playerStats], true);
  assert.equal(plain.rows.some((row) => row.key === 'mines'), false);
  assert.equal(mined.rows.some((row) => row.key === 'mines'), true);
});
