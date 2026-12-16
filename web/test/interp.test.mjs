import test from 'node:test';
import assert from 'node:assert/strict';
import { Interp } from '../src/interp.ts';
import { TICKS_PER_SECOND } from '../src/clock.ts';
import { TANK_ALIVE, TANK_DIR, TANK_STRIDE, TANK_X, TANK_Y } from '../src/wire.ts';

const STEP = 1000 / TICKS_PER_SECOND;

function fakeGame() {
  const data = new Int32Array(TANK_STRIDE);
  const draw = new Float32Array(2);
  let tick = 0;
  let round = 1;
  return {
    tick: () => tick,
    tank_data: () => data,
    tank_draw_positions: () => draw,
    match_state: () => Int32Array.of(round, 0),
    at(next, x, y, alive = 1, dir = 2, drawX = x, drawY = y) {
      tick = next;
      data[TANK_X] = x;
      data[TANK_Y] = y;
      data[TANK_DIR] = dir;
      data[TANK_ALIVE] = alive;
      draw[0] = drawX;
      draw[1] = drawY;
    },
    round(next) {
      round = next;
    },
  };
}

test('a tank between two buffered ticks is drawn between them, not on one', () => {
  const game = fakeGame();
  const interp = new Interp();
  for (let i = 0; i < 4; i++) {
    game.at(10 + i, 10 + i, 20);
    interp.record(game, i * STEP);
  }
  const pose = interp.pose(0, 3.5 * STEP);
  assert.equal(pose?.x, 11.5);
  assert.equal(pose?.y, 20);
});

test('a dead tick in the bracket does not slide a respawned tank from its corpse', () => {
  const game = fakeGame();
  const interp = new Interp();
  game.at(10, 100, 100);
  interp.record(game, 0);
  game.at(11, 100, 100, 0);
  interp.record(game, STEP);
  game.at(12, 20, 20);
  interp.record(game, 2 * STEP);
  assert.equal(interp.pose(0, 2.5 * STEP)?.alive, false);
});

test('a turn holds the old tile rather than sliding the bank along the new facing', () => {
  const game = fakeGame();
  const interp = new Interp();
  game.at(10, 512, 256, 1, 2, 512.75, 256);
  interp.record(game, 0);
  game.at(11, 512, 256, 1, 0, 512, 255.25);
  interp.record(game, STEP);
  game.at(12, 512, 255, 1, 0, 512, 255);
  interp.record(game, 2 * STEP);
  const pose = interp.pose(0, 2.5 * STEP);
  assert.equal(pose?.x, 512);
  assert.equal(pose?.y, 256);
  assert.equal(pose?.dir, 2);
});

test('a burst is absorbed at a bounded catch-up rate', () => {
  const game = fakeGame();
  const interp = new Interp();
  game.at(10, 10, 20);
  interp.record(game, 0);
  interp.pose(0, 0);
  for (let i = 1; i <= 5; i++) interp.pose(0, i * STEP);
  for (let i = 1; i <= 5; i++) {
    game.at(10 + i, 10 + i, 20);
    interp.record(game, 5 * STEP);
  }
  game.at(16, 16, 20);
  interp.record(game, 6 * STEP);
  const a = interp.pose(0, 6 * STEP)?.x;
  const b = interp.pose(0, 7 * STEP)?.x;
  const c = interp.pose(0, 8 * STEP)?.x;
  assert.deepEqual([a, b, c], [12, 13, 14]);
  assert.ok(b - a <= 3 && c - b <= 3, `the catch-up jumped ${a} -> ${b} -> ${c}`);
});

test('a burst backlog is caught up instead of kept forever', () => {
  const game = fakeGame();
  const interp = new Interp();
  for (let tick = 10; tick <= 30; tick++) {
    game.at(tick, tick, 20);
    interp.record(game, 0);
  }
  let now = STEP;
  for (let frame = 0; frame < 12; frame++) {
    interp.pose(0, now);
    now += STEP;
  }
  const pose = interp.pose(0, now);
  assert.ok(pose.x >= 28, `the display stayed at ${pose.x}, not near the newest sample`);
});

test('a gap in the tick stream does not interpolate across it', () => {
  const game = fakeGame();
  const interp = new Interp();
  for (let i = 0; i < 3; i++) {
    game.at(10 + i, 10 + i, 20);
    interp.record(game, i * STEP);
  }
  interp.pose(0, 2 * STEP);
  game.at(17, 17, 20);
  interp.record(game, 3 * STEP);
  game.at(18, 18, 20);
  interp.record(game, 4 * STEP);
  assert.equal(interp.pose(0, 4 * STEP)?.x, 17);
});
