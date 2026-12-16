import test from 'node:test';
import assert from 'node:assert/strict';
import {
  applyShape,
  discardShape,
  flushShape,
  resetShape,
  setDownloadLimit,
  setLatency,
  setUploadLimit,
  SHAPE_MAX,
  shape,
  shapeDown,
  shapeUp,
} from '../src/net/shape.ts';

test('shaping off delivers immediately', () => {
  resetShape();
  const seen = [];
  shapeUp(100, () => seen.push(1));
  assert.deepEqual(seen, [1]);
});

test('setting a net condition turns shaping on by itself', () => {
  resetShape();
  assert.equal(shape.enabled, false);
  setLatency(100);
  assert.equal(shape.enabled, true);
  let delivered = false;
  shapeUp(10, () => (delivered = true));
  assert.equal(delivered, false);
  flushShape();
  assert.equal(delivered, true);
  resetShape();
});

test('a total-loss link delays every message but drops none, in order', { timeout: 3000 }, async () => {
  resetShape();
  shape.enabled = true;
  shape.loss = 100;
  const seen = [];
  const done = new Promise((resolve) => {
    for (let i = 0; i < 5; i++) {
      shapeUp(100, () => {
        seen.push(i);
        if (seen.length === 5) resolve();
      });
    }
  });
  assert.equal(seen.length, 0);
  await done;
  assert.deepEqual(seen, [0, 1, 2, 3, 4]);
  flushShape();
  resetShape();
});

test('a bandwidth budget delays and serializes a burst', { timeout: 3000 }, async () => {
  resetShape();
  shape.enabled = true;
  shape.up = 100;
  const start = performance.now();
  const times = [];
  const done = new Promise((resolve) => {
    for (let i = 0; i < 2; i++) {
      shapeUp(250, () => {
        times.push(performance.now());
        if (times.length === 2) resolve();
      });
    }
  });
  assert.equal(times.length, 0);
  await done;
  assert.ok(times[1] > times[0], `burst arrived out of order: ${times}`);
  assert.ok(times[1] - start >= 15, `burst was not rate limited: ${times[1] - start} ms`);
  resetShape();
});

test('a saturated shaped queue rejects new packets instead of growing without bound', () => {
  resetShape();
  shape.enabled = true;
  shape.up = 1;
  let accepted = 0;
  let delivered = 0;
  for (let i = 0; i < 5000; i++) {
    if (shapeUp(100, () => delivered++)) accepted++;
  }
  assert.ok(accepted > 0);
  assert.ok(accepted < 5000);
  flushShape();
  assert.equal(delivered, accepted);
  resetShape();
});

test('discarding pending packets delivers nothing', () => {
  resetShape();
  shape.enabled = true;
  shape.up = 1;
  let delivered = 0;
  shapeUp(100, () => delivered++);
  discardShape();
  assert.equal(delivered, 0);
  resetShape();
});

test('raising a bandwidth limit clears the stalled schedule', { timeout: 3000 }, async () => {
  resetShape();
  shape.enabled = true;
  shape.up = 1;
  let accepted = 0;
  let delivered = 0;
  for (let i = 0; i < 3; i++) {
    if (shapeUp(100, () => delivered++)) accepted++;
  }
  assert.equal(delivered, 0);
  setUploadLimit(100_000);
  assert.equal(delivered, accepted);

  const waited = await new Promise((resolve) => {
    const start = performance.now();
    shapeUp(1000, () => resolve(performance.now() - start));
    setTimeout(() => resolve(Infinity), 250);
  });
  assert.ok(waited < 100, `new packet stayed stalled for ${waited} ms`);
  resetShape();
});

test('switching either limit to unlimited clears the stalled schedule', { timeout: 3000 }, async () => {
  for (const [set, push] of [
    [setUploadLimit, shapeUp],
    [setDownloadLimit, shapeDown],
  ]) {
    resetShape();
    shape.enabled = true;
    shape.up = 1;
    shape.down = 1;
    let delivered = 0;
    push(100, () => delivered++);
    assert.equal(delivered, 0);
    set(0);
    assert.equal(delivered, 1);

    const waited = await new Promise((resolve) => {
      const start = performance.now();
      push(1000, () => resolve(performance.now() - start));
      setTimeout(() => resolve(Infinity), 250);
    });
    assert.ok(waited < 100, `new packet stayed stalled for ${waited} ms`);
    resetShape();
  }
});

test('applyShape restores every condition within its limits', () => {
  resetShape();
  applyShape({ enabled: true, latency: 80, spike: 120, every: 99999, loss: -5, up: 'x' });
  assert.equal(shape.latency, 80);
  assert.equal(shape.spike, 120);
  assert.equal(shape.every, SHAPE_MAX.every);
  assert.equal(shape.loss, 0);
  assert.equal(shape.up, 0);
  assert.equal(shape.enabled, true);
  resetShape();
});
