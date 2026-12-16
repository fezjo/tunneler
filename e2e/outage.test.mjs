// Every page loses the server for twelve seconds in the middle of a match. The
// client must keep retrying across the outage, reattach to the same seats, and
// resume the match in step instead of freezing or returning to the menu. A
// movement key held throughout must reach the server again after the rejoin.

import { readHashes, runTest, sleep, tickAtLeast } from './harness.mjs';
import { outageProxy } from './outage.mjs';
import { serverRoom } from './rooms.mjs';

const devices = Number(process.env.E2E_DEVICES) || 2;
const OUTAGE_MS = 12_000;
const HELD = 1;

const heldInput = (page, above) =>
  page.evaluate(
    ({ above, bit }) => {
      const ticks = Object.keys(window.__inputs)
        .map(Number)
        .filter((tick) => tick > above)
        .sort((a, b) => a - b);
      for (const tick of ticks) {
        const buttons = window.__inputs[tick];
        const slot = Object.keys(buttons)
          .map(Number)
          .find((key) => buttons[key] & bit);
        if (slot !== undefined) return { tick, slot, buttons: buttons[slot] };
      }
      return null;
    },
    { above, bit: HELD },
  );

const waitForHeld = async (page, above, timeout) => {
  const deadline = Date.now() + timeout;
  for (;;) {
    const found = await heldInput(page, above);
    if (found) return found;
    if (Date.now() > deadline) return null;
    await sleep(100);
  }
};

const inStepAbove = async (pages, above) => {
  const deadline = Date.now() + 15_000;
  for (;;) {
    const hashes = await Promise.all(pages.map(readHashes));
    const common = Object.keys(hashes[0])
      .filter((tick) => Number(tick) > above && hashes.every((h) => tick in h))
      .map(Number)
      .sort((a, b) => a - b);
    if (common.length) {
      const tick = common[common.length - 1];
      const values = hashes.map((h) => h[tick]);
      if (new Set(values).size === 1) return tick;
      throw new Error(`worlds differ at tick ${tick}: ${values.join(', ')}`);
    }
    if (Date.now() > deadline) {
      throw new Error(`no hashed tick above ${above} is common to every page`);
    }
    await sleep(250);
  }
};

await runTest(
  `outage: the client recovers from a ${OUTAGE_MS / 1000}s server outage (${devices} devices)`,
  async (ctx) => {
    const proxy = await outageProxy(ctx.url, { handshakeDelay: 250 });
    try {
      const room = await serverRoom({ ...ctx, url: proxy.url }, { devices });
      for (const page of room.pages) {
        if (await page.evaluate(() => !document.querySelector('#lobby').hidden)) {
          await page.locator('#lobby-ready').click();
        }
      }
      for (const page of room.pages) {
        await page.waitForFunction(tickAtLeast, 40, { timeout: 30000 });
      }
      const guest = room.guests[0];
      const started = await guest.evaluate(() => window.__tick);
      await guest.keyboard.down('KeyW');
      const before = await waitForHeld(guest, started, 5000);
      if (!before) throw new Error('the held movement key never reached the sim');

      const outage = proxy.outage(OUTAGE_MS);
      await sleep(200);
      await guest.evaluate(() => {
        window.__inputs = {};
      });
      const frozen = await Promise.all(
        room.pages.map((page) => page.evaluate(() => window.__tick)),
      );
      await outage;
      for (const [i, page] of room.pages.entries()) {
        await page.waitForFunction((tick) => window.__tick > tick, frozen[i], {
          timeout: 45000,
        });
      }
      for (const page of room.pages) {
        if (await page.evaluate(() => !document.querySelector('#menu').hidden)) {
          throw new Error('a page returned to the menu after the outage');
        }
      }
      const after = await waitForHeld(guest, Math.max(...frozen), 20000);
      await guest.keyboard.up('KeyW');
      if (!after) throw new Error('the movement key held across the outage was never re-sent');
      if (after.slot !== before.slot) {
        throw new Error(`the rejoin moved the held input from slot ${before.slot} to ${after.slot}`);
      }
      console.log(
        `held input across the outage: slot ${before.slot} buttons ${before.buttons} -> ${after.buttons} ` +
          `(ticks ${before.tick} -> ${after.tick})`,
      );
      const tick = await inStepAbove(room.pages, Math.max(...frozen));
      console.log(`outage over; pages resumed in step at tick ${tick}`);
    } finally {
      await proxy.close();
    }
  },
);
