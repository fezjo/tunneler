import assert from 'node:assert/strict';
import { runTest } from './harness.mjs';

await runTest(
  'PROBOJ settings apply defaults and run a bound prompt cheat',
  async ({ url, page }) => {
    const p = await page();
    await p.goto(`${url}/?proboj=1&seed=7`);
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

    await p.keyboard.press('Escape');
    await p.locator('#pause-options').click();
    await p.locator('#options-proboj').waitFor({ state: 'visible', timeout: 5000 });
    assert.equal(await p.locator('.cheat-keys h3').textContent(), 'CHEAT KEYBOARD SHORTCUTS');
    assert.equal(
      await p.locator('.cheat-key-head').textContent(),
      'keyactionvalue (optional)',
    );

    assert.equal(await p.locator('#options-proboj label', { hasText: 'show bot plans' }).locator('input').isChecked(), true);
    assert.equal(await p.locator('#options-proboj label', { hasText: 'show ticks' }).locator('input').isChecked(), true);
    await p.locator('#options-proboj label', { hasText: 'live map pane' }).locator('input').check();

    await p.locator('.cheat-key-add').click();
    await p.locator('#palette-list li', { hasText: 'Set speed' }).first().click();
    assert.equal(await p.locator('.cheat-keys').count(), 1, 'the shortcut table was duplicated');
    const speed = p.locator('.cheat-key-row', { hasText: 'Set speed' });
    await speed.locator('.bind-key').click();
    await p.keyboard.press('q');
    await speed.locator('input').fill('2');
    assert.equal(await p.locator('.cheat-keys').count(), 1, 'the shortcut table was duplicated');

    const saved = await p.evaluate(() => JSON.parse(localStorage.getItem('tunneler.settings')));
    assert.equal(saved.options.probojShowTicks, true);
    assert.equal(saved.options.probojMapPane, true);
    assert.equal(saved.cheatKeys[0].code, 'KeyR');
    assert.equal(saved.cheatKeys[0].target, 'match:restart');
    assert.equal(saved.cheatKeys[1].code, 'KeyP');
    assert.equal(saved.cheatKeys[1].target, 'match:pause');
    assert.equal(saved.cheatKeys[2].code, 'BracketLeft');
    assert.equal(saved.cheatKeys[3].code, 'BracketRight');
    assert.equal(saved.cheatKeys[8].code, 'KeyQ');
    assert.equal(saved.cheatKeys[8].value, '2');

    await p.locator('#options-close').click();
    await p.locator('#pause-resume').click();
    await p.waitForFunction(() => document.querySelector('#status').textContent.includes('tick'));

    const beforePause = await p.evaluate(() => window.__tick);
    await p.keyboard.press('p');
    await p.waitForTimeout(250);
    const pausedAt = await p.evaluate(() => window.__tick);
    assert.ok(pausedAt - beforePause < 5, `P did not pause: ${beforePause}->${pausedAt}`);
    assert.equal(await p.locator('#pause').isVisible(), false, 'P opened the pause menu');
    await p.keyboard.press('p');
    await p.waitForFunction((tick) => window.__tick > tick + 5, pausedAt, { timeout: 5000 });

    await p.keyboard.press('q');
    await p.keyboard.press('Backquote');
    await p.locator('#palette-input').fill('set speed');
    const value = await p
      .locator('#palette-list li', { hasText: 'Set speed' })
      .first()
      .locator('.value')
      .textContent();
    assert.equal(value?.trim(), '2x');
  },
  { chromiumArgs: ['--disable-dev-shm-usage'] },
);
