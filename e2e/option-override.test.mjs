// A client's own override must beat the room option for that client only, and
// must not change what the room or the host is using.

import { openRoom, roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'OVERRIDE';

const predicts = (page) =>
  page.evaluate(() => window.__rules().predictLocal);

await runTest('a client override beats the room option without changing it', async ({ url, page }) => {
  const host = await page();
  const guest = await page();
  await openRoom(host, url, ROOM);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });

  await host.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  await host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]')
    .check();
  await sleep(500);

  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const p of [host, guest]) await p.waitForFunction(tickAtLeast, 60, { timeout: 30000 });

  if (!(await predicts(host))) throw new Error('the host does not have the room prediction on');
  if (!(await predicts(guest))) throw new Error('the guest did not adopt the room prediction');

  await guest.keyboard.press('Backquote');
  await guest.locator('#palette-list li').first().waitFor({ state: 'visible', timeout: 5000 });
  await guest.locator('#palette-input').fill('prediction');
  await guest.locator('#palette-list li', { hasText: 'Prediction' }).first().click();
  await guest.locator('#palette-list li', { hasText: 'Client' }).click();
  await guest.locator('#palette-list li', { hasText: 'off' }).click();
  await sleep(300);

  if (await predicts(guest)) throw new Error('the guest override did not turn prediction off');
  if (!(await predicts(host))) throw new Error('the guest override changed the room option');
  const info = await guest.evaluate(() => window.__prediction?.() ?? null);
  if (info?.predictedTick != null) throw new Error('the guest kept predicting after the override');

  await guest.keyboard.press('Backquote');
  const recent = guest.locator('#palette-list li').first();
  const recentValue = await recent.locator('.value').textContent();
  if (recentValue?.trim() !== 'off') {
    throw new Error(`the recent shortcut is not the client setting: ${recentValue}`);
  }
  await guest.locator('#palette-list li').first().click();
  const choices = await guest.locator('#palette-list li').allTextContents();
  for (const name of ['follow the room', 'on', 'off']) {
    if (!choices.some((text) => text.includes(name))) {
      throw new Error(`the recent shortcut lost the ${name} choice: ${choices.join(' | ')}`);
    }
  }
  await guest.keyboard.press('Escape');
  await guest.keyboard.press('Escape');
});
