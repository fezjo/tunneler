import test from 'node:test';
import assert from 'node:assert/strict';
import { botNames, playerSlot } from '../src/names.ts';

const names = ['krtko', 'KRTVA', 'CPU 1'];

test('a player token is a slot number, a full name, or a prefix', () => {
  assert.equal(playerSlot(names, 3, '1'), 0);
  assert.equal(playerSlot(names, 3, 'p1'), 0);
  assert.equal(playerSlot(names, 3, 'KRTK'), 0);
  assert.equal(playerSlot(names, 3, 'cpu 1'), 2);
  assert.equal(playerSlot(names, 3, 'p4'), 'no player p4');
});

test('an exact name beats a longer name that starts with it, and a shared prefix is reported', () => {
  assert.equal(playerSlot(['krt', 'krtko'], 2, 'krt'), 0);
  assert.match(playerSlot(['krtko', 'krtva'], 2, 'krt'), /krtko, krtva/);
});

test('a bot name does not repeat a player name', () => {
  assert.deepEqual(botNames(2, ['GBOT']), ['GBOT-2', 'GBOT-3']);
});
