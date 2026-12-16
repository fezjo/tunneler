import assert from 'node:assert/strict';
import test from 'node:test';
import { InputSender } from './netcode/modules.mjs';

const run = (steps) => {
  const sender = new InputSender();
  const posted = [];
  for (const [now, buttons] of steps) {
    sender.send(buttons, 0, (message) => posted.push(message.input.buttons) > 0, now);
  }
  return posted;
};

test('unchanged buttons are not resent', () => {
  assert.deepEqual(run([[0, [0]], [10, [0]], [20, [8]], [30, [8]]]), [[0], [8]]);
});

test('held buttons are repeated every second', () => {
  assert.deepEqual(run([[0, [8]], [500, [8]], [1100, [8]], [1500, [8]], [2200, [8]]]), [[8], [8], [8]]);
});

test('released buttons are sent once and then stay quiet', () => {
  assert.deepEqual(run([[0, [8]], [10, [0]], [5000, [0]]]), [[8], [0]]);
});
