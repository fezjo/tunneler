import test from 'node:test';
import assert from 'node:assert/strict';
import { bubbleLines } from '../src/render/bubble.ts';

test('a message wraps at word boundaries and is uppercased', () => {
  assert.deepEqual(bubbleLines('go left then up', 9, 3), ['GO LEFT', 'THEN UP']);
});

test('a word longer than a line is split instead of overflowing', () => {
  assert.deepEqual(bubbleLines('abcdefghij', 4, 3), ['ABCD', 'EFGH', 'IJ']);
});

test('a message that does not fit ends in dots on the last line', () => {
  const lines = bubbleLines('one two three four five six', 7, 2);
  assert.equal(lines.length, 2);
  assert.ok(lines[1].endsWith('...'));
  assert.ok(lines.every((line) => line.length <= 7));
});

test('characters the font cannot draw are dropped instead of leaving holes', () => {
  assert.deepEqual(bubbleLines('enemy at (3,4)!', 22, 3), ['ENEMY AT 3 4']);
  assert.deepEqual(bubbleLines('???', 22, 3), []);
});

test('an empty message has no lines', () => {
  assert.deepEqual(bubbleLines('   ', 9, 3), []);
});
