// A player opens the page from a public server while running a server on their
// own machine, and another device on the same wifi presses SCAN LAN. The host
// publishes its local rooms to the public server; the neighbour sees them and
// opens the local page.

import { roleText, runTest, sleep } from './harness.mjs';
import { enterOnlineLobby, openOtherWays } from './rooms.mjs';
import { closeLocalServer, openLocalServer } from './local-server.mjs';

const ROOM = 'LAN1';
const SAME_WIFI = '203.0.113.7';
const OTHER_WIFI = '198.51.100.9';

async function published(server) {
  for (let i = 0; i < 20; i++) {
    try {
      const res = await fetch(`${server}/lan/rooms`, {
        headers: { 'x-forwarded-for': SAME_WIFI },
      });
      const rooms = res.ok ? await res.json() : [];
      if (rooms.some((room) => room.code === ROOM)) return rooms;
    } catch {}
    await sleep(500);
  }
  throw new Error(`${ROOM} was never published to ${server}/lan/rooms`);
}

/// Stand in for the public server's reverse proxy, which supplies the address
/// each client arrives from.
async function viaProxy(page) {
  await page.route('**/*', async (route) => {
    const url = new URL(route.request().url());
    if (url.hostname !== 'public.test') return route.continue();
    await route.continue({
      headers: { ...route.request().headers(), 'x-forwarded-for': SAME_WIFI },
    });
  });
}

await runTest(
  'LAN: a public page finds a server on the same network',
  async (ctx) => {
    const lan = await openLocalServer();
    try {
      const publicUrl = new URL(ctx.url);
      publicUrl.hostname = 'public.test';

      const host = await ctx.page();
      await viaProxy(host);
      await enterOnlineLobby(host, publicUrl.origin);
      await openOtherWays(host);
      await host.locator('#lobby-servers button', { hasText: 'this device' }).click();
      await host.locator('#lobby-room-input').fill(ROOM);
      await host.locator('#lobby-host').click();
      await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });

      const rooms = await published(ctx.url);
      const room = rooms.find((r) => r.code === ROOM);
      const local = await (await fetch(`${room.base}/health`)).text();
      if (local !== 'ok') throw new Error(`${room.base} is not the local server`);
      const other = await (
        await fetch(`${ctx.url}/lan/rooms`, { headers: { 'x-forwarded-for': OTHER_WIFI } })
      ).json();
      if (other.length) throw new Error(`another network saw ${JSON.stringify(other)}`);

      const client = await ctx.page();
      await client.addInitScript(() => {
        window.RTCPeerConnection = undefined;
      });
      await viaProxy(client);
      await enterOnlineLobby(client, publicUrl.origin);
      await openOtherWays(client);
      await client.locator('#lobby-scan').click();
      try {
        await client.waitForFunction(
          (code) =>
            [...document.querySelectorAll('#lobby-rooms button')].some((button) =>
              button.textContent.includes(code),
            ),
          ROOM,
          { timeout: 5000 },
        );
      } catch {
        const shown = await client.locator('#lobby-rooms').textContent();
        throw new Error(`SCAN LAN did not list ${ROOM}; room list: ${JSON.stringify(shown)}`);
      }

      const row = client.locator('#lobby-rooms button', { hasText: ROOM }).first();
      if (!(await row.getAttribute('title'))?.startsWith('open ')) {
        throw new Error(`${ROOM} was found by the subnet scan, not by the published list`);
      }
      await row.click();
      await client.waitForURL(
        (url) => url.origin === room.base && url.searchParams.get('room') === ROOM,
        { timeout: 10000 },
      );
      await client.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
    } finally {
      await closeLocalServer(lan);
    }
  },
  { chromiumArgs: ['--host-resolver-rules=MAP public.test 127.0.0.1'] },
);
