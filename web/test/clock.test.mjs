import test from 'node:test';
import assert from 'node:assert/strict';
import { MAX_SPEED, MIN_SPEED, stepSpeed } from '../src/clock.ts';

test('a manual speed halves and doubles back', () => {
  assert.equal(stepSpeed(MIN_SPEED * 2, -1), MIN_SPEED);
  assert.equal(stepSpeed(MIN_SPEED, 1), MIN_SPEED * 2);
  assert.equal(stepSpeed(MIN_SPEED, -1), MIN_SPEED);
});

test('slower halves and faster doubles', () => {
  assert.equal(stepSpeed(1, -1), 0.5);
  assert.equal(stepSpeed(0.5, 1), 1);
  assert.equal(stepSpeed(2, -1), 1);
  assert.equal(stepSpeed(1, 1), 2);
});

test('every slower step halves and doubles back to normal speed', () => {
  let slow = 1;
  for (;;) {
    const next = stepSpeed(slow, -1);
    if (next === slow) break;
    assert.equal(next, slow / 2);
    slow = next;
  }
  assert.equal(stepSpeed(slow, -1), slow);
  assert.equal(stepSpeed(slow, 1), slow * 2);
  let back = slow;
  for (let steps = 0; back !== 1 && steps < 100; steps++) back = stepSpeed(back, 1);
  assert.equal(back, 1);
});

test('speed steps stop at the clock limits', () => {
  let fast = 1;
  for (let steps = 0; stepSpeed(fast, 1) !== fast && steps < 100; steps++) {
    fast = stepSpeed(fast, 1);
  }
  assert.equal(fast, MAX_SPEED);
});
