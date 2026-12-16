import test from 'node:test';
import assert from 'node:assert/strict';
import { packLayout } from '../src/pack.ts';

const WIDE = 76;
const TALL = 76;
const WINDOWS = [
  [1024, 768],
  [640, 360],
  [320, 200],
  [1440, 900],
];

// Every pane count the online splitscreen can ask for: one large pane per
// local tank, one small per remote one, at least one of each, at most sixteen.
const counts = [];
for (let big = 1; big < 16; big++) {
  for (let small = 1; big + small <= 16; small++) counts.push([big, small]);
}

function overlap(a, b) {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

test('every pane count packs without overlap inside the window', () => {
  for (const [big, small] of counts) {
    for (const [winW, winH] of WINDOWS) {
      const where = `${big} large + ${small} small in ${winW}x${winH}`;
      const { w, h, panes } = packLayout(big, small, winW, winH, WIDE, TALL);
      assert.equal(panes.length, big + small, where);
      assert.equal(panes.filter((pane) => pane.big).length, big, where);
      assert.ok(w > 0 && h > 0, where);
      for (const pane of panes) {
        assert.ok(pane.x >= 0 && pane.y >= 0, `pane starts inside: ${where}`);
        assert.ok(pane.x + pane.w <= w && pane.y + pane.h <= h, `pane ends inside: ${where}`);
      }
      for (let i = 0; i < panes.length; i++) {
        for (let j = i + 1; j < panes.length; j++) {
          assert.ok(!overlap(panes[i], panes[j]), `panes ${i} and ${j} overlap: ${where}`);
        }
      }
      const large = panes.find((pane) => pane.big);
      const thin = panes.find((pane) => !pane.big);
      assert.ok(large.w >= 2 * thin.w && large.w <= 3 * thin.w, `size ratio: ${where}`);
    }
  }
});

test('every equal-pane count packs inside its block', () => {
  for (let n = 1; n <= 16; n++) {
    for (const [winW, winH] of WINDOWS) {
      const where = `${n} equal panes in ${winW}x${winH}`;
      const { w, h, panes } = packLayout(n, 0, winW, winH, WIDE, TALL);
      assert.equal(panes.length, n, where);
      for (const pane of panes) {
        assert.ok(pane.x >= 0 && pane.y >= 0, `pane starts inside: ${where}`);
        assert.ok(pane.x + pane.w <= w && pane.y + pane.h <= h, `pane ends inside: ${where}`);
      }
      for (let i = 0; i < panes.length; i++) {
        for (let j = i + 1; j < panes.length; j++) {
          assert.ok(!overlap(panes[i], panes[j]), `panes ${i} and ${j} overlap: ${where}`);
        }
      }
    }
  }
});

test('nine equal panes follow the window orientation and stay inside it', () => {
  const shape = (packed) => [
    new Set(packed.panes.map((pane) => pane.x)).size,
    new Set(packed.panes.map((pane) => pane.y)).size,
  ];
  const wide = packLayout(9, 0, 1280, 690, WIDE, TALL);
  const tall = packLayout(9, 0, 690, 1280, WIDE, TALL);
  assert.deepEqual(shape(wide), [5, 2]);
  assert.deepEqual(shape(tall), [2, 5]);
  assert.ok(wide.w <= 1280 && wide.h <= 690, 'the wide block is not enlarged past the window');
  assert.ok(tall.w <= 690 && tall.h <= 1280, 'the tall block is not enlarged past the window');
});

test('equal panes stay at one pixel per tile when that fits', () => {
  const plain = packLayout(9, 0, 1280, 690, WIDE, TALL);
  assert.equal(plain.panes[0].w, WIDE);
  const zoomed = packLayout(9, 0, 1920, 1080, 760, 716);
  assert.equal(zoomed.panes[0].w, 760);
});

test('the returned ratio denominator divides the pane sizes', () => {
  for (const [big, small] of counts) {
    const where = `${big} large + ${small} small`;
    const packed = packLayout(big, small, 1024, 768, WIDE, TALL);
    if (big === 0 || small === 0) {
      assert.equal(packed.q, 1, where);
      continue;
    }
    const large = packed.panes.find((pane) => pane.big);
    const thin = packed.panes.find((pane) => !pane.big);
    const ratio = large.w / thin.w;
    assert.ok(ratio >= 2 - 1e-9 && ratio <= 3 + 1e-9, `ratio ${ratio} out of range: ${where}`);
    const steps = ratio * packed.q;
    assert.ok(Math.abs(steps - Math.round(steps)) < 1e-9, `q ${packed.q} does not divide ${ratio}: ${where}`);
  }
});

test('the same request packs the same after another request', () => {
  const first = packLayout(2, 3, 1024, 768, WIDE, TALL);
  packLayout(5, 1, 640, 360, WIDE, TALL);
  assert.deepEqual(packLayout(2, 3, 1024, 768, WIDE, TALL), first);
});

test('the overview fills a free corner instead of a new column', () => {
  const tanks = packLayout(1, 8, 1920, 1040, WIDE, TALL);
  const packed = packLayout(1, 8, 1920, 1040, WIDE, TALL, false, { w: 144, h: 72 });
  const overview = packed.overview;
  assert.ok(overview);
  for (const pane of packed.panes) assert.ok(!overlap(overview, pane), 'overview overlaps a pane');
  assert.ok(overview.x < tanks.w, 'overview starts to the right of the tank panes');
  assert.ok(packed.w < tanks.w + overview.w, 'overview widened the layout by its full width');
});

test('the overview grows with a zoomed-out pane', () => {
  const plain = packLayout(1, 8, 1920, 1040, WIDE, TALL, false, { w: 144, h: 72 });
  const zoomed = packLayout(1, 8, 1920, 1040, 760, 716, false, { w: 144, h: 72 });
  assert.ok(zoomed.overview.w > plain.overview.w, 'overview stayed at one pixel per map pixel');
});

test('the overview stays inside the packed box for every online shape', () => {
  for (const [big, small] of counts) {
    const where = `${big} large + ${small} small`;
    const { w, h, panes, overview } = packLayout(big, small, 1024, 768, WIDE, TALL, false, { w: 144, h: 72 });
    assert.ok(overview, where);
    assert.ok(overview.w > 0 && overview.h > 0, where);
    for (const pane of panes) assert.ok(!overlap(overview, pane), `overview overlaps a pane: ${where}`);
    assert.ok(overview.x >= 0 && overview.y >= 0, where);
    assert.ok(overview.x + overview.w <= w && overview.y + overview.h <= h, where);
  }
});
