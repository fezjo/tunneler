// The exact reported case: the client's own tank, delay mode, latency turned
// on during the match, then direction changes. It reads the predicted sim, not
// the renderer.

import { roomIs, roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const DIRECTIONS = [
  { key: 'ArrowRight', dir: 2, axis: 'x', sign: 1 },
  { key: 'ArrowLeft', dir: 6, axis: 'x', sign: -1 },
  { key: 'ArrowDown', dir: 4, axis: 'y', sign: 1 },
  { key: 'ArrowUp', dir: 0, axis: 'y', sign: -1 },
];

async function openPalette(page) {
  await page.keyboard.press('Backquote');
  await page.locator('#palette-list li').first().waitFor({ state: 'visible', timeout: 5000 });
}

async function pick(page, text) {
  await page.locator('#palette-input').fill(text);
  await page.locator('#palette-list li', { hasText: text }).first().click();
}

async function setNetValue(page, title, value) {
  await page.locator('#palette-input').fill(title);
  await page
    .locator('#palette-list li', { hasText: 'Net' })
    .filter({ hasText: title })
    .first()
    .click();
  await page.locator('#palette-input').fill(String(value));
  await page.locator('#palette-input').press('Enter');
}

async function closePalette(page) {
  await page.keyboard.press('Backquote');
  await page.locator('#palette').waitFor({ state: 'hidden', timeout: 5000 });
  await page.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });
}

async function chooseLanes(page) {
  const runs = await page.evaluate((keys) => {
    const predicted = window.__prediction?.()?.predicted?.[0];
    const game = window.__confirmed();
    if (!predicted || !game) return null;
    const wire = window.__wire;
    const solid = (code) => wire.solid.includes(code);
    const read = (x, y, w, h) => game.terrain_region(x, y, w, h);
    const span = 40;
    const horizontal = (bytes, fromEnd) => {
      for (let run = 0; run < span; run++) {
        const column = fromEnd ? span - 1 - run : run;
        for (let row = 0; row < 7; row++) {
          if (solid(bytes[row * span + column])) return run;
        }
      }
      return span;
    };
    const vertical = (bytes, fromEnd) => {
      for (let run = 0; run < span; run++) {
        const row = fromEnd ? span - 1 - run : run;
        for (let column = 0; column < 7; column++) {
          if (solid(bytes[row * 7 + column])) return run;
        }
      }
      return span;
    };
    const x = Math.round(predicted[wire.x]);
    const y = Math.round(predicted[wire.y]);
    const result = {};
    result[keys[0]] = horizontal(read(x + 1, y - 3, span, 7), false);
    result[keys[1]] = horizontal(read(x - span, y - 3, span, 7), true);
    result[keys[2]] = vertical(read(x - 3, y + 1, 7, span), false);
    result[keys[3]] = vertical(read(x - 3, y - span, 7, span), true);
    return result;
  }, DIRECTIONS.map((direction) => direction.key));
  if (runs === null) throw new Error('the tank has no terrain');
  const sorted = DIRECTIONS.map((direction) => ({ ...direction, run: runs[direction.key] })).sort(
    (a, b) => b.run - a.run,
  );
  const first = sorted.find((direction) => direction.run >= 8);
  const second = sorted.find(
    (direction) => direction.run >= 8 && direction.axis !== first?.axis,
  );
  if (first === undefined || second === undefined) throw new Error('no pair of open lanes');
  return [first, second];
}

await runTest('a predicted client tank follows every change at 100 ms', async ({ url, page }) => {
  const room = 'FLIP100';
  const host = await page();
  const guest = await page();
  await host.goto(`${url}/?room=${room}&debug=1`);
  await host.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await host.waitForFunction(roomIs, 'server', { timeout: 5000 });
  await guest.goto(`${url}/?room=${room}&debug=1`);
  await guest.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const side of [host, guest]) {
    await side.waitForFunction(tickAtLeast, 60, { timeout: 30000 });
  }

  await openPalette(host);
  await pick(host, 'Clear all dirt');
  await host.locator('#palette').waitFor({ state: 'hidden', timeout: 5000 });
  await host.evaluate(() => {
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  });

  await guest.evaluate(() => window.__setup?.({ predict: 'on' }));

  await openPalette(guest);
  await pick(guest, 'Simulate conditions');
  await setNetValue(guest, 'Latency', 100);
  await setNetValue(guest, 'Jitter', 0);
  await closePalette(guest);
  const net = await guest.evaluate(() => window.__netShape?.() ?? null);
  if (!net?.enabled || net.latency !== 100 || net.jitter !== 0) {
    throw new Error(`network conditions did not apply: ${JSON.stringify(net)}`);
  }
  const info = await guest.evaluate(() => window.__prediction?.() ?? null);
  if (info?.predicting !== true) throw new Error('the guest did not turn prediction on');

  const [first, second] = await chooseLanes(guest);
  const keys = Array.from({ length: 8 }, (_, i) => (i % 2 === 0 ? first : second));

  await guest.evaluate(() => {
    window.__flipSamples = [];
    window.__flipSampling = true;
    const frame = () => {
      if (!window.__flipSampling) return;
      const info = window.__prediction?.();
      const tank = info?.predicted?.[0];
      if (tank) window.__flipSamples.push({ at: performance.now(), dir: tank[window.__wire.dir] });
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });

  const changes = [];
  for (const direction of keys) {
    changes.push(await guest.evaluate(() => performance.now()));
    await guest.keyboard.down(direction.key);
    await sleep(150);
    await guest.keyboard.up(direction.key);
    await sleep(80);
  }
  await sleep(100);
  const samples = await guest.evaluate(() => {
    window.__flipSampling = false;
    return window.__flipSamples;
  });

  for (let i = 0; i < keys.length; i++) {
    const start = changes[i];
    const end = i + 1 < changes.length ? changes[i + 1] : Infinity;
    const segment = samples.filter((sample) => sample.at >= start && sample.at < end);
    const turned = segment.find((sample) => sample.dir === keys[i].dir);
    if (turned === undefined) {
      throw new Error(`the client never turned ${keys[i].key} (segment ${i})`);
    }
    const after = segment.filter((sample) => sample.at >= turned.at);
    const dirs = new Set(after.map((sample) => sample.dir));
    if (dirs.size > 1) {
      throw new Error(
        `the client flipped ${[...dirs].join(',')} after turning ${keys[i].key} (segment ${i})`,
      );
    }
  }
  await host.context().close();
  await guest.context().close();
});
