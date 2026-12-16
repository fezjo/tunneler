import test from 'node:test';
import assert from 'node:assert/strict';
import { crackCellRect, crackPixels } from '../src/cracks.ts';
import { VIEW_H, VIEW_W } from '../src/layout.ts';

test('a crack cell keeps its size when the world zooms out', () => {
  const near = crackCellRect(1, 1, VIEW_W, VIEW_H, 4);
  const far = crackCellRect(1, 1, VIEW_W * 4, VIEW_H * 4, 1);
  assert.equal(near[2] - near[0], far[2] - far[0]);
  assert.equal(near[3] - near[1], far[3] - far[1]);
});

test('every crack pixel stays inside the view area, above the meter strip', () => {
  const views = [
    [VIEW_W, VIEW_H, 1],
    [VIEW_W * 3, VIEW_H * 3, 0.5],
    [VIEW_W * 10, VIEW_H * 10, 1.7],
  ];
  for (const [viewW, viewH, pixel] of views) {
    for (let seed = 0; seed < 20; seed++) {
      for (const [x, y] of crackPixels(seed)) {
        const [x0, y0, x1, y1] = crackCellRect(x, y, viewW, viewH, pixel);
        assert.ok(x0 >= 0 && y0 >= 0, `seed ${seed}: (${x},${y}) starts outside the pane`);
        assert.ok(x1 <= viewW * pixel + 1e-9, `seed ${seed}: (${x},${y}) crosses the right edge`);
        assert.ok(y1 <= viewH * pixel + 1e-9, `seed ${seed}: (${x},${y}) reaches the meter strip`);
      }
    }
  }
});
