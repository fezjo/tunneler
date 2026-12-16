import test from 'node:test';
import assert from 'node:assert/strict';
import { visionMask } from '../src/vision.ts';

const W = 21;
const vp = { x: 0, y: 0, viewW: W, viewH: W, pixel: 1, h: W, tank: 0, rotate: 0 };
const lit = (fov) => [...visionMask(vp, 10, 10, 1, fov, 0, 0)].reduce((a, b) => a + b, 0);

test('a narrow cone lights what the tank faces and not what is behind', () => {
  const mask = visionMask(vp, 10, 10, 2, 90, 0, 0);
  assert.equal(mask[10 * W + 15], 1, 'straight ahead is lit');
  assert.equal(mask[10 * W + 5], 0, 'straight behind is dark');
});

test('wider cones light more of the window, up to all of it', () => {
  assert.ok(lit(90) < lit(180), '180 lights more than 90');
  assert.ok(lit(180) < lit(270), '270 lights more than 180');
  assert.equal(lit(360), W * W);
});

test('a cone past a half turn reaches behind the tank', () => {
  const behind = 0 * W + 4;
  assert.equal(visionMask(vp, 10, 10, 2, 180, 0, 0)[behind], 0);
  assert.equal(visionMask(vp, 10, 10, 2, 270, 0, 0)[behind], 1);
});
