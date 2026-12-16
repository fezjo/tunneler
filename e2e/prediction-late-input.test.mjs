// A turn that reaches the server a tick or more late must keep the predicted
// facing. Replacing the pending turn with the server's stale button makes the
// drawn tank flash back to the old facing and then turn again.

import { openRoom, roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'LATEINPUT';

await runTest('a late turn does not flash the predicted facing back', async ({ url, page }) => {
  const host = await page();
  const guest = await page();
  await openRoom(host, url, ROOM);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });

  await host.evaluate(() => window.__setup?.({ emptyMap: true }));
  await host.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  await host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]')
    .check();
  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const p of [host, guest]) await p.waitForFunction(tickAtLeast, 60, { timeout: 30000 });
  await sleep(500);

  // Face up, then delay the next outgoing input while the prediction lead is
  // still at its floor, so the server applies the turn several ticks late.
  await guest.keyboard.down('ArrowUp');
  await sleep(600);
  await guest.keyboard.up('ArrowUp');
  await sleep(600);
  await guest.evaluate(() => {
    window.__facing = [];
    window.__facingOn = true;
    const frame = () => {
      const info = window.__prediction?.();
      const predicted = info?.predicted?.[0]?.[window.__wire.dir];
      if (predicted !== undefined && window.__facing.at(-1) !== predicted) {
        window.__facing.push(predicted);
      }
      if (window.__facingOn) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  await guest.evaluate(() =>
    window.__setup?.({
      shape: { enabled: true, latency: 1000, jitter: 0, spike: 0, every: 0 },
    }),
  );
  await guest.keyboard.down('ArrowLeft');
  await sleep(2500);
  await guest.keyboard.up('ArrowLeft');
  await sleep(500);

  const facing = await guest.evaluate(() => {
    window.__facingOn = false;
    return window.__facing;
  });
  const turned = facing.indexOf(6);
  if (turned < 0) throw new Error('the predicted tank never turned left');
  if (facing.indexOf(0, turned) >= 0) {
    throw new Error(`the predicted facing flashed back to up: ${facing.join(' -> ')}`);
  }
});
