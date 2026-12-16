// Runs each requested e2e scenario in its own process at two and three
// devices, and reports each result, so one failure does not hide the others.
// Runs go E2E_JOBS at a time; each scenario keeps its own server on a free
// port. With no arguments it runs the default pass; scenarios that are not
// part of it are listed with a reason and run by naming them.

import { spawn, spawnSync } from 'node:child_process';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const defaults = [
  'render.test.mjs',
  'zoom.test.mjs',
  'touch-cheats.test.mjs',
  'cheat-keys.test.mjs',
  'live.test.mjs',
  'frame-latency.test.mjs',
  'prediction.test.mjs',
  'prediction-latejoin.test.mjs',
  'prediction-flip.test.mjs',
  'prediction-channels.test.mjs',
  'prediction-late-input.test.mjs',
  'prediction-panes.test.mjs',
  'prediction-terrain.test.mjs',
  'option-override.test.mjs',
  's1.test.mjs',
  's2a.test.mjs',
  'room-move.test.mjs',
  'outage.test.mjs',
  'host-server.test.mjs',
  'lan.test.mjs',
  'server-list.test.mjs',
  'pinned-server.test.mjs',
];
const ignored = new Map([
  ['tunnel.test.mjs', 'needs the internet, cloudflared and about eight minutes'],
]);
const devices = [2, 3];
const threeOnly = new Set(['tunnel.test.mjs']);
const timeouts = new Map([['tunnel.test.mjs', 900_000]]);
const once = new Set([
  'render.test.mjs',
  'zoom.test.mjs',
  'touch-cheats.test.mjs',
  'cheat-keys.test.mjs',
  'live.test.mjs',
  'frame-latency.test.mjs',
  'prediction.test.mjs',
  'prediction-latejoin.test.mjs',
  'prediction-flip.test.mjs',
  'prediction-channels.test.mjs',
  'prediction-late-input.test.mjs',
  'prediction-panes.test.mjs',
  'prediction-terrain.test.mjs',
  'option-override.test.mjs',
]);

const chosen = process.argv.slice(2);
const tests = chosen.length ? chosen : defaults;
const jobs = Math.max(1, Number(process.env.E2E_JOBS) || 3);
const timeout = (test) => Number(process.env.E2E_TIMEOUT) || (timeouts.get(test) ?? 300_000);
const retries = Number(process.env.E2E_RETRIES ?? 0);

if (!process.env.E2E_SKIP_BUILD) {
  const built = spawnSync('cargo', ['build', '-q', '-p', 'tunneler-net'], {
    cwd: resolve(here, '..'),
    stdio: 'inherit',
  });
  if (built.status !== 0) process.exit(1);
}

/// Each run leads its own process group, so a timeout or Ctrl-C also takes its
/// server and that server's cloudflared.
const live = new Set();
const killGroup = (child) => {
  try {
    process.kill(-child.pid, 'SIGKILL');
  } catch {}
};
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    for (const child of live) killGroup(child);
    process.exit(130);
  });
}

const run = (test, count) =>
  new Promise((done) => {
    const started = Date.now();
    const child = spawn(process.execPath, [resolve(here, test)], {
      env: { ...process.env, E2E_DEVICES: String(count), E2E_SKIP_BUILD: '1' },
      stdio: ['ignore', 'pipe', 'pipe'],
      detached: true,
    });
    live.add(child);
    let output = '';
    const limit = timeout(test);
    const timer = setTimeout(() => {
      output += `killed after the ${limit / 1000}s timeout\n`;
      killGroup(child);
    }, limit);
    child.stdout.on('data', (data) => (output += data));
    child.stderr.on('data', (data) => (output += data));
    child.on('error', (error) => (output += `${error.message}\n`));
    child.on('close', (status) => {
      clearTimeout(timer);
      live.delete(child);
      done({ test, count, status, output, ms: Date.now() - started });
    });
  });

const counts = (test) => (once.has(test) ? [devices[0]] : threeOnly.has(test) ? [3] : devices);
const runs = tests.flatMap((test) => counts(test).map((count) => ({ test, count })));
const results = [];
const report = ({ test, count, status, output, ms }) => {
  process.stdout.write(output);
  const verdict = status === 0 ? 'PASS' : status === 77 ? 'SKIP' : 'FAIL';
  console.log(`${verdict}  ${test}  devices=${count}  ${(ms / 1000).toFixed(1)}s`);
};
async function worker() {
  while (runs.length > 0) {
    const { test, count } = runs.shift();
    const result = await run(test, count);
    results.push(result);
    report(result);
  }
}
await Promise.all(Array.from({ length: Math.min(jobs, runs.length) }, worker));

const failed = (result) => result.status !== 0 && result.status !== 77;
for (let left = retries; left > 0; left--) {
  const retry = results.filter(failed);
  if (retry.length === 0) break;
  for (const previous of retry) {
    console.log(`RETRY  ${previous.test}  devices=${previous.count}`);
    const result = await run(previous.test, previous.count);
    results[results.indexOf(previous)] = result;
    report(result);
  }
}

results.sort((a, b) => tests.indexOf(a.test) - tests.indexOf(b.test) || a.count - b.count);
console.log('\n=== e2e summary ===');
for (const { test, count, status } of results) {
  const verdict = status === 0 ? 'PASS' : status === 77 ? 'SKIP' : 'FAIL';
  console.log(`${verdict}  ${test}  devices=${count}`);
}
if (!chosen.length) {
  for (const [test, reason] of ignored) console.log(`SKIP  ${test} (${reason})`);
}
process.exitCode = results.some(({ status }) => status !== 0 && status !== 77) ? 1 : 0;
