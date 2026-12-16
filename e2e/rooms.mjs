// Opening a room on a carrier. Each builder returns a handle and absorbs how
// the pages reach the room: a server room by its `?room` link, a peer room by
// its `?direct` link, and a room shared through a Cloudflare tunnel.

import { spawnSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { setDefaultResultOrder } from 'node:dns';
import {
  roomIs,
  gameChannelsOpen,
  hasGameChannel,
  hostRoom,
  joinRoom,
  notWaitingForTank,
  openRoom,
  PROBOJ_UI,
  peerTabs,
  roleText,
  sleep,
} from './harness.mjs';

// This machine's IPv6 is broken; a trycloudflare host is reachable over IPv4.
setDefaultResultOrder('ipv4first');

const code = () => randomUUID().replace(/-/g, '').slice(0, 6).toUpperCase();

async function roomPage(ctx) {
  const page = await ctx.page();
  await page.addInitScript(PROBOJ_UI);
  return page;
}

/// Records the server sockets a page opens and whether `#status` ever showed
/// the reconnect text. Installed on every page of a server room because the
/// reconnect step must drop a socket the page opened itself.
const RECORD_SERVER_SOCKETS = () => {
  window.__sockets = [];
  window.__reconnecting = false;
  const Native = window.WebSocket;
  window.WebSocket = class extends Native {
    constructor(...args) {
      super(...args);
      if (String(args[0]).includes('/ws?')) window.__sockets.push(this);
    }
  };
  const watch = () => {
    if (!document.documentElement) return setTimeout(watch, 0);
    new MutationObserver(() => {
      const text = document.querySelector('#status')?.textContent ?? '';
      if (text.includes('reconnecting')) window.__reconnecting = true;
    }).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
  };
  watch();
};

/// Records a peer room's signalling and server sockets, so a step can drop the
/// signalling socket without touching the established edges.
const RECORD_SIGNALS = () => {
  window.__signals = [];
  window.__serverSockets = [];
  const Native = window.WebSocket;
  window.WebSocket = class extends Native {
    constructor(...args) {
      super(...args);
      const url = String(args[0]);
      if (url.includes('/signal?')) window.__signals.push(this);
      if (url.includes('/ws?')) window.__serverSockets.push(this);
    }
  };
};

/// Opens the title screen, hops to ONLINE and waits for the room list.
export async function enterOnlineLobby(page, url) {
  await page.goto(`${url}/`);
  await page.waitForFunction(
    () => {
      if (document.querySelector('#lobby').hidden) document.querySelector('#menu-play').click();
      return !document.querySelector('#lobby').hidden;
    },
    null,
    { timeout: 20000 },
  );
  await page.locator('#lobby-mode-online').click();
  await page.locator('#lobby-join').waitFor({ state: 'visible', timeout: 10000 });
}

/// Opens the collapsed LAN, server and room-type controls.
export async function openOtherWays(page) {
  await page.locator('#lobby-join details.advanced').evaluate((details) => {
    details.open = true;
  });
}

/// Finds `code` in the open-room list and joins it, as a device that opened the
/// lobby with no code of its own.
export async function joinListedRoom(page, code) {
  await page.waitForFunction(
    (want) => [...document.querySelectorAll('#lobby-rooms button')].some((b) => b.textContent.includes(want)),
    code,
    { timeout: 20000 },
  );
  await page.locator('#lobby-rooms button', { hasText: code }).first().click();
  await page.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await page.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
}

async function joinServer(ctx, base, code) {
  const guest = await roomPage(ctx);
  await guest.addInitScript(RECORD_SERVER_SOCKETS);
  if (base) await guest.route('http://localhost:1989/**', (route) => route.abort());
  await openRoom(guest, base ?? ctx.url, code);
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
  return guest;
}

async function joinPeer(ctx, base, code) {
  const guest = await roomPage(ctx);
  await guest.addInitScript(RECORD_SIGNALS);
  if (base) {
    await guest.route('http://localhost:1989/**', (route) => route.abort());
    await enterOnlineLobby(guest, base);
    await joinListedRoom(guest, code);
  } else {
    await joinRoom(guest, ctx.url, code);
  }
  return guest;
}

const TUNNEL_RE = /^https:\/\/[a-z0-9-]+\.trycloudflare\.com$/;
const HEALTH_BUDGET_MS = 120_000;

export function hasCloudflared() {
  return !spawnSync('cloudflared', ['--version'], { stdio: 'ignore' }).error;
}

async function tunnelUrlFromServer(serverUrl) {
  const res = await fetch(`${serverUrl}/tunnel`, { method: 'POST' });
  if (!res.ok) throw new Error(`POST /tunnel answered ${res.status}: ${(await res.text()).trim()}`);
  const { url } = await res.json();
  if (typeof url !== 'string' || !TUNNEL_RE.test(url)) {
    throw new Error(`POST /tunnel returned ${JSON.stringify(url)}, not a trycloudflare URL`);
  }
  return url;
}

/// Polls the public `/health` until it answers. An early non-answer usually
/// means the tunnel is still propagating, not that the code is broken.
async function waitForRoutable(tunnelUrl) {
  const start = Date.now();
  let last = 'no attempt';
  while (Date.now() - start < HEALTH_BUDGET_MS) {
    try {
      const res = await fetch(`${tunnelUrl}/health`);
      last = `HTTP ${res.status}`;
      if (res.ok) return Date.now() - start;
    } catch (e) {
      last = e.cause?.code ?? e.message;
    }
    await sleep(2000);
  }
  throw new Error(
    `the tunnel ${tunnelUrl} never served /health within ${HEALTH_BUDGET_MS / 1000}s (last: ${last})`,
  );
}

/// Opens the host page's Cloudflare link and returns the routable public URL.
export async function openTunnel(host, serverUrl) {
  await host.locator('#lobby-tunnel').waitFor({ state: 'visible', timeout: 10000 });
  await host.locator('#lobby-tunnel').click();
  const reported = await host
    .waitForFunction(
      () => {
        const text = document.querySelector('#lobby-tunnel')?.textContent ?? '';
        return /LINK COPIED|COPY FAILED|LINK FAILED/.test(text) ? text : false;
      },
      null,
      { timeout: 45_000 },
    )
    .then((handle) => handle.jsonValue())
    .catch(() => null);
  if (reported === null) throw new Error('the CREATE LINK button reported nothing within 45s');
  if (reported === 'LINK FAILED') {
    throw new Error('the host page could not open a tunnel (CREATE LINK -> LINK FAILED)');
  }
  const url = await tunnelUrlFromServer(serverUrl);
  const routableMs = await waitForRoutable(url);
  console.log(`tunnel ${url} routable after ${(routableMs / 1000).toFixed(1)}s (CREATE LINK -> ${reported})`);
  return url;
}

/// Stops the server's tunnel, if it has one, and best-effort checks the public
/// URL stops answering. Cloudflare's edge can lag, so a still-answering URL is
/// reported, not failed.
export async function closeTunnel(serverUrl) {
  const { url } = await (await fetch(`${serverUrl}/tunnel`)).json();
  const res = await fetch(`${serverUrl}/tunnel`, { method: 'DELETE' });
  if (res.status !== 204) throw new Error(`DELETE /tunnel answered ${res.status}`);
  if (!url) return;
  const deadline = Date.now() + 15_000;
  while (Date.now() < deadline) {
    try {
      const down = await fetch(`${url}/health`);
      if (!down.ok) return;
    } catch {
      return;
    }
    await sleep(2000);
  }
  console.log(`WARN: ${url} still answered 15s after the tunnel stop`);
}

/// A server room: the laptop or public pc runs the authoritative room and
/// carries the match. `tunnel` opens a Cloudflare link and joins the guests
/// through it.
export async function serverRoom(ctx, { devices = 2, tunnel = false } = {}) {
  const room = code();
  const host = await roomPage(ctx);
  await host.addInitScript(RECORD_SERVER_SOCKETS);
  await openRoom(host, ctx.url, room);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await host.waitForFunction(roomIs, 'server', { timeout: 5000 });

  const base = tunnel ? await openTunnel(host, ctx.url) : null;
  const guests = [];
  for (let i = 0; i < devices - 1; i++) guests.push(await joinServer(ctx, base, room));

  return {
    ctx,
    code: room,
    kind: 'server',
    host,
    guests,
    pages: [host, ...guests],
    url: ctx.url,
    tunnelUrl: base,
    expectedPath: 'SERVER RELAY',
  };
}

/// A peer room: a browser runs the authoritative room and fans the match over
/// one WebRTC edge per joiner. `tunnel` joins them through a Cloudflare link found in the server's room list.
export async function peerRoom(ctx, { devices = 2, tunnel = false } = {}) {
  const room = code();
  const host = await roomPage(ctx);
  await host.addInitScript(RECORD_SIGNALS);
  await hostRoom(host, ctx.url, room);
  await host.waitForFunction(roomIs, 'direct', { timeout: 10000 });

  const base = tunnel ? await openTunnel(host, ctx.url) : null;
  const guests = [];
  for (let i = 0; i < devices - 1; i++) guests.push(await joinPeer(ctx, base, room));

  const pages = [host, ...guests];
  await host.waitForFunction(gameChannelsOpen, guests.length, { timeout: 30000 });
  for (const p of pages) await p.waitForFunction(hasGameChannel, null, { timeout: 30000 });
  for (const p of pages) await p.waitForFunction(peerTabs, guests.length, { timeout: 30000 });
  await host.waitForFunction(notWaitingForTank, 'at least one more tank', { timeout: 30000 });

  return {
    ctx,
    code: room,
    kind: 'peer',
    host,
    guests,
    pages,
    url: ctx.url,
    tunnelUrl: base,
    expectedPath: 'DIRECT PEER',
  };
}
