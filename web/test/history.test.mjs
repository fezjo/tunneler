import test from 'node:test';
import assert from 'node:assert/strict';
import { oldest } from '../src/replay/games.ts';
import { HistoryStore, parseRecording } from '../src/replay/history.ts';
import { BotPlanLog, BotSayLog } from '../src/proto/tunneler.ts';
import { keysToDrop, MAX_IMPORTS } from '../src/replay/imports.ts';

function varint(value) {
  const out = [];
  let n = BigInt(value);
  do {
    let byte = Number(n & 0x7fn);
    n >>= 7n;
    if (n !== 0n) byte |= 0x80;
    out.push(byte);
  } while (n !== 0n);
  return out;
}

function field(tag, bytes) {
  return [tag, ...varint(bytes.length), ...bytes];
}

function configOf(seed) {
  return [
    0x10, 2, // teams
    ...field(0x0a, [0x08, ...varint(seed)]), // rules.seed
    ...field(0x1a, [0, 1]), // team_of_tank
    ...field(0x22, [2, 3]), // colors
  ];
}

function text() {
  const config = configOf(1795834684447890888n);
  return [
    'OBSERVE 1',
    'TANKS 2',
    'START 0',
    'TICKS 1',
    `CONFIG ${Buffer.from(config).toString('base64')}`,
    `STATE ${Buffer.from([1, 2, 3]).toString('base64')}`,
    'NAMES 2 a b',
    `INPUTS ${Buffer.from([0, 0]).toString('base64')}`,
    '.',
    '',
  ].join('\n');
}

test('a recording whose seed is past 2^53 still imports', () => {
  const records = parseRecording(text(), 'match.tun', 1234);
  assert.equal(records.length, 1);
  assert.equal(records[0].createdAt, 1234);
  assert.equal(records[0].source, 'imported');
  assert.deepEqual(records[0].teams, [0, 1]);
  assert.deepEqual(records[0].colors, [2, 3]);
  assert.equal(records[0].directMask, 3, 'a bot recording is all direct');
});

test('a filtered recording without DIRECT replays every slot filtered', () => {
  const saved = text().replace('OBSERVE 1', 'OBSERVE 1\nINPUT_MODE filter');
  const records = parseRecording(saved, 'match.tun', 1234);
  assert.equal(records[0].directMask, 0);
});

test('a recorded round keeps its filtered input mode and kills', async () => {
  const store = new HistoryStore();
  store.begin(['bot one', 'bot two']);
  store.add({
    keyTick: 0,
    keyState: new Uint8Array([1]),
    keyframes: [],
    config: new Uint8Array(configOf(1)),
    round: 0,
    tanks: 2,
    inputs: [4, 16, 0, 0],
    kills: [{ tick: 1, killer: 0, victim: 1, mine: false }],
    directMask: 2,
    lastTick: 2,
  });
  const records = await store.rounds();
  assert.equal(records.length, 1);
  assert.equal(records[0].source, 'local');
  assert.equal(records[0].direct, false);
  assert.equal(records[0].directMask, 2);
  assert.deepEqual(records[0].names, ['bot one', 'bot two']);
  assert.deepEqual(records[0].kills, [{ tick: 1, killer: 0, victim: 1, mine: false }]);
});

function plan(slot, targetX) {
  return { slot, longRoute: [], shortRoute: [], targetX, targetY: targetX, points: [], text: [] };
}

function withPlans(turns) {
  const bytes = BotPlanLog.encode({ turns }).finish();
  return text().replace('INPUTS', `PLANS ${Buffer.from(bytes).toString('base64')}\nINPUTS`);
}

test('a bot shows its latest plan at or before the tick, and a blank plan clears it', () => {
  const turns = [
    { enabled: true, tick: 0, bots: [plan(0, 5), plan(1, 8)] },
    { enabled: true, tick: 40, bots: [plan(0, 6)] },
    { enabled: true, tick: 80, bots: [plan(0, undefined)] },
  ];
  const { plans } = parseRecording(withPlans(turns), 'match.tun', 1)[0];
  assert.equal(plans.at(39).get(0).targetX, 5);
  assert.equal(plans.at(40).get(0).targetX, 6);
  assert.equal(plans.at(40).get(1).targetX, 8);
  assert.equal(plans.at(79).get(0).targetX, 6);
  assert.equal(plans.at(80).has(0), false);
  assert.equal(plans.at(5).get(0).targetX, 5);
});

test('a message stays up for a few seconds and its setup line is kept', () => {
  const bytes = BotSayLog.encode({
    says: [
      { tick: 100, from: 0, to: 1, text: 'left' },
      { tick: 150, from: 1, text: 'hold' },
    ],
  }).finish();
  const saved = text().replace(
    'INPUTS',
    `SETUP preset=proboj turns=9\nSAYS ${Buffer.from(bytes).toString('base64')}\nINPUTS`,
  );
  const { says, setup } = parseRecording(saved, 'match.tun', 1)[0];
  assert.equal(setup, 'preset=proboj turns=9');
  assert.deepEqual(says.at(99), []);
  assert.deepEqual(says.at(100).map((say) => say.text), ['left']);
  assert.deepEqual(says.at(160).map((say) => say.text), ['left', 'hold']);
  assert.deepEqual(says.at(100 + 3 * 72).map((say) => say.text), ['hold']);
});

test('a recording without plans, or with unreadable ones, still imports', () => {
  const plain = parseRecording(text(), 'match.tun', 1)[0];
  assert.equal(plain.plans, null);
  assert.equal(plain.says, null);
  assert.equal(plain.setup, null);
  const broken = text().replace('INPUTS', 'PLANS /////w==\nINPUTS');
  const records = parseRecording(broken, 'match.tun', 1);
  assert.equal(records.length, 1);
  assert.equal(records[0].plans, null);
});

test('a file that has not changed is not imported again', async () => {
  const store = new HistoryStore();
  const pick = (modified) => [
    { file: new File([text()], 'match.tun', { lastModified: modified }), path: 'match.tun' },
  ];
  assert.equal((await store.importFiles(pick(1))).records, 1);
  assert.equal((await store.importFiles(pick(1))).records, 0);
  assert.equal((await store.importFiles(pick(2))).records, 1);
  assert.equal((await store.rounds()).length, 1);
});

test('replacing a stored import drops only that path, not one that ends the same way', () => {
  const keys = ['000000000000001|a|x.tun', '000000000000002|x.tun', '000000000000003|y.tun'];
  assert.deepEqual(keysToDrop(keys, [{ path: 'x.tun' }], MAX_IMPORTS), ['000000000000002|x.tun']);
});

test('storing imports drops the oldest ones past the cap', () => {
  const keys = ['000000000000001|a', '000000000000002|b', '000000000000003|c', '000000000000004|d'];
  assert.deepEqual(keysToDrop(keys, [{ path: 'e' }], 3), ['000000000000001|a', '000000000000002|b']);
});

test('a folder with more recordings than the cap keeps only the newest', async () => {
  const store = new HistoryStore();
  const files = Array.from({ length: MAX_IMPORTS + 5 }, (_, i) => ({
    file: new File([text()], `f${i}.tun`, { lastModified: 1000 + i }),
    path: `f${i}.tun`,
  }));
  await store.importFiles(files);
  const paths = new Set((await store.rounds()).map((round) => round.gameId));
  assert.equal(paths.size, MAX_IMPORTS);
  assert.ok(paths.has(`f${MAX_IMPORTS + 4}.tun`));
  assert.ok(!paths.has('f0.tun'));
});

test('the store drops the oldest games past the cap', () => {
  const names = ['match-300-c.tun', 'match-100-a.tun', 'match-200-b.tun'];
  assert.deepEqual(oldest(names, 2), ['match-100-a.tun']);
  assert.deepEqual(oldest(names, 3), []);
});
