// A player opens the public server's page but also runs a server on their own
// machine. Hosting must create the room on the page's server, or the copied
// `?room=` link means different rooms depending on who opens it.

import { roleText, runTest } from './harness.mjs';
import { enterOnlineLobby } from './rooms.mjs';
import { closeLocalServer, LOCAL, openLocalServer } from './local-server.mjs';

const ROOM = 'PUBLIC1';

await runTest(
  "HOST: a public page hosts on its own server, not the player's local one",
  async (ctx) => {
    const local = await openLocalServer();
    try {
      const publicUrl = new URL(ctx.url);
      publicUrl.hostname = 'public.test';

      const host = await ctx.page();
      await host.addInitScript(() => {
        Object.defineProperty(navigator, 'clipboard', {
          configurable: true,
          value: {
            writeText: async (text) => {
              window.__copied = text;
            },
          },
        });
      });
      await enterOnlineLobby(host, publicUrl.origin);

      await host.locator('#lobby-room-input').fill(ROOM);
      await host.locator('#lobby-host').click();
      await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });

      await host.locator('#lobby-copy').click();
      await host.waitForFunction(() => window.__copied, null, { timeout: 5000 });
      const link = new URL(await host.evaluate(() => window.__copied));
      if (link.searchParams.get('server') !== null) {
        throw new Error(`the page's own server should not be repeated in the link: ${link.href}`);
      }

      const publicRooms = await (await fetch(`${ctx.url}/rooms`)).json();
      if (!publicRooms.some((room) => room.code === ROOM)) {
        const localRooms = await (await fetch(`${LOCAL}/rooms`)).json();
        const where = localRooms.some((room) => room.code === ROOM) ? LOCAL : 'neither server';
        throw new Error(`${ROOM} was hosted on ${where}, not on the page's server ${publicUrl.origin}`);
      }
    } finally {
      await closeLocalServer(local);
    }
  },
  { chromiumArgs: ['--host-resolver-rules=MAP public.test 127.0.0.1'] },
);
