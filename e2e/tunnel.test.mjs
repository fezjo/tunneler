// The Cloudflare scenarios. They share one server, and so the one quick tunnel
// the server keeps: the first CREATE LINK opens it and later ones get the same
// URL. The tunnel is closed when the run ends, however it ends. Needs the
// internet and cloudflared, so it is opt-in.

import { runTest, sleep } from './harness.mjs';
import { closeTunnel, hasCloudflared, openTunnel, peerRoom, serverRoom } from './rooms.mjs';
import {
  cheat,
  discoveryLinkQr,
  discoveryList,
  fullMatch,
  hostReload,
  hostStop,
  lobbyEdits,
  panel,
  pauseResume,
  reconnectEdge,
  reconnectServer,
  reconnectSignal,
  resync,
  stepOutRejoin,
  twoLocalTanks,
} from './steps.mjs';

const devices = Number(process.env.E2E_DEVICES) || 3;
const IDLE_MS = 150_000;

/// A tunnel the host opens is server state: a joiner's QR page must show it
/// too, not only the host's.
async function joinerSeesTheLink(ctx) {
  const room = await serverRoom(ctx, { devices });
  const tunnelUrl = await openTunnel(room.host, room.url);
  const guest = room.guests[0];
  await guest.locator('#lobby-qr').click();
  await guest.locator('#qr-codes .qr-code').first().waitFor({ state: 'visible', timeout: 10000 });
  const codes = await guest.evaluate(() =>
    [...document.querySelectorAll('#qr-codes .qr-code')].map((box) => ({
      label: box.querySelector('.qr-label')?.textContent ?? '',
      url: box.querySelector('.qr-url')?.textContent ?? '',
    })),
  );
  const tunnel = codes.find((code) => code.label === 'CLOUDFLARE');
  if (!tunnel) {
    throw new Error(`the joiner's QR page shows no Cloudflare code: ${JSON.stringify(codes)}`);
  }
  const link = new URL(tunnel.url);
  if (link.host !== new URL(tunnelUrl).host) {
    throw new Error(`the joiner's Cloudflare code points at ${link.host}, not ${tunnelUrl}`);
  }
  if (link.searchParams.get('room') !== room.code) {
    throw new Error(
      `the joiner's Cloudflare code points at room ${JSON.stringify(link.searchParams.get('room'))}, not ${JSON.stringify(room.code)}`,
    );
  }
}

/// S4: the laptop hosts a server room and opens a Cloudflare link; a phone
/// joins through the public URL while the laptop's own client stays on localhost.
async function s4(ctx) {
  const room = await serverRoom(ctx, { tunnel: true, devices });
  await lobbyEdits(room);
  await twoLocalTanks(room);
  await fullMatch(room);
  await cheat(room);
  await pauseResume(room);
  await hostStop(room);
  await stepOutRejoin(room);
  await resync(room);
  await reconnectServer(room);
  await discoveryList(room);
  await discoveryLinkQr(room);
  await hostReload(room);
  await panel(room);
}

/// S8a: one phone hosts a peer room that the others find in the lobby list
/// over the laptop's Cloudflare link and join; the match rides direct WebRTC
/// edges, not the laptop's server.
async function s8a(ctx) {
  const room = await peerRoom(ctx, { tunnel: true, devices });
  await lobbyEdits(room);
  await twoLocalTanks(room);
  await fullMatch(room);
  await cheat(room);
  await pauseResume(room);
  await hostStop(room);
  await stepOutRejoin(room);
  await resync(room);
  await reconnectSignal(room);
  await discoveryList(room);
  await discoveryLinkQr(room);
  await panel(room);
  await reconnectEdge(room);
}

/// The server pings an idle socket, so the edge's idle timeout must not close
/// it; a reconnect here means the keepalive is missing.
async function idleLobby(ctx) {
  const room = await serverRoom(ctx, { tunnel: true, devices });
  const guest = room.guests[0];
  await sleep(IDLE_MS);
  if (await guest.evaluate(() => window.__reconnecting)) {
    throw new Error('the client reconnected during the idle wait');
  }
  const sockets = await guest.evaluate(() =>
    (window.__sockets || []).map((socket) => socket.readyState),
  );
  if (sockets.length !== 1 || sockets[0] !== WebSocket.OPEN) {
    throw new Error(`server sockets after the idle wait: ${JSON.stringify(sockets)}, expected one open`);
  }
}

/// Runs a scenario with its own browser contexts and closes them afterwards,
/// so its rooms do not linger into the next scenario.
async function isolated(ctx, scenario) {
  const pages = [];
  const page = async (shape) => {
    const p = await ctx.page(shape);
    pages.push(p);
    return p;
  };
  console.log(`scenario: ${scenario.name}`);
  try {
    await scenario({ ...ctx, page });
  } finally {
    for (const p of pages) await p.context().close();
  }
}

if (!hasCloudflared()) {
  console.log('SKIP: cloudflared not installed');
  process.exit(77);
}

await runTest(
  `tunnel: the Cloudflare scenarios over one tunnel (${devices} devices)`,
  async (ctx) => {
    let error = null;
    try {
      for (const scenario of [joinerSeesTheLink, s4, s8a, idleLobby]) await isolated(ctx, scenario);
    } catch (e) {
      error = e;
    } finally {
      try {
        await closeTunnel(ctx.url);
      } catch (e) {
        error ??= e;
      }
    }
    if (error) throw error;
  },
  { bind: '0.0.0.0' },
);
