// Every alive tank must be drawn on a tile that is clear in the same game whose
// terrain is drawn. A remote tank drawn from a different tick can float over
// dirt that its own game has not cleared yet.

import assert from 'node:assert/strict';
import { roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'TERRAIN';

await runTest('no tank is drawn floating in solid terrain', async ({ url, page }) => {
  const host = await page();
  const guest = await page();
  await host.goto(`${url}/?room=${ROOM}&debug=1`);
  await host.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });

  await host.evaluate(() =>
    window.__setup({ predict: 'off', shape: { latency: 0, jitter: 0, spike: 0 } }),
  );
  await guest.evaluate(() =>
    window.__setup({ predict: 'on', shape: { latency: 30, jitter: 0, spike: 0 } }),
  );
  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const side of [host, guest]) {
    await side.waitForFunction(tickAtLeast, 60, { timeout: 30000 });
  }
  await guest.waitForFunction(() => window.__prediction?.()?.predicted?.[0] != null, {
    timeout: 10000,
  });

  await guest.evaluate(() => {
    window.__floats = [];
    window.__cameras = [];
    window.__watchFloats = true;
  });

  for (const key of ['ArrowRight', 'ArrowUp', 'ArrowLeft', 'ArrowDown', 'ArrowRight']) {
    await host.keyboard.down(key);
    await sleep(700);
    await host.keyboard.up(key);
    await sleep(200);
  }
  await sleep(500);

  const { floats, cameras } = await guest.evaluate(() => {
    window.__watchFloats = false;
    return { floats: window.__floats ?? [], cameras: window.__cameras ?? [] };
  });
  assert.deepEqual(
    floats,
    [],
    `tanks drawn floating in solid terrain: ${JSON.stringify(floats[0])}`,
  );
  assert.ok(cameras.length > 0, 'the renderer never recorded a camera');
  for (const camera of cameras) {
    assert.ok(
      Number.isInteger(camera.x) && Number.isInteger(camera.y),
      `fractional camera ${JSON.stringify(camera)}`,
    );
  }
  await host.context().close();
  await guest.context().close();
});
