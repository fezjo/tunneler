import test from 'node:test';
import assert from 'node:assert/strict';
import { viewCamera } from '../src/camera.ts';

test('a fractional tank pose keeps the camera on the tank tile', () => {
  const whole = viewCamera(10, 80, 1000);
  for (const target of [10.1, 10.5, 10.9]) {
    const camera = viewCamera(target, 80, 1000);
    assert.ok(Number.isInteger(camera));
    assert.equal(camera, whole);
  }
});

test('the camera stays inside the world', () => {
  assert.equal(viewCamera(0.5, 80, 1000), 0);
  assert.equal(viewCamera(999.9, 80, 1000), 920);
});
