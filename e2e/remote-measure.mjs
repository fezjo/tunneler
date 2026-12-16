import { chromium } from 'playwright-core';

const arg = (name, fallback) => {
  const at = process.argv.indexOf(`--${name}`);
  return at >= 0 ? process.argv[at + 1] : fallback;
};

const BASE = arg('url');
if (!BASE) {
  console.error('usage: remote-measure.mjs --url https://host/tunneler [--room CODE] [--role host|guest] [--seconds N]');
  process.exit(2);
}
const URL = BASE.replace(/\/$/, '');
const ROOM = arg('room', 'HMMM');
const ROLE = arg('role', 'host');
const SECONDS = Number(arg('seconds', '60'));
const USER = arg('user', 'tunneler');
const PASS = arg('pass', '');
const EXEC = arg('executable', '');
const KEYS = arg('keys', ROLE === 'host' ? 'KeyD,KeyA' : 'KeyW,KeyS').split(',');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const MAP = process.env.MAP_HOST ? [`--host-resolver-rules=MAP ${process.env.MAP_HOST}`] : [];

const browser = await chromium.launch({
  headless: true,
  args: MAP,
  ...(EXEC ? { executablePath: EXEC } : {}),
});
const ctx = await browser.newContext({
  viewport: { width: 1280, height: 800 },
  ...(USER ? { httpCredentials: { username: USER, password: PASS } } : {}),
});
const page = await ctx.newPage();
const errors = [];
page.on('pageerror', (e) => errors.push(e.message));
page.on('console', (m) => {
  if (m.type() === 'error') errors.push(m.text());
});

if (ROLE === 'host') {
  await page.goto(`${URL}/?measure=1`);
  await page.waitForFunction(
    () => {
      if (document.querySelector('#lobby').hidden) document.querySelector('#menu-play').click();
      return !document.querySelector('#lobby').hidden;
    },
    null,
    { timeout: 20000 },
  );
  await page.locator('#lobby-mode-online').click();
  await page.locator('#lobby-room-input').fill(ROOM);
  await page.locator('#lobby-host').click();
  await page.waitForFunction(
    () => document.querySelector('#lobby-role')?.textContent.includes('you are the host'),
    null,
    { timeout: 30000 },
  );
  console.error(`host: room ${ROOM}`);
  await page.locator('#lobby-ready').click();
  await page.waitForFunction(
    () => {
      const button = document.querySelector('#lobby-start');
      return button && !button.disabled;
    },
    null,
    { timeout: 120000 },
  );
  if (await page.locator('#lobby-start').isVisible().catch(() => false)) {
    await page.locator('#lobby-start').click({ timeout: 5000 }).catch(() => {});
  }
} else {
  let joined = false;
  for (let i = 0; i < 60 && !joined; i++) {
    await page.goto(`${URL}/?measure=1&room=${ROOM}`);
    joined = await page
      .waitForFunction(
        () => {
          const role = document.querySelector('#lobby-role')?.textContent ?? '';
          return !document.querySelector('#lobby').hidden && role.includes('waiting for the host');
        },
        null,
        { timeout: 3000 },
      )
      .then(() => true)
      .catch(() => false);
    if (!joined) await sleep(2000);
  }
  if (!joined) throw new Error(`could not join ${ROOM}; errors: ${errors.join('; ')}`);
  console.error(`join: joined ${ROOM}`);
  if (await page.locator('#lobby-ready').isVisible().catch(() => false)) {
    await page.locator('#lobby-ready').click().catch(() => {});
  }
}

await page.waitForFunction(() => window.__measure?.tick?.p50 != null, null, { timeout: 120000 });
console.error(`${ROLE}: match running, measuring ${SECONDS}s`);
const end = Date.now() + SECONDS * 1000;
for (let i = 0; Date.now() < end; i++) {
  await page.keyboard.down(KEYS[i % KEYS.length]);
  await sleep(250);
  await page.keyboard.up(KEYS[i % KEYS.length]);
  await sleep(250);
}
const report = await page.evaluate(() => window.__measure ?? null);
if (!report) throw new Error(`${ROLE}: no measurement; errors: ${errors.join('; ')}`);
console.log(`REPORT ${JSON.stringify({ role: ROLE, ...report, errors })}`);
console.error(`${ROLE}: done`);
await browser.close();
