// Prints per-phase client and server timings for a few match setups.
//
//   node e2e/pipeline.mjs
//   PIPELINE_RELEASE=1 node e2e/pipeline.mjs        # representative server build
//   PIPELINE_SAMPLE_MS=30000 node e2e/pipeline.mjs  # longer window
//
// The client side needs the wasm package and web dist built first.

import { randomUUID } from 'node:crypto';
import { existsSync } from 'node:fs';
import { resolve } from 'node:path';
import { chromium } from 'playwright-core';
import {
  RECORD_TICK,
  freePort,
  root,
  serverBinary,
  sleep,
  startServer,
} from './harness.mjs';

const SAMPLE_MS = Number(process.env.PIPELINE_SAMPLE_MS) || 20_000;
const WARMUP_TICKS = 200;
const release = process.env.PIPELINE_RELEASE === '1';

const code = () => randomUUID().replace(/-/g, '').slice(0, 6).toUpperCase();
const round = (value) => (value == null ? '-' : Math.round(value));

async function binary() {
  if (!release) return serverBinary();
  if (!process.env.E2E_SKIP_BUILD) {
    const { spawnSync } = await import('node:child_process');
    const built = spawnSync('cargo', ['build', '-q', '--release', '-p', 'tunneler-net'], {
      cwd: root,
      stdio: 'inherit',
    });
    if (built.status !== 0) throw new Error('cargo build --release failed');
  }
  return resolve(root, 'target/release/tunneler-net');
}

async function newPage(browser) {
  const context = await browser.newContext();
  await context.addInitScript(RECORD_TICK);
  const page = await context.newPage();
  page.on('pageerror', (error) => console.error('page error:', error.message));
  return page;
}

async function enterLocal(page, url) {
  await page.goto(`${url}/?profile=1&measure=1&seed=7`);
  await page.waitForFunction(
    () => {
      if (document.querySelector('#lobby').hidden) document.querySelector('#menu-play').click();
      return !document.querySelector('#lobby').hidden;
    },
    null,
    { timeout: 20_000 },
  );
  await page.locator('#lobby-mode-local').click();
}

async function enterServerRoom(page, url, room) {
  await page.goto(`${url}/?room=${room}&profile=1&measure=1&seed=7`);
  await page.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20_000 });
  await page.waitForFunction(
    () => document.querySelector('#lobby-role')?.textContent.includes('you are the host'),
    null,
    { timeout: 15_000 },
  );
}

/// Steps a `-`/`+` counter to `want`, by its exact button title.
async function setCounter(page, label, want) {
  const value = await page.evaluate(
    ({ label, want }) => {
      let value = null;
      for (let i = 0; i < 50; i++) {
        const buttons = [...document.querySelectorAll('button')];
        const plus = buttons.find((button) => button.title === `More ${label}`);
        const minus = buttons.find((button) => button.title === `Less ${label}`);
        const read = Number((plus?.previousElementSibling ?? minus?.nextElementSibling)?.textContent);
        if (!Number.isFinite(read)) break;
        value = read;
        if (value === want) break;
        const step = value < want ? plus : minus;
        if (!step || step.disabled) break;
        step.click();
      }
      return value;
    },
    { label, want },
  );
  if (value !== want) throw new Error(`counter "${label}" is ${value}, wanted ${want}`);
}

async function harden(page) {
  await setCounter(page, 'teams', 4);
  await setCounter(page, 'map width', 2048);
  await setCounter(page, 'map height', 2048);
  await setCounter(page, 'terrain complexity', 100);
  const toggles = await page.evaluate(() => {
    const seen = { water: false, lava: false };
    for (const input of document.querySelectorAll('#lobby-map input[type=checkbox]')) {
      const name = input.parentElement?.textContent?.trim().toLowerCase();
      if (name !== 'water' && name !== 'lava') continue;
      if (!input.checked) {
        input.checked = true;
        input.dispatchEvent(new Event('change', { bubbles: true }));
      }
      seen[name] = input.checked;
    }
    return seen;
  });
  if (!toggles.water || !toggles.lava) {
    throw new Error(`water/lava not enabled: ${JSON.stringify(toggles)}`);
  }
}

async function sample(page, { warmup = true } = {}) {
  if (warmup) {
    await page.waitForFunction((ticks) => window.__tick >= ticks, WARMUP_TICKS, {
      timeout: 30_000,
    });
  }
  await page.evaluate(() => window.__pipeline.clear());
  await sleep(SAMPLE_MS);
  return page.evaluate(() => ({
    pipeline: window.__pipeline.report(),
    measure: window.__measure ?? null,
  }));
}

function print(label, report) {
  console.log(`\n== ${label} ==`);
  console.log(report.pipeline);
  const measure = report.measure;
  if (measure) {
    const frames = measure.frames;
    console.log(
      `measure frames p50 ${round(frames.p50)} p95 ${round(frames.p95)} ` +
        `p99 ${round(frames.p99)} p997 ${round(frames.p997)} p100 ${round(frames.max)} ms; ` +
        `tick lag p99 ${round(measure.tick?.p99)} p997 ${round(measure.tick?.p997)} max ${round(measure.tick?.max)}; ` +
        `rtt p50 ${round(measure.rtt?.p50)} p95 ${round(measure.rtt?.p95)} p99 ${round(measure.rtt?.p99)}`,
    );
  }
}

async function main() {
  if (!existsSync(resolve(root, 'web/dist/index.html'))) {
    throw new Error('web/dist is not built; run: (cd web && npm run build)');
  }
  const port = await freePort();
  const server = await startServer(await binary(), port, '127.0.0.1', {
    TUNNELER_PROFILE: '1',
  });
  const url = `http://127.0.0.1:${port}`;
  let browser = null;
  let logged = 0;
  let warmupDropped = false;
  const serverLines = () => {
    const log = server.log();
    const fresh = log.slice(logged);
    logged = log.length;
    const lines = fresh.split('\n').filter((line) => line.startsWith('profile '));
    const starts = lines
      .map((line, index) => (line.includes(' work tick ') ? index : -1))
      .filter((index) => index >= 0);
    const cut = starts.length > 1 ? Math.max(0, starts[1] - 1) : 0;
    warmupDropped = cut > 0;
    return lines.slice(cut).join('\n');
  };
  const windowCount = () =>
    server
      .log()
      .split('\n')
      .filter((line) => line.includes('profile ') && line.includes(' work tick ')).length;
  const waitForWindows = async (want) => {
    for (let i = 0; i < 60; i++) {
      if (windowCount() >= want) return;
      await sleep(250);
    }
    throw new Error(`server printed ${windowCount()} profile windows, wanted ${want}`);
  };
  try {
    browser = await chromium.launch({ headless: true });
    const classic = await newPage(browser);
    await classic.goto(`${url}/?profile=1&measure=1&seed=7`);
    await classic.waitForFunction(
      () => {
        if (!window.__tick || window.__tick <= 40) {
          const menu = document.querySelector('#menu');
          if (menu && !menu.hidden) document.querySelector('#menu-classic').click();
          return false;
        }
        return true;
      },
      null,
      { timeout: 30_000 },
    );
    print('local 2 humans', await sample(classic));
    await classic.context().close();

    const localBots = await newPage(browser);
    await enterLocal(localBots, url);
    await harden(localBots);
    await setCounter(localBots, 'human', 1);
    await setCounter(localBots, 'GBOT', 4);
    await localBots.locator('#lobby-start').click();
    print('local 1 human + 4 goodboy bots', await sample(localBots));
    await localBots.context().close();

    const serverBots = await newPage(browser);
    await enterServerRoom(serverBots, url, code());
    await harden(serverBots);
    await setCounter(serverBots, 'GBOT', 4);
    await serverBots.locator('#lobby-start').click();
    const firstWindow = windowCount();
    await waitForWindows(firstWindow + 1);
    const report = await sample(serverBots, { warmup: false });
    await waitForWindows(firstWindow + 1 + Math.ceil(SAMPLE_MS / 5_000));
    print('server 1 human + 4 goodboy bots', report);
    const lines = serverLines();
    if (lines) {
      const note = warmupDropped ? ' (warmup window omitted)' : '';
      console.log(`\n== server ${release ? 'release' : 'debug'}${note} ==\n${lines}`);
    }
    await serverBots.context().close();
  } finally {
    if (browser) await browser.close().catch(() => {});
    await server.stop();
  }
}

await main();
