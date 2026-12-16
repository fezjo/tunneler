import test from 'node:test';
import assert from 'node:assert/strict';
import { TickClock } from '../src/tickclock.ts';

const STEP = 1000 / 72;

function run(clock, { ticks, lead, from = 10, now = 1000 }) {
  const shown = [];
  for (let i = 0; i < ticks; i++) {
    const at = now + i * STEP;
    shown.push(clock.advance(at, from + i, at, lead(i), STEP));
  }
  return shown;
}

test('the first answer is the confirmed tick plus the lead', () => {
  const clock = new TickClock();
  assert.equal(clock.advance(1000, 10, 1000, 3, STEP), 13);
  assert.equal(clock.anchors, 1);
});

test('a steady stream keeps its lead without corrections or new anchors', () => {
  const clock = new TickClock();
  const shown = run(clock, { ticks: 300, lead: () => 3 });
  assert.equal(shown.at(-1), 10 + 299 + 3);
  assert.equal(clock.anchors, 1);
  assert.equal(clock.corrections, 0);
});

test('a jump in the measured lead does not teleport the copy', () => {
  const clock = new TickClock();
  run(clock, { ticks: 50, lead: () => 3 });
  const before = clock.tick;
  clock.advance(1000 + 50 * STEP, 60, 1000 + 50 * STEP, 9, STEP);
  assert.ok(clock.tick <= before + 2, `the copy jumped to ${clock.tick}`);
  assert.equal(clock.anchors, 1);
});

test('a lower lead is shed without stepping back', () => {
  const clock = new TickClock();
  const shown = run(clock, { ticks: 120, lead: (i) => (i < 20 ? 30 : 3) });
  for (let i = 1; i < shown.length; i++) assert.ok(shown[i] >= shown[i - 1], 'the copy went back');
  assert.ok(shown.at(-1) <= 10 + 119 + 6, `the copy kept the old lead: ${shown.at(-1)}`);
});

test('corrections are spaced apart', () => {
  const clock = new TickClock();
  run(clock, { ticks: 200, lead: (i) => (i % 40 < 20 ? 3 : 7) });
  assert.ok(clock.corrections <= 200 / 8);
});

test('a far error ahead of the copy anchors again', () => {
  const clock = new TickClock();
  run(clock, { ticks: 10, lead: () => 3 });
  assert.equal(clock.advance(1000 + 10 * STEP, 500, 1000 + 10 * STEP, 3, STEP), 503);
  assert.equal(clock.anchors, 2);
});

test('a far error behind the copy is drained without stopping it', () => {
  const clock = new TickClock();
  const shown = run(clock, { ticks: 200, lead: (i) => (i < 20 ? 40 : 3) });
  assert.equal(clock.anchors, 1);
  const drained = shown.slice(21);
  for (let i = 2; i < drained.length; i++) {
    assert.ok(drained[i] >= drained[i - 1], 'the copy went back');
    assert.ok(drained[i] > drained[i - 1] || drained[i - 1] > drained[i - 2], 'the copy stood still twice');
  }
  assert.ok(shown.at(-1) <= 10 + 199 + 6, `the copy kept the old lead: ${shown.at(-1)}`);
});

test('an unanchored clock does not count the hold as time', () => {
  const clock = new TickClock();
  clock.advance(1000, 10, 1000, 3, STEP);
  clock.unanchor();
  assert.equal(clock.advance(6000, 10, 6000, 3, STEP), 13);
  assert.equal(clock.anchors, 2);
});

test('the copy never runs more than a minute of ticks ahead', () => {
  const clock = new TickClock();
  assert.equal(clock.advance(1000, 10, 0, 3, STEP), 70);
});
