// Input and the tick stream must not wait for the next rendered frame: with the
// guest's animation frames frozen, a key still reaches the server and the
// server's tick stream still reaches the guest.

import { runTest, sleep, tickAtLeast } from './harness.mjs';
import { serverRoom } from './rooms.mjs';

const sawInput = ({ from, slot, bit }) =>
  Object.entries(window.__inputs).some(
    ([tick, buttons]) => Number(tick) > from && ((buttons?.[slot] ?? 0) & window.__wire.buttons[bit]) !== 0,
  );

await runTest('input crosses the wire without a rendered frame', async (ctx) => {
  const room = await serverRoom(ctx, { devices: 2 });
  const [host, guest] = room.pages;
  for (const page of room.pages) await page.locator('#lobby-ready').click();
  for (const page of room.pages) await page.waitForFunction(tickAtLeast, 40, { timeout: 30000 });

  await guest.evaluate(() => {
    window.__realRaf = window.requestAnimationFrame;
    window.__queuedRaf = [];
    window.requestAnimationFrame = (cb) => {
      window.__queuedRaf.push(cb);
      return 0;
    };
  });
  await sleep(150);
  const problems = [];

  const guestFrom = await guest.evaluate(() => window.__tick);
  await host.keyboard.down('KeyW');
  let received = false;
  for (let i = 0; i < 40 && !received; i++) {
    await sleep(25);
    received = await guest.evaluate(sawInput, { from: guestFrom, slot: 0, bit: 'up' });
  }
  await host.keyboard.up('KeyW');
  if (!received) problems.push('the guest did not apply the host input with its frames frozen');

  const hostFrom = await host.evaluate(() => window.__tick);
  await guest.keyboard.down('KeyD');
  let sent = false;
  for (let i = 0; i < 40 && !sent; i++) {
    await sleep(25);
    sent = await host.evaluate(sawInput, { from: hostFrom, slot: 1, bit: 'right' });
  }
  await guest.keyboard.up('KeyD');
  if (!sent) problems.push('the guest input did not reach the server with its frames frozen');

  await guest.evaluate(() => {
    const queued = window.__queuedRaf;
    window.requestAnimationFrame = window.__realRaf;
    window.__queuedRaf = [];
    for (const cb of queued) window.requestAnimationFrame(cb);
  });
  if (problems.length) throw new Error(problems.join('\n'));
});
