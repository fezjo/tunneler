// Prediction runs the local tank ahead of the stream but must leave the
// confirmed sim, and so every other client's hashes, untouched.

import { roomIs, openRoom, readHashes, roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'PREDICT';

await runTest('a predicted local tank leaves the confirmed sim alone', async ({ url, page }) => {
  const host = await page();
  const guest = await page();
  await openRoom(host, url, ROOM);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await host.waitForFunction(roomIs, 'server', { timeout: 5000 });
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });

  await host.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  const box = host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]');
  await box.check();

  await guest.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  const guestBox = guest
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]');
  let adopted = false;
  for (let i = 0; i < 100 && !adopted; i++) {
    adopted = await guestBox.isChecked();
    if (!adopted) await sleep(50);
  }
  if (!adopted) throw new Error('the guest did not adopt the host prediction option');

  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const p of [host, guest]) await p.waitForFunction(tickAtLeast, 60, { timeout: 30000 });

  await guest.keyboard.down('ArrowRight');
  let ahead = null;
  let moved = null;
  for (let i = 0; i < 120 && (ahead === null || moved === null); i++) {
    const info = await guest.evaluate(() => window.__prediction?.() ?? null);
    if (info?.predictedTick != null && info.predictedTick > info.tick) ahead = info;
    const [c] = info?.confirmed ?? [];
    const [p] = info?.predicted ?? [];
    if (c && p && (c[0] !== p[0] || c[1] !== p[1])) moved = info;
    await sleep(15);
  }
  await guest.keyboard.up('ArrowRight');

  if (ahead === null) throw new Error('prediction never ran ahead of the confirmed tick');
  if (moved === null) throw new Error('the drawn tank never left the confirmed tank');

  await sleep(1500);
  const a = await readHashes(host);
  const b = await readHashes(guest);
  const common = Object.keys(a).filter((tick) => tick in b);
  if (common.length === 0) throw new Error('the two clients hashed no common tick');
  for (const tick of common) {
    if (a[tick] !== b[tick]) throw new Error(`the confirmed sims differ at tick ${tick}`);
  }
});
