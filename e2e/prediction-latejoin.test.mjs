// A client joining a running match must follow the room's prediction option as
// soon as it has a game, not its own default until something else arrives.

import { openRoom, roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'LATEJOIN';

await runTest('a late joiner follows the room prediction at once', async ({ url, page }) => {
  const host = await page();
  await openRoom(host, url, ROOM);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });

  await host.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  const box = host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]');
  if (!(await box.isChecked())) {
    throw new Error('the room does not start with the prediction a joiner defaults to');
  }
  await box.uncheck();
  await sleep(500);
  if (await box.isChecked()) throw new Error('the host did not switch prediction off');

  const ready = await page();
  await ready.goto(`${url}/?room=${ROOM}`);
  await ready.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
  await ready.locator('#lobby-ready').click();
  await host.locator('#lobby-ready').click();
  for (const p of [host, ready]) await p.waitForFunction(tickAtLeast, 40, { timeout: 30000 });
  await sleep(4000);

  const guest = await page();
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.waitForFunction(() => (window.__prediction?.()?.tick ?? 0) > 0, null, {
    timeout: 20000,
  });
  const started = await guest.evaluate(() => window.__tick);
  for (const end = Date.now() + 1500; Date.now() < end; ) {
    const info = await guest.evaluate(() => window.__prediction());
    if (info.predictedTick != null) {
      throw new Error(`the joining client predicted at tick ${info.tick} in a room that has it off`);
    }
    await sleep(50);
  }
  if ((await guest.evaluate(() => window.__tick)) <= started) {
    throw new Error('the joining client did not run the match');
  }
});
