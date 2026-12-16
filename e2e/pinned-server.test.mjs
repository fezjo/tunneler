// A room hosted on a server other than the page's own hands out that server's
// page. The address bar names it, so reopening the URL rejoins the room; COPY
// and QR never send a joiner to the page's server, where `?room` would create a
// different room with the same code.

import { freePort, roleText, runTest, serverBinary, startServer } from './harness.mjs';
import { enterOnlineLobby, openOtherWays } from './rooms.mjs';

const ROOM = 'PIN1';

await runTest(
  "PINNED: a room's links open the server that hosts it",
  async (ctx) => {
    const port = await freePort();
    const local = await startServer(serverBinary(), port, '0.0.0.0');
    try {
      const info = await (await fetch(`http://127.0.0.1:${port}/addresses`)).json();
      if (info.addresses.length === 0) {
        console.log('SKIP: this machine advertises no LAN address');
        await local.stop();
        process.exit(77);
      }
      const lan = `http://${info.addresses[0]}:${info.port}/`;

      const page = await ctx.page();
      await page.addInitScript(() => {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: {
            writeText: async (text) => {
              window.__copied = text;
            },
          },
        });
      });
      const publicUrl = new URL(ctx.url);
      publicUrl.hostname = 'public.test';
      await enterOnlineLobby(page, publicUrl.origin);
      await openOtherWays(page);

      await page.locator('#lobby-server-input').fill(`127.0.0.1:${port}`);
      await page.locator('#lobby-server-add').click();
      await page.waitForFunction(
        (base) =>
          [...document.querySelectorAll('#lobby-servers button')].some(
            (button) => button.textContent.includes(base) && button.textContent.includes('\u25b8'),
          ),
        `127.0.0.1:${port}`,
        { timeout: 10000 },
      );
      await page.locator('#lobby-room-input').fill(ROOM);
      await page.locator('#lobby-host').click();
      await page.waitForFunction(roleText, 'you are the host', { timeout: 20000 });

      const bar = new URL(page.url());
      if (bar.searchParams.get('room') !== ROOM) {
        throw new Error(`the address bar does not name the room: ${bar.href}`);
      }
      if (bar.searchParams.get('server') !== `http://127.0.0.1:${port}/`) {
        throw new Error(`the address bar does not name the room's server: ${bar.href}`);
      }

      await page.locator('#lobby-copy').click();
      await page.waitForFunction(() => window.__copied, null, { timeout: 5000 });
      const copied = new URL(await page.evaluate(() => window.__copied));
      if (copied.href !== `${lan}?room=${ROOM}`) {
        throw new Error(`COPY points at ${copied.href}, not the server's LAN page ${lan}`);
      }

      await page.locator('#lobby-qr').click();
      await page.locator('#qr-codes .qr-code').first().waitFor({ state: 'visible', timeout: 10000 });
      const codes = await page.$$eval('#qr-codes .qr-url', (nodes) =>
        nodes.map((node) => node.textContent ?? ''),
      );
      if (!codes.includes(copied.href)) {
        throw new Error(`no QR code opens the room's server: ${JSON.stringify(codes)}`);
      }
      await page.locator('#qr-close').click();

      // The shared link opens the room's server, and so does the address bar.
      for (const url of [copied.href, bar.href]) {
        const joiner = await ctx.page();
        await joiner.goto(url);
        await joiner.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
        await joiner.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
      }

      const hosted = await (await fetch(`http://127.0.0.1:${port}/rooms`)).json();
      if (!hosted.some((room) => room.code === ROOM)) {
        throw new Error(`${ROOM} was not hosted on the pinned server`);
      }
      const onPage = await (await fetch(`${ctx.url}/rooms`)).json();
      if (onPage.some((room) => room.code === ROOM)) {
        throw new Error(`${ROOM} was created on the page's server instead`);
      }
    } finally {
      await local.stop();
    }
  },
  { chromiumArgs: ['--host-resolver-rules=MAP public.test 127.0.0.1'] },
);
