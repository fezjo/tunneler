// The online screen lists the page's server and the local one, and a server
// typed by address can be selected for hosting. This is the manual route when
// a public page cannot scan the LAN.

import { freePort, roleText, runTest, serverBinary, startServer } from './harness.mjs';
import { enterOnlineLobby, openOtherWays } from './rooms.mjs';

const ROOM = 'LIST1';

await runTest(
  'SERVERS: the online screen lists and selects a local server',
  async (ctx) => {
    const port = await freePort();
    const local = await startServer(serverBinary(), port, '127.0.0.1');
    const localBase = `http://127.0.0.1:${port}`;
    try {
      const publicUrl = new URL(ctx.url);
      publicUrl.hostname = 'public.test';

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
      await enterOnlineLobby(page, publicUrl.origin);
      await openOtherWays(page);
      await page.waitForFunction(
        () => document.querySelectorAll('#lobby-servers button').length >= 2,
        null,
        { timeout: 10000 },
      );
      const before = await page.evaluate(() => ({
        auto: [...document.querySelectorAll('#lobby-servers button')].some(
          (button) => button.textContent === 'AUTO',
        ),
        plain: document.querySelector('#lobby-servers .pin') === null,
      }));
      if (!before.auto) throw new Error('AUTO is not visible before pinning');
      if (!before.plain) throw new Error('the default server marker is highlighted');

      await page.locator('#lobby-server-input').fill(`lan.test:${port}`);
      await page.locator('#lobby-server-add').click();
      await page.waitForFunction(
        (base) =>
          [...document.querySelectorAll('#lobby-servers button')].some(
            (button) => button.textContent.includes(base) && button.textContent.includes('\u25b8'),
          ),
        `lan.test:${port}`,
        { timeout: 10000 },
      );
      const controls = await page.evaluate(() => ({
        auto: [...document.querySelectorAll('#lobby-servers button')].some(
          (button) => button.textContent === 'AUTO',
        ),
        pin: document.querySelector('#lobby-servers .pin')?.textContent.includes('\u25b8') ?? false,
      }));
      if (!controls.auto) throw new Error('AUTO is not visible');
      if (!controls.pin) throw new Error('the chosen server marker is not highlighted');

      await page.locator('#lobby-room-input').fill(ROOM);
      await page.locator('#lobby-host').click();
      await page.waitForFunction(roleText, 'you are the host', { timeout: 20000 });

      await page.locator('#lobby-copy').click();
      await page.waitForFunction(() => window.__copied, null, { timeout: 5000 });
      const link = new URL(await page.evaluate(() => window.__copied));
      if (link.href !== `http://lan.test:${port}/?room=${ROOM}`) {
        throw new Error(`the share link does not open the pinned server: ${link.href}`);
      }

      await page.locator('#lobby-qr').click();
      await page.locator('#qr-codes .qr-code').first().waitFor({ state: 'visible', timeout: 10000 });
      const codes = await page.$$eval('#qr-codes .qr-url', (nodes) =>
        nodes.map((node) => node.textContent ?? ''),
      );
      if (!codes.includes(link.href)) {
        throw new Error(`no QR code opens the pinned server: ${JSON.stringify(codes)}`);
      }
      await page.locator('#qr-close').click();

      const localRooms = await (await fetch(`${localBase}/rooms`)).json();
      if (!localRooms.some((room) => room.code === ROOM)) {
        throw new Error(`${ROOM} was not hosted on the selected server ${localBase}`);
      }
      const pageRooms = await (await fetch(`${ctx.url}/rooms`)).json();
      if (pageRooms.some((room) => room.code === ROOM)) {
        throw new Error(`${ROOM} was hosted on the page's server instead of the selected one`);
      }
    } finally {
      await local.stop();
    }
  },
  { chromiumArgs: ['--host-resolver-rules=MAP public.test 127.0.0.1, MAP lan.test 127.0.0.1'] },
);
