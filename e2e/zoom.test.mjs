import assert from 'node:assert/strict';
import { PROBOJ_UI, runTest } from './harness.mjs';

const SHAPES = [
  [1920, 1080],
  [1024, 768],
  [1080, 1920],
  [2560, 1080],
  [1000, 1000],
];

const measure = (p) =>
  p.evaluate(async () => {
    const frame = document.getElementById('frame');
    await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    const panes = [...document.querySelectorAll('.panes canvas')].filter(
      (canvas) => canvas.offsetParent !== null,
    );
    const fb = panes.reduce((best, c) => [Math.max(best[0], c.width), Math.max(best[1], c.height)], [0, 0]);
    return {
      box: [Math.round(innerWidth * devicePixelRatio), Math.round(innerHeight * devicePixelRatio)],
      window: [innerWidth, innerHeight - document.getElementById('status').offsetHeight - 8],
      css: [frame.clientWidth, frame.clientHeight],
      fb,
    };
  });

function check(shot, where) {
  assert.ok(
    shot.fb[0] <= shot.box[0] && shot.fb[1] <= shot.box[1],
    `${where}: view bitmap ${shot.fb} is larger than the screen ${shot.box}`,
  );
  assert.ok(
    shot.css[0] <= shot.window[0] + 1 && shot.css[1] <= shot.window[1] + 1,
    `${where}: canvas ${shot.css} overflows the window ${shot.window}`,
  );
  assert.ok(
    shot.css[0] >= shot.window[0] - 1 || shot.css[1] >= shot.window[1] - 1,
    `${where}: canvas ${shot.css} leaves the window ${shot.window} unused`,
  );
}

await runTest(
  'the panes fill the window in every screen shape, and ten times zoom stays inside it',
  async ({ url, page }) => {
    const p = await page();
    await p.addInitScript(PROBOJ_UI);
    await p.goto(`${url}/?touch=0&seed=7`);
    for (let attempt = 0; attempt < 100; attempt++) {
      if (await p.evaluate(() => !document.querySelector('#lobby').hidden)) break;
      await p.click('#menu-play');
      await p.waitForTimeout(100);
    }
    await p.click('#lobby-mode-local');
    await p.waitForSelector('#lobby-start', { state: 'visible' });
    for (let i = 0; i < 10; i++) {
      const more = p.getByTitle('More local human');
      if (!(await more.isEnabled())) break;
      await more.click();
      await p.waitForTimeout(50);
    }
    await p.click('#lobby-start');
    await p.waitForFunction(() => document.getElementById('status').textContent.includes('round'), null, {
      timeout: 20000,
    });

    for (const [width, height] of SHAPES) {
      await p.setViewportSize({ width, height });
      await p.waitForTimeout(300);
      check(await measure(p), `${width}x${height}`);
    }

    await p.setViewportSize({ width: 1920, height: 1080 });
    await p.waitForTimeout(300);
    const before = await measure(p);
    await p.keyboard.press('Backquote');
    await p.fill('#palette-input', 'zoom factor');
    await p.locator('#palette-list li', { hasText: 'Zoom factor' }).click();
    await p.fill('#palette-input', '10');
    await p.press('#palette-input', 'Enter');
    await p.keyboard.press('Backquote');
    await p.fill('#palette-input', 'zoom out panes');
    await p.locator('#palette-list li', { hasText: 'Zoom out panes' }).click();
    await p.keyboard.press('Escape');
    await p.waitForTimeout(300);

    const ms = await p.evaluate(async () => {
      await new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(resolve)));
      const t0 = performance.now();
      await new Promise((resolve) => {
        let n = 0;
        const frame = () => (++n < 120 ? requestAnimationFrame(frame) : resolve());
        requestAnimationFrame(frame);
      });
      return (performance.now() - t0) / 120;
    });
    const zoomed = await measure(p);
    check(zoomed, 'zoom 10');
    assert.ok(
      zoomed.fb[0] > before.fb[0] * 2 && zoomed.fb[1] > before.fb[1] * 2,
      `the zoom did not take effect: ${before.fb} then ${zoomed.fb}`,
    );
    assert.ok(ms <= 100, `${ms.toFixed(1)} ms per frame at nine panes and ten times zoom`);

    const cdp = await p.context().newCDPSession(p);
    await cdp.send('Emulation.setDeviceMetricsOverride', {
      width: 1280,
      height: 720,
      deviceScaleFactor: 1.25,
      mobile: false,
    });
    await p.waitForTimeout(400);
    check(await measure(p), '1280x720 at dpr 1.25');
  },
  { context: { viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 } },
);
