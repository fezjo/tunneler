import assert from 'node:assert/strict';
import { runTest } from './harness.mjs';

const tickOf = (page) => page.evaluate(() => window.__tick);

await runTest(
  'a touch device opens the cheat palette from the pause menu and returns to the match',
  async ({ url, page }) => {
    const p = await page();
    await p.goto(`${url}/?touch=1&seed=7`);
    await p.waitForFunction(
      () => {
        if (!window.__tick || window.__tick <= 40) {
          if (!document.querySelector('#menu').hidden) document.querySelector('#menu-classic').click();
          return false;
        }
        return true;
      },
      null,
      { timeout: 30000 },
    );

    await p.locator('#pause-button').tap();
    await p.locator('#pause').waitFor({ state: 'visible', timeout: 5000 });
    await p.locator('#pause-cheats').tap();
    await p.locator('#palette-list li').first().waitFor({ state: 'visible', timeout: 5000 });
    assert.equal(await p.locator('#pause').isVisible(), false);
    const openAt = await tickOf(p);
    await p.waitForTimeout(400);
    assert.equal(await tickOf(p), openAt, 'the match ran behind the open palette');

    await p.locator('#palette').tap({ position: { x: 20, y: 760 } });
    await p.locator('#palette').waitFor({ state: 'hidden', timeout: 5000 });
    const closedAt = await tickOf(p);
    await p.waitForFunction((before) => window.__tick > before, closedAt, { timeout: 10000 });
  },
  {
    context: {
      viewport: { width: 390, height: 844 },
      deviceScaleFactor: 3,
      isMobile: true,
      hasTouch: true,
    },
  },
);
