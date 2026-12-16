// Shared harness for the browser end-to-end tests: spawns tunneler-net on a
// free port, hands each test browser contexts instrumented to record WebRTC
// channels and the wasm sim tick, and cleans up.

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { createServer } from 'node:net';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright-core';

export const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const STOP_GRACE_MS = 5000;

export function freePort() {
  return new Promise((res, rej) => {
    const s = createServer();
    s.on('error', rej);
    s.listen(0, '127.0.0.1', () => {
      const port = s.address().port;
      s.close(() => res(port));
    });
  });
}

let binary = null;

export function serverBinary() {
  if (binary) return binary;
  if (!process.env.E2E_SKIP_BUILD) {
    const built = spawnSync('cargo', ['build', '-q', '-p', 'tunneler-net'], {
      cwd: root,
      stdio: 'inherit',
    });
    if (built.status !== 0) throw new Error('cargo build -p tunneler-net failed');
  }
  const bin = resolve(root, 'target/debug/tunneler-net');
  if (!existsSync(bin)) throw new Error(`missing ${bin}; run: cargo build -p tunneler-net`);
  binary = bin;
  return binary;
}

export async function startServer(bin, port, bind, extraEnv = {}, host = '127.0.0.1') {
  const proc = spawn(bin, [], {
    cwd: root,
    env: {
      ...process.env,
      TUNNELER_ADDR: `${bind}:${port}`,
      TUNNELER_WEB: resolve(root, 'web/dist'),
      TUNNELER_STUN: '',
      TUNNELER_RECORDINGS: mkdtempSync(join(tmpdir(), 'tunneler-recordings-')),
      ...extraEnv,
    },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  let log = '';
  proc.stdout.on('data', (d) => (log += d));
  proc.stderr.on('data', (d) => (log += d));
  const exited = new Promise((done) => proc.once('exit', done));
  /// SIGTERM lets the server kill its own children, such as cloudflared.
  const stop = async () => {
    if (proc.exitCode !== null || proc.signalCode !== null) return;
    proc.kill('SIGTERM');
    if (await Promise.race([exited.then(() => true), sleep(STOP_GRACE_MS).then(() => false)])) return;
    proc.kill('SIGKILL');
    await exited;
  };
  for (let i = 0; i < 150; i++) {
    try {
      if ((await fetch(`http://${host}:${port}/health`)).ok) return { proc, stop, log: () => log };
    } catch {}
    await sleep(100);
  }
  await stop();
  throw new Error(`server never answered:\n${log}`);
}

/// Turns the Proboj lobby on (per-bot counters, the entrant picker), which the
/// steps and the setup tests drive.
export const PROBOJ_UI = () => {
  localStorage.setItem('tunneler.settings', JSON.stringify({ options: { probojUi: true } }));
};

/// Records every RTCPeerConnection and data channel a page opens.
export const RECORD_RTC = () => {
  const Native = window.RTCPeerConnection;
  window.__pcs = [];
  window.__channels = [];
  window.RTCPeerConnection = class extends Native {
    constructor(...args) {
      super(...args);
      window.__pcs.push(this);
      this.addEventListener('datachannel', (e) => window.__channels.push(e.channel));
    }
    createDataChannel(...args) {
      const channel = super.createDataChannel(...args);
      window.__channels.push(channel);
      return channel;
    }
  };
};

/// Delays this page's outgoing data-channel messages so a test can model a
/// wireless link. `window.__shape` is `{ delay, jitter, spikeAt, spikeMs, spike }`
/// in milliseconds; a spike starts `spikeAt` after the page loaded.
export const SHAPE_RTC = (shape) => {
  window.__shape = shape ?? null;
  const send = RTCDataChannel.prototype.send;
  RTCDataChannel.prototype.send = function (data) {
    const s = window.__shape;
    if (!s) return send.call(this, data);
    const now = performance.now();
    let delay = s.delay;
    if (s.jitter) delay += (Math.random() * 2 - 1) * s.jitter;
    if (s.spikeMs && now >= s.spikeAt && now < s.spikeAt + s.spikeMs) delay += s.spike;
    const at = Math.max(now + delay, this.__shapeAt ?? 0);
    this.__shapeAt = at;
    const wait = at - performance.now();
    if (wait <= 0) return send.call(this, data);
    setTimeout(() => {
      try {
        send.call(this, data);
      } catch {}
    }, wait);
  };
};

/// Wraps the wasm exports so `window.__tick` tracks the confirmed game's tick,
/// `window.__hashes` maps each tick it hashed to its hash and `window.__inputs`
/// the inputs applied to it. The predicted copy is ignored. Tests reach the
/// confirmed Game itself through `window.__confirmed()`.
export const RECORD_TICK = () => {
  window.__tick = -1;
  window.__hashes = {};
  window.__inputs = {};
  window.__inputAt = {};
  const confirmed = (ptr) => window.__confirmed?.()?.__wbg_ptr === ptr;
  const patch = (result) => {
    const real = result.instance.exports;
    if (typeof real.game_tick !== 'function') return result;
    const tick = real.game_tick;
    const hash = real.game_hash32;
    const input = real.game_set_input;
    const copy = Object.assign({}, real);
    copy.game_tick = (ptr) => {
      const value = tick(ptr);
      if (confirmed(ptr)) window.__tick = value;
      return value;
    };
    if (typeof hash === 'function') {
      copy.game_hash32 = (ptr) => {
        const value = hash(ptr) >>> 0;
        if (confirmed(ptr)) window.__hashes[tick(ptr)] = value;
        return value;
      };
    }
    if (typeof input === 'function') {
      copy.game_set_input = (ptr, slot, buttons) => {
        if (confirmed(ptr) && window.__tick >= 0) {
          (window.__inputs[window.__tick] ??= {})[slot] = buttons;
          (window.__inputAt[window.__tick] ??= {})[slot] = performance.now();
        }
        return input(ptr, slot, buttons);
      };
    }
    return { module: result.module, instance: { exports: copy } };
  };
  const instantiate = WebAssembly.instantiate.bind(WebAssembly);
  WebAssembly.instantiate = async (...args) => patch(await instantiate(...args));
  const streaming = WebAssembly.instantiateStreaming.bind(WebAssembly);
  WebAssembly.instantiateStreaming = async (...args) => patch(await streaming(...args));
};

export const roleText = (want) =>
  document.querySelector('#lobby-role')?.textContent.includes(want) ?? false;

export const notWaitingForTank = (want) =>
  !(document.querySelector('#lobby-hint')?.textContent.includes(want) ?? true);

export const roomIs = (want) =>
  document.querySelector('#lobby-transport-now')?.textContent.trim() === want;

export const hasGameChannel = () =>
  window.__channels.some((c) => c.label === 'game' && c.readyState === 'open');

export const gameChannelsOpen = (n) =>
  window.__channels.filter((c) => c.label === 'game' && c.readyState === 'open').length === n;

export const peerTabs = (n) => document.querySelectorAll('#lobby-peer-tabs > *').length === n;

export const tickAtLeast = (n) => window.__tick >= n;

export const lobbyVisible = () => !document.querySelector('#lobby').hidden;

export const readHashes = (page) => page.evaluate(() => window.__hashes);

export const readInputs = (page) => page.evaluate(() => window.__inputs);

/// Joins a server room through its `?room` link. The first page to open a room
/// becomes its host.
export async function openRoom(page, url, room) {
  await page.goto(`${url}/?room=${room}`);
  await page.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
}

/// Opens the lobby page and retries the menu click until the bundle (and wasm)
/// have attached its listener, then hops to ONLINE with the room code and hosts.
export async function hostRoom(
  page,
  url,
  room,
  { debug = false, proboj = false } = {},
) {
  await page.goto(
    `${url}/?direct=1${debug ? '&debug=1' : ''}${proboj ? '&proboj=1' : ''}`,
  );
  await page.waitForFunction(
    () => {
      if (document.querySelector('#lobby').hidden) document.querySelector('#menu-play').click();
      return !document.querySelector('#lobby').hidden;
    },
    null,
    { timeout: 20000 },
  );
  await page.locator('#lobby-mode-online').click();
  await page.evaluate(() => {
    const details = document.querySelector('#lobby-room-kind')?.closest('details');
    if (details) details.open = true;
  });
  await page.locator('#lobby-kind-direct').click();
  await page.locator('#lobby-room-input').fill(room);
  await page.locator('#lobby-host').click();
  await page.waitForFunction(roleText, 'you are the host', { timeout: 15000 });
}

/// Joins a peer room through its `?room&direct=1` link.
export async function joinRoom(page, url, room, { debug = false, proboj = false } = {}) {
  await page.goto(
    `${url}/?room=${room}&direct=1${debug ? '&debug=1' : ''}${proboj ? '&proboj=1' : ''}`,
  );
  await page.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await page.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
}

/// The candidate type of a succeeded ICE pair on any connected connection.
export async function connectedRemoteType(page) {
  return page.evaluate(async () => {
    const pc = window.__pcs.find((p) => p.connectionState === 'connected');
    if (!pc) return null;
    const stats = await pc.getStats();
    let selected = null;
    let pair = null;
    const pairs = [];
    const remote = new Map();
    stats.forEach((r) => {
      if (r.type === 'remote-candidate') remote.set(r.id, r);
      if (r.type === 'candidate-pair') pairs.push(r);
      if (r.type === 'transport' && r.selectedCandidatePairId) selected = r.selectedCandidatePairId;
    });
    const live = (r) => r.nominated && r.state === 'succeeded';
    pair =
      pairs.find((r) => r.id === selected) ??
      pairs.find((r) => live(r) && r.bytesSent + r.bytesReceived > 0) ??
      pairs.find(live) ??
      null;
    return pair ? (remote.get(pair.remoteCandidateId)?.candidateType ?? 'unknown') : null;
  });
}

/// Runs `fn` against a fresh server and browser, then reports PASS/FAIL and
/// sets the exit code. `fn` receives `{ url, browser, page }`, where `page()`
/// makes a fresh context whose channel and tick state the test can read. `bind` is the
/// interface the server listens on, `E2E_BIND` by default; the default serves
/// only this machine, and `0.0.0.0` also answers on its LAN address, so a link
/// the client hands out can be followed and the page still opens at
/// `127.0.0.1`. `env` adds environment for the spawned server.
export async function runTest(
  name,
  fn,
  { bind = process.env.E2E_BIND ?? '127.0.0.1', env = {}, chromiumArgs = [], context = {} } = {},
) {
  if (!existsSync(resolve(root, 'web/dist/index.html'))) {
    console.error('FAIL: web/dist is not built; run: (cd web && npm run build)');
    process.exit(1);
  }
  let server = null;
  let browser = null;
  let failure = null;
  const logs = [];
  try {
    const port = await freePort();
    const host = bind === '0.0.0.0' ? '127.0.0.1' : bind;
    server = await startServer(serverBinary(), port, bind, env, host);
    browser = await chromium.launch({ headless: true, args: chromiumArgs });
    const errors = [];
    const page = async (shape = null) => {
      const ctx = await browser.newContext(context);
      await ctx.addInitScript(RECORD_RTC);
      await ctx.addInitScript(RECORD_TICK);
      await ctx.addInitScript(SHAPE_RTC, shape);
      const p = await ctx.newPage();
      p.on('pageerror', (e) => errors.push(e.message));
      p.on('console', (m) => {
        if (m.type() === 'warning' || m.type() === 'error') logs.push(`${m.type()}: ${m.text()}`);
      });
      return p;
    };
    await fn({ url: `http://${host}:${port}`, browser, page, logs });
    if (errors.length) throw new Error(`page errors: ${errors.join('; ')}`);
  } catch (e) {
    failure = e;
  } finally {
    if (browser) await browser.close().catch(() => {});
    if (server) await server.stop();
  }
  if (failure) {
    console.error(`FAIL: ${name}\n${failure.stack ?? failure.message}`);
    if (logs.length) console.error(`page console:\n${logs.join('\n')}`);
    console.error(server ? `server log:\n${server.log()}` : '');
    process.exitCode = 1;
    return;
  }
  console.log(`PASS: ${name}`);
}
