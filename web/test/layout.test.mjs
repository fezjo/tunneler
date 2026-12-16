import test from 'node:test';
import assert from 'node:assert/strict';
import { bitmapSize, DOS_H, DOS_SCALE, DOS_W, DOS_X, DOS_Y, FACE, layout, OVERVIEW_H, OVERVIEW_W, replayLayout, VIEW_H, VIEW_METER, VIEW_W, viewPlacement } from '../src/layout.ts';

const WORLD = [1024, 512];
const BOXES = [
  [1365, 1000.5],
  [1366, 768.375],
  [1001, 900],
  [800, 600],
  [1920, 1040],
];
const EPS = 1e-6;

function content(vp) {
  const turned = vp.rotate & 1;
  return [(turned ? vp.h : vp.w) - 2 * vp.gap, (turned ? vp.w : vp.h) - 2 * vp.gap];
}

function check(l, where, tight = false) {
  let right = 0;
  let bottom = 0;
  const boxes = [];
  for (const vp of l.viewports) {
    assert.ok(
      Number.isFinite(vp.x) && Number.isFinite(vp.y) && Number.isFinite(vp.w) && Number.isFinite(vp.h),
      `pane geometry: ${where}`,
    );
    assert.ok(vp.pixel >= 1, `pane is finer than its bitmap: ${where}`);
    assert.ok(
      vp.viewW <= WORLD[0] && vp.viewH <= WORLD[1],
      `pane shows more than the map: ${where}`,
    );
    const [cw, ch] = content(vp);
    assert.ok(cw > 0 && ch > 0, `pane content is empty: ${where}`);
    if (!vp.overview) {
      assert.ok(
        vp.ox + vp.viewW <= cw / vp.pixel + EPS && vp.oy + vp.viewH <= ch / vp.pixel + EPS,
        `window sticks out of the pane bitmap: ${where}`,
      );
    }
    const [x0, y0, x1, y1] = [vp.x, vp.y, vp.x + vp.w, vp.y + vp.h];
    assert.ok(
      x0 >= -EPS && y0 >= -EPS && x1 <= l.w + EPS && y1 <= l.h + EPS,
      `pane slot: ${where}`,
    );
    right = Math.max(right, x1);
    bottom = Math.max(bottom, y1);
    boxes.push([x0, y0, x1, y1]);
  }
  for (let i = 0; i < boxes.length; i++) {
    for (let j = i + 1; j < boxes.length; j++) {
      const [ax0, ay0, ax1, ay1] = boxes[i];
      const [bx0, by0, bx1, by1] = boxes[j];
      assert.ok(
        ax1 <= bx0 + EPS || bx1 <= ax0 + EPS || ay1 <= by0 + EPS || by1 <= ay0 + EPS,
        `panes ${i} and ${j} overlap: ${where}`,
      );
    }
  }
  if (tight) {
    assert.ok(Math.abs(right - l.w) < EPS && Math.abs(bottom - l.h) < EPS, `panes fill the layout: ${where}`);
  }
}

test('a lone pane is the whole layout', () => {
  const l = layout(1, 1920, 1080, FACE.none, [], 1, false, false, ...WORLD);
  const vp = l.viewports[0];
  assert.equal(vp.w, VIEW_W);
  assert.equal(vp.h, VIEW_H + VIEW_METER);
  assert.equal(vp.pixel, 1);
  assert.equal(l.w, vp.w);
  assert.equal(l.h, vp.h);
});

test('every window box lays the panes inside the layout', () => {
  for (const [winW, winH] of BOXES) {
    for (const tanks of [1, 3, 9]) {
      for (const zoom of [1, 2, 10]) {
        const where = `${tanks} tanks, zoom ${zoom}, ${winW}x${winH}`;
        check(layout(tanks, winW, winH, FACE.none, [], zoom, false, false, ...WORLD), where);
        check(layout(tanks, winW, winH, FACE.none, [], zoom, true, false, ...WORLD), `overview, ${where}`);
      }
    }
    check(
      layout(2, winW, winH, FACE.none, [true, false], 1, false, false, ...WORLD),
      `mixed panes, ${winW}x${winH}`,
    );
    check(
      layout(5, winW, winH, FACE.none, [true, false, true, false, false], 1, false, false, ...WORLD),
      `mixed five, ${winW}x${winH}`,
    );
    check(layout(2, winW, winH, FACE.none, [], 1, false, false, ...WORLD), `classic, ${winW}x${winH}`, true);
    for (const face of [FACE.stacked, FACE.sides, FACE.ends, FACE.together]) {
      const where = `face ${face}, ${winW}x${winH}`;
      check(layout(2, winW, winH, face, [], 1, false, false, ...WORLD), where, true);
      check(layout(2, winW, winH, face, [], 2, false, false, ...WORLD), `${where}, zoom 2`);
    }
  }
  check(replayLayout(0), 'replay pane', true);
});

test('two local tanks are two classic panes with their DOS windows', () => {
  const l = layout(2, 800, 600, FACE.none, [], 1, false, false, ...WORLD);
  assert.deepEqual([l.w, l.h], [2 * DOS_W, DOS_H]);
  assert.equal(l.viewports.length, 2);
  l.viewports.forEach((vp, tank) => {
    assert.equal(vp.tank, tank);
    assert.equal(vp.rotate, 0);
    assert.deepEqual([vp.x, vp.y, vp.w, vp.h], [tank * DOS_W, 0, DOS_W, DOS_H]);
    assert.deepEqual([vp.ox, vp.oy, vp.pixel], [DOS_X, DOS_Y, 1]);
    assert.deepEqual([vp.viewW, vp.viewH], [VIEW_W, VIEW_H]);
  });
});

test('face-to-face turns each half, and the layout takes the turned footprint', () => {
  const faces = [
    [FACE.sides, [2 * DOS_W, DOS_H], [0, 2]],
    [FACE.together, [2 * DOS_W, DOS_H], [0, 0]],
    [FACE.stacked, [DOS_W, 2 * DOS_H], [0, 2]],
    [FACE.ends, [2 * DOS_H, DOS_W], [1, 3]],
  ];
  for (const [face, size, turns] of faces) {
    const l = layout(2, 800, 600, face, [], 1, false, false, ...WORLD);
    const where = `face ${face}`;
    assert.deepEqual([l.w, l.h], size, where);
    assert.deepEqual(l.viewports.map((vp) => vp.rotate), turns, where);
    check(l, where, true);
  }
});

test('an even grid is one pixel per tile and fits the window', () => {
  for (const [winW, winH] of BOXES) {
    for (const tanks of [1, 3, 5, 9]) {
      const l = layout(tanks, winW, winH, FACE.none, [], 1, false, false, ...WORLD);
      const fit = Math.min(winW / l.w, winH / l.h);
      assert.ok(fit >= 1, `${tanks} panes need magnification ${fit.toFixed(2)} in ${winW}x${winH}`);
      for (const vp of l.viewports) assert.equal(vp.pixel, 1, `${tanks} panes, ${winW}x${winH}`);
    }
  }
});

test('every pane shows the same window, capped to the map', () => {
  for (const zoom of [1, 2, 6, 10]) {
    const l = layout(5, 1920, 1040, FACE.none, [true, false, true, false, false], zoom, false, false, ...WORLD);
    const [first] = l.viewports;
    for (const vp of l.viewports) {
      assert.equal(vp.viewW, first.viewW, `zoom ${zoom}`);
      assert.equal(vp.viewH, first.viewH, `zoom ${zoom}`);
    }
  }
  const out = layout(9, 1920, 1040, FACE.none, [], 10, false, false, ...WORLD);
  assert.equal(out.viewports[0].viewW, 760);
  assert.equal(out.viewports[0].viewH, WORLD[1], 'a zoomed-out pane shows no border past the map');
});

test('whole-number scaling gives every pane whole device pixels per tile', () => {
  for (const [winW, winH] of BOXES) {
    for (const tanks of [1, 2, 3, 5, 9]) {
      const locals = [Array.from({ length: tanks }, (_, i) => i === 0), []];
      for (const zoom of [1, 2, 10]) {
        for (const local of locals) {
          for (const face of [FACE.none, FACE.sides, FACE.ends]) {
            const l = layout(tanks, winW, winH, face, local, zoom, false, true, ...WORLD);
            const fit = Math.min(winW / l.w, winH / l.h);
            const shown = l.q * Math.floor(fit / l.q);
            const where = `${tanks} tanks, face ${face}, zoom ${zoom}, ${winW}x${winH}`;
            if (shown < 1) {
              // No whole scale fits at all; the client falls back to a fractional one.
              assert.ok(fit < l.q, `whole scale ${shown} at ${where}`);
              continue;
            }
            for (const vp of l.viewports) {
              if (vp.overview) continue;
              const pixels = vp.pixel * shown;
              assert.ok(
                Math.abs(pixels - Math.round(pixels)) < 1e-6,
                `pane draws ${pixels} device pixels per tile at ${where}`,
              );
            }
          }
        }
      }
    }
  }
});

test('an online match keeps the local tank larger at every zoom', () => {
  const local = [true, false, true, false, false, false, false, false, false];
  for (const zoom of [1, 2, 6, 10]) {
    const l = layout(9, 1920, 1040, FACE.none, local, zoom, false, false, ...WORLD);
    for (const vp of l.viewports) {
      const mine = local[vp.tank];
      const other = l.viewports.find((pane) => local[pane.tank] !== mine);
      if (mine) {
        assert.ok(vp.pixel > other.pixel, `local pane is not larger at zoom ${zoom}`);
        assert.ok(vp.pixel <= 3, `local pane is more than triple at zoom ${zoom}`);
      }
    }
  }
});

test('the replay pane is a full pane with its meter', () => {
  const replay = replayLayout(0);
  const vp = replay.viewports[0];
  assert.equal(vp.pixel, 1);
  assert.equal(replay.w, vp.viewW);
  assert.equal(vp.w, VIEW_W);
  assert.equal(vp.h, VIEW_H + VIEW_METER);
});

test('an online overview shares the pane grid instead of a strip', () => {
  const local = [true, false, false, false, false, false, false, false, false];
  const plain = layout(9, 1920, 1040, FACE.none, local, 1, false, false, ...WORLD);
  const packed = layout(9, 1920, 1040, FACE.none, local, 1, true, false, ...WORLD);
  check(packed, 'online overview');
  const overview = packed.viewports.find((vp) => vp.overview);
  assert.ok(overview, 'no overview pane');
  const right = Math.max(
    ...packed.viewports.filter((vp) => !vp.overview).map((vp) => vp.x + vp.w),
  );
  assert.ok(overview.x < right, 'the overview is a separate right-hand strip');
  assert.ok(packed.w < plain.w + overview.w, 'the overview widened the layout');
  const zoomed = layout(9, 1920, 1040, FACE.none, local, 10, true, false, ...WORLD);
  const zoomedOverview = zoomed.viewports.find((vp) => vp.overview);
  assert.ok(zoomedOverview.pixel > 1, 'the zoomed-out overview stayed at one pixel per map pixel');
});

test('the live overview joins the classic screen with a gap of its own', () => {
  const gap = 0.5;
  for (const face of [FACE.none, FACE.sides, FACE.stacked, FACE.ends, FACE.together]) {
    const plain = layout(2, 1920, 1040, face, [], 1, false, false, ...WORLD, 0, gap);
    const withMap = layout(2, 1920, 1040, face, [], 1, true, false, ...WORLD, 0, gap);
    const overview = withMap.viewports.find((vp) => vp.overview);
    assert.ok(overview, `no overview at face ${face}`);
    assert.equal(overview.gap, gap, `overview gap at face ${face}`);
    assert.equal(withMap.w, plain.w + overview.w);
    assert.equal(overview.x, plain.w, `overview starts at the classic screen: face ${face}`);
    for (const pane of plain.viewports) assert.equal(pane.gap, 0, `classic pane gap at face ${face}`);
    check(withMap, `classic overview at face ${face}`, false);
  }
});

test('an input strip adds height without changing a pane window', () => {
  assert.equal(replayLayout(0, 5).h, replayLayout(0).h + 5);
  assert.equal(replayLayout(0, 5).viewports[0].h, replayLayout(0).viewports[0].h + 5);
  assert.equal(replayLayout(0, 5).viewports[0].viewH, VIEW_H);
});

test('a pane gap insets every packed view and keeps the classic screen touching', () => {
  const gap = 0.25;
  const lone = layout(1, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD, 0, gap);
  const vp = lone.viewports[0];
  assert.equal(vp.gap, gap);
  assert.deepEqual([vp.x, vp.y], [0, 0]);
  assert.deepEqual(content(vp), [VIEW_W, VIEW_H + VIEW_METER]);
  assert.equal(vp.pixel, 1);
  assert.ok(Math.abs(lone.w - (VIEW_W + 2 * gap)) < EPS);
  assert.ok(Math.abs(lone.h - (VIEW_H + VIEW_METER + 2 * gap)) < EPS);

  const two = layout(1, 1000, 1000, FACE.none, [true, false], 1, false, false, ...WORLD, 0, gap);
  for (const pane of two.viewports) assert.equal(pane.gap, gap);
  check(two, 'packed gap', true);

  // A large pane gets the same gap as a small one, not one scaled by its ratio.
  const mixed = layout(3, 1000, 1000, FACE.none, [true, false, false], 1, false, false, ...WORLD, 0, gap);
  const boxes = mixed.viewports.map((pane) => {
    const [cw, ch] = content(pane);
    return [pane.x + pane.gap, pane.y + pane.gap, pane.x + pane.gap + cw, pane.y + pane.gap + ch];
  });
  let closest = Infinity;
  for (let i = 0; i < boxes.length; i++) {
    for (let j = i + 1; j < boxes.length; j++) {
      const [ax0, ay0, ax1, ay1] = boxes[i];
      const [bx0, by0, bx1, by1] = boxes[j];
      if (Math.min(ax1, bx1) - Math.max(ax0, bx0) > EPS) {
        const d = Math.min(Math.abs(by0 - ay1), Math.abs(ay0 - by1));
        if (d > EPS) closest = Math.min(closest, d);
      }
      if (Math.min(ay1, by1) - Math.max(ay0, by0) > EPS) {
        const d = Math.min(Math.abs(bx0 - ax1), Math.abs(ax0 - bx1));
        if (d > EPS) closest = Math.min(closest, d);
      }
    }
  }
  assert.ok(Math.abs(closest - 2 * gap) < EPS, `neighbour gap is ${closest}, expected ${2 * gap}`);

  const replay = replayLayout(0, 0, gap);
  assert.equal(replay.viewports[0].gap, gap);
  assert.deepEqual([replay.viewports[0].x, replay.viewports[0].y], [0, 0]);
  assert.deepEqual(content(replay.viewports[0]), [VIEW_W, VIEW_H + VIEW_METER]);
  assert.ok(Math.abs(replay.w - (VIEW_W + 2 * gap)) < EPS);
  assert.ok(Math.abs(replay.h - (VIEW_H + VIEW_METER + 2 * gap)) < EPS);

  const classic = layout(2, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD, 0, gap);
  assert.deepEqual(classic.viewports.map((pane) => pane.gap), [0, 0]);
  assert.deepEqual(
    classic.viewports.map((pane) => [pane.x, pane.y, pane.w, pane.h]),
    [
      [0, 0, 80, 100],
      [80, 0, 80, 100],
    ],
  );
});

test('a packed pane keeps one pixel per tile inside its gap', () => {
  for (const [winW, winH] of BOXES) {
    for (const tanks of [1, 3, 5, 9]) {
      const local = Array.from({ length: tanks }, (_, i) => i === 0);
      for (const gap of [0.1, 0.25, 1]) {
        const l = layout(tanks, winW, winH, FACE.none, local, 1, false, false, ...WORLD, 0, gap);
        for (const pane of l.viewports) {
          if (pane.overview) continue;
          const [cw] = content(pane);
          assert.ok(
            Math.abs(cw / pane.pixel - pane.viewW) < EPS,
            `pane content is ${cw / pane.pixel} tiles wide at ${tanks} tanks, gap ${gap}`,
          );
        }
        check(l, `${tanks} tanks, gap ${gap}, ${winW}x${winH}`);
      }
    }
  }
});

function bitmapOf(l, vp, shown) {
  return bitmapSize(vp, l.compact, shown);
}

/// The rectangle a placed canvas covers on the device grid, turning it back
/// upright when the view is rotated.
function visual(p, rotate) {
  const width = rotate & 1 ? p.height : p.width;
  const height = rotate & 1 ? p.width : p.height;
  return [p.left + (p.width - width) / 2, p.top + (p.height - height) / 2, width, height];
}

function adjacent(a, b) {
  const across = Math.abs(Math.min(a.x + a.w, b.x + b.w) - Math.max(a.x, b.x));
  const down = Math.abs(Math.min(a.y + a.h, b.y + b.h) - Math.max(a.y, b.y));
  const left = Math.abs(a.x + a.w - b.x) < EPS || Math.abs(b.x + b.w - a.x) < EPS;
  const above = Math.abs(a.y + a.h - b.y) < EPS || Math.abs(b.y + b.h - a.y) < EPS;
  return (left && down > EPS) || (above && across > EPS);
}

test('a view is placed inside its slot and never overlaps its neighbour', () => {
  for (const [winW, winH] of BOXES) {
    for (const tanks of [1, 3, 9]) {
      const local = Array.from({ length: tanks }, (_, i) => i === 0);
      for (const integer of [true, false]) {
        const l = layout(tanks, winW, winH, FACE.none, local, 1, false, integer, ...WORLD);
        const fit = Math.min(winW / l.w, winH / l.h);
        const wholeScale = l.q * Math.floor(fit / l.q);
        const whole = integer && wholeScale >= 1;
        const shown = whole ? wholeScale : fit;
        const where = `${tanks} tanks, ${winW}x${winH}, whole ${whole}`;
        const rects = [];
        for (const vp of l.viewports) {
          const bitmap = bitmapOf(l, vp, shown);
          const p = viewPlacement(vp, bitmap, shown, whole);
          const [x0, y0] = [Math.round(vp.x * shown), Math.round(vp.y * shown)];
          const [x1, y1] = [Math.round((vp.x + vp.w) * shown), Math.round((vp.y + vp.h) * shown)];
          const [vx, vy, vw, vh] = visual(p, vp.rotate);
          assert.ok(
            vx >= x0 - EPS && vy >= y0 - EPS && vx + vw <= x1 + EPS && vy + vh <= y1 + EPS,
            `view leaves its slot at ${where}`,
          );
          if (whole) {
            const across = vp.rotate & 1 ? 1 : 0;
            assert.equal(vw % bitmap[across], 0, `whole pixels across at ${where}`);
            assert.equal(vh % bitmap[1 - across], 0, `whole pixels down at ${where}`);
            assert.equal(vw / bitmap[across], vh / bitmap[1 - across], `square bitmap pixels at ${where}`);
          }
          rects.push([vx, vy, vx + vw, vy + vh]);
        }
        for (let i = 0; i < rects.length; i++) {
          for (let j = i + 1; j < rects.length; j++) {
            const [ax0, ay0, ax1, ay1] = rects[i];
            const [bx0, by0, bx1, by1] = rects[j];
            assert.ok(
              ax1 <= bx0 + EPS || bx1 <= ax0 + EPS || ay1 <= by0 + EPS || by1 <= ay0 + EPS,
              `views ${i} and ${j} overlap at ${where}`,
            );
          }
        }
      }
    }
  }
});

test('a one device pixel gap insets every packed view and never the classic halves', () => {
  const win = [1000, 1000];
  const plain = layout(2, ...win, FACE.none, [true, false], 1, false, false, ...WORLD);
  const shown = Math.min(win[0] / plain.w, win[1] / plain.h);
  const gap = 1 / shown;
  const packed = layout(2, ...win, FACE.none, [true, false], 1, false, false, ...WORLD, 0, gap);
  for (const vp of packed.viewports) {
    const p = viewPlacement(vp, bitmapOf(packed, vp, shown), shown, false);
    const [vx, vy, vw, vh] = visual(p, vp.rotate);
    assert.equal(Math.round(vx - Math.round(vp.x * shown)), 1, 'one device pixel of gap on the left');
    assert.equal(Math.round(Math.round((vp.x + vp.w) * shown) - (vx + vw)), 1, 'one device pixel on the right');
    assert.equal(Math.round(vy - Math.round(vp.y * shown)), 1, 'one device pixel of gap above');
    assert.equal(Math.round(Math.round((vp.y + vp.h) * shown) - (vy + vh)), 1, 'one device pixel below');
  }

  const classic = layout(2, ...win, FACE.none, [], 1, false, false, ...WORLD, 0, gap);
  const halves = classic.viewports.map((vp) => visual(viewPlacement(vp, bitmapOf(classic, vp, shown), shown, false), vp.rotate));
  assert.equal(halves[0][2], halves[1][0], 'the classic halves touch');
});

test('the classic pane keeps the DOS screen four pixels per DOS pixel', () => {
  const classic = layout(2, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD);
  assert.equal(classic.compact, false);
  for (const vp of classic.viewports) {
    assert.deepEqual(bitmapSize(vp, classic.compact, 6), [DOS_W * DOS_SCALE, DOS_H * DOS_SCALE]);
    assert.deepEqual(bitmapSize(vp, classic.compact, 3), [DOS_W * 3, DOS_H * 3]);
    assert.deepEqual(bitmapSize(vp, classic.compact, 0.5), [DOS_W, DOS_H]);
  }
});

test('a packed pane is one bitmap pixel per tile', () => {
  const packed = layout(3, 1000, 1000, FACE.none, [true, false, false], 1, false, false, ...WORLD);
  for (const vp of packed.viewports) {
    assert.deepEqual(bitmapSize(vp, packed.compact, 4), [vp.viewW, vp.viewH + VIEW_METER]);
  }
});

test('a view can ask for a finer bitmap than one pixel per tile', () => {
  const packed = layout(3, 1000, 1000, FACE.none, [true, false, false], 1, false, false, ...WORLD);
  const vp = packed.viewports.find((pane) => pane.pixel === 1);
  assert.deepEqual(bitmapSize(vp, packed.compact, 4, 3), [vp.viewW * 3, (vp.viewH + VIEW_METER) * 3]);
  // Never finer than the view is shown at.
  assert.deepEqual(bitmapSize(vp, packed.compact, 1, 3), [vp.viewW, vp.viewH + VIEW_METER]);
  assert.deepEqual(bitmapSize(vp, packed.compact, 2, 4), [vp.viewW * 2, (vp.viewH + VIEW_METER) * 2]);

  // The classic screen keeps its own four pixels per DOS pixel, and can go finer.
  const classic = layout(2, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD);
  const half = classic.viewports[0];
  assert.deepEqual(bitmapSize(half, classic.compact, 6, 3), [DOS_W * DOS_SCALE, DOS_H * DOS_SCALE]);
  assert.deepEqual(bitmapSize(half, classic.compact, 8, 8), [DOS_W * 8, DOS_H * 8]);
});

test('a view shown below one device pixel per unit keeps its device gap', () => {
  const l = layout(1, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD, 0, 4);
  const vp = l.viewports[0];
  const p = viewPlacement(vp, bitmapOf(l, vp, 0.25), 0.25, false);
  assert.deepEqual([p.left, p.top], [1, 1], 'one device pixel of gap at a quarter scale');
});

test('a replay input strip keeps every classic face inside its layout', () => {
  for (const face of [FACE.none, FACE.stacked, FACE.sides, FACE.ends, FACE.together]) {
    const l = layout(2, 1000, 1000, face, [], 1, false, false, ...WORLD, 5);
    const where = `face ${face} with an input strip`;
    check(l, where, true);
    assert.ok(adjacent(l.viewports[0], l.viewports[1]), `the classic halves do not touch: ${where}`);
  }
});

test('a turned view is placed inside its slot and shares its neighbour edge', () => {
  for (const [winW, winH] of BOXES) {
    const l = layout(2, winW, winH, FACE.ends, [], 1, false, true, ...WORLD);
    assert.deepEqual(l.viewports.map((vp) => vp.rotate), [1, 3]);
    const fit = Math.min(winW / l.w, winH / l.h);
    const shown = l.q * Math.floor(fit / l.q);
    assert.ok(shown >= 1);
    const where = `${winW}x${winH}`;
    const rects = [];
    for (const vp of l.viewports) {
      const p = viewPlacement(vp, bitmapOf(l, vp, shown), shown, true);
      const [vx, vy, vw, vh] = visual(p, vp.rotate);
      const x0 = Math.round(vp.x * shown);
      const y0 = Math.round(vp.y * shown);
      const x1 = Math.round((vp.x + vp.w) * shown);
      const y1 = Math.round((vp.y + vp.h) * shown);
      assert.ok(
        vx >= x0 - EPS && vy >= y0 - EPS && vx + vw <= x1 + EPS && vy + vh <= y1 + EPS,
        `turned view leaves its slot at ${where}`,
      );
      rects.push({ x: vx, y: vy, w: vw, h: vh });
    }
    assert.ok(adjacent(rects[0], rects[1]), `turned halves do not touch at ${where}`);
  }
});

test('a classic replay pane keeps its four-pixel bitmap beside its half', () => {
  const shown = 6;
  const l = layout(2, 1000, 1000, FACE.none, [], 1, false, false, ...WORLD, 5);
  const tall = l.viewports[0].h;
  const rects = [];
  for (const vp of l.viewports) {
    const bitmap = bitmapOf(l, vp, shown);
    assert.deepEqual(bitmap, [DOS_W * DOS_SCALE, tall * DOS_SCALE]);
    const p = viewPlacement(vp, bitmap, shown, false);
    const [vx, vy, vw, vh] = visual(p, vp.rotate);
    assert.deepEqual([vx, vy, vw, vh], [vp.x * shown, vp.y * shown, vp.w * shown, vp.h * shown]);
    rects.push({ x: vx, y: vy, w: vw, h: vh });
  }
  assert.ok(adjacent(rects[0], rects[1]), 'the classic replay halves do not touch');
});
