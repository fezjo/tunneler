// A TCP proxy in front of the test server, so a scenario can cut every
// connection for a while and refuse new ones, then let the client back in. The
// handshake delay keeps a reconnecting socket in CONNECTING long enough to
// cover several game frames, so the first post-drop input is really tested.

import { createServer, connect } from 'node:net';
import { sleep } from './harness.mjs';

export async function outageProxy(url, { handshakeDelay = 0 } = {}) {
  const target = Number(new URL(url).port);
  let refuse = false;
  const sockets = new Set();
  const track = (socket) => {
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => {});
  };
  const server = createServer((client) => {
    client.on('error', () => {});
    const open = () => {
      if (refuse || client.destroyed) return client.destroy();
      const upstream = connect(target, '127.0.0.1');
      track(client);
      track(upstream);
      const done = () => {
        client.destroy();
        upstream.destroy();
      };
      client.on('error', done);
      upstream.on('error', done);
      client.pipe(upstream).pipe(client);
    };
    if (handshakeDelay) setTimeout(open, handshakeDelay);
    else open();
  });
  await new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', resolve);
  });
  const port = server.address().port;
  return {
    url: `http://127.0.0.1:${port}`,
    async outage(ms) {
      refuse = true;
      for (const socket of sockets) socket.destroy();
      await sleep(ms);
      refuse = false;
    },
    close() {
      for (const socket of sockets) socket.destroy();
      return new Promise((resolve) => server.close(resolve));
    },
  };
}
