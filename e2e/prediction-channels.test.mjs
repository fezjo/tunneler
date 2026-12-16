// Prediction has to be correct on every channel: the tank a client moves must
// reach the host and every other client, and every client's confirmed sim must
// match at the same tick. A moving local tank must keep moving through a link
// stall, and must not be pulled back while the key is held.

import { roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'CHANNELS';
const KEYS = [
  { key: 'ArrowRight', axis: 0, sign: 1 },
  { key: 'ArrowLeft', axis: 0, sign: -1 },
  { key: 'ArrowDown', axis: 1, sign: 1 },
  { key: 'ArrowUp', axis: 1, sign: -1 },
];
const OPPOSITE = {
  ArrowRight: 'ArrowLeft',
  ArrowLeft: 'ArrowRight',
  ArrowDown: 'ArrowUp',
  ArrowUp: 'ArrowDown',
};
const PHASES = [
  { name: '10 ms', shape: { latency: 10 } },
  { name: '100 ms', shape: { latency: 100 } },
  { name: '300 ms', shape: { latency: 300 } },
  { name: '500 ms', shape: { latency: 500 } },
  { name: '100 ms + spikes', shape: { latency: 100, jitter: 10, spike: 500, every: 500 } },
];

const stateOf = (page) => page.evaluate(() => window.__state?.() ?? null);
const tankAt = (page, tick) => page.evaluate((tick) => window.__tankAt?.(tick) ?? null, tick);

let wire;

function position(tanks, slot) {
  const at = slot * wire.tankStride;
  return [tanks[at + wire.x], tanks[at + wire.y]];
}

const OFFLINE = { latency: 0, jitter: 0, spike: 0, every: 0 };

async function setShape(page, shape) {
  await page.evaluate(
    (shape) => window.__setup?.({ shape: { enabled: true, ...shape } }),
    shape,
  );
}

async function enablePrediction(host, guests) {
  for (const page of [host, ...guests]) {
    await page.evaluate(() => {
      const details = document.querySelector('#lobby-advanced')?.closest('details');
      if (details) details.open = true;
    });
  }
  await host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]')
    .check();
  for (const guest of guests) {
    const box = guest
      .locator('#lobby-advanced label', { hasText: 'predict local tank' })
      .locator('input[type=checkbox]');
    for (let i = 0; i < 100; i++) {
      if (await box.isChecked()) break;
      await sleep(50);
    }
    if (!(await box.isChecked())) throw new Error('a guest did not adopt the room prediction');
  }
}

/// Press each direction until the tank's confirmed position changes, so a
/// blocked base wall does not look like a broken channel.
async function findDirection(page, slot) {
  const before = await stateOf(page);
  for (const direction of KEYS) {
    const start = position(before.tanks, slot);
    await page.keyboard.down(direction.key);
    await sleep(450);
    await page.keyboard.up(direction.key);
    await sleep(450);
    const after = await stateOf(page);
    const end = position(after?.tanks ?? before.tanks, slot);
    const moved = Math.abs(end[0] - start[0]) + Math.abs(end[1] - start[1]);
    if (moved >= 3) return direction;
  }
  throw new Error('no direction moved the tank');
}

async function waitTicks(pages, tick) {
  for (const page of pages) await page.waitForFunction(tickAtLeast, tick, { timeout: 30000 });
}

async function probeMotion(page) {
  await page.evaluate(() => {
    window.__probe = {
      samples: [],
      stop: false,
      base: window.__xy(window.__prediction?.()?.predicted?.[0]),
    };
    const frame = () => {
      const info = window.__prediction?.();
      if (info) {
        window.__probe.samples.push({
          at: performance.now(),
          predictedTick: info.predictedTick,
          predicted: window.__xy(info.predicted?.[0]),
          confirmed: window.__xy(info.confirmed?.[0]),
        });
      }
      if (!window.__probe.stop) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
}

async function stopProbe(page) {
  return page.evaluate(() => {
    window.__probe.stop = true;
    return window.__probe;
  });
}

await runTest('every prediction channel agrees and never stalls', async ({ url, page }) => {
  const host = await page();
  const first = await page();
  const second = await page();
  const pages = [host, first, second];

  await host.goto(`${url}/?room=${ROOM}&debug=1`);
  await host.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  for (const other of [first, second]) {
    await other.goto(`${url}/?room=${ROOM}&debug=1`);
    await other.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
    await other.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
  }
  await enablePrediction(host, [first, second]);
  for (const other of [first, second]) await other.locator('#lobby-ready').click();
  await host.locator('#lobby-ready').click();
  await waitTicks(pages, 60);
  wire = await host.evaluate(() => window.__wire);

  await host.evaluate(() => window.__setup?.({ emptyMap: true }));
  await sleep(1000);

  const states = await Promise.all(pages.map(stateOf));
  const slots = states.map((state) => state.slots[0]);
  const directions = [];
  for (let i = 0; i < pages.length; i++) {
    directions.push(await findDirection(pages[i], slots[i]));
    await sleep(300);
  }

  for (let phaseIndex = 0; phaseIndex < PHASES.length; phaseIndex++) {
    const phase = PHASES[phaseIndex];

    for (let i = 0; i < pages.length; i++) {
      const page = pages[i];
      const slot = slots[i];
      await setShape(page, phase.shape);
      await sleep(1200);
      const chosen = directions[i];
      const direction =
        phaseIndex % 2 === 0
          ? chosen
          : KEYS.find((candidate) => candidate.key === OPPOSITE[chosen.key]);
      const before = await stateOf(page);
      const startTick = before.tick;
      const start = position(before.tanks, slot);

      await probeMotion(page);
      await page.evaluate(() => {
        window.__keyAt = 0;
        window.addEventListener(
          'keydown',
          () => {
            if (window.__keyAt === 0) window.__keyAt = performance.now();
          },
          { once: true },
        );
      });
      await page.keyboard.down(direction.key);
      await sleep(1400);
      await page.keyboard.up(direction.key);
      await sleep(900);
      const { samples, base } = await stopProbe(page);
      if (base === null) throw new Error(`${phase.name}: the copy had no tank at the press`);

      const movedAt = samples.find(
        (sample) =>
          sample.predicted !== null &&
          (sample.predicted[direction.axis] - base[direction.axis]) * direction.sign >= 1,
      );
      if (movedAt === undefined) {
        throw new Error(`${phase.name}: a local tank never moved in its predicted sim`);
      }
      const keyAt = await page.evaluate(() => window.__keyAt);
      if (keyAt === 0) throw new Error(`${phase.name}: the key press never reached the page`);
      const responseMs = movedAt.at - keyAt;
      if (responseMs > 250) {
        throw new Error(`${phase.name}: local tank answered after ${responseMs.toFixed(0)} ms`);
      }
      const confirmedMovedAt = samples.find(
        (sample) =>
          sample.confirmed !== null &&
          (sample.confirmed[direction.axis] - start[direction.axis]) * direction.sign >= 1,
      );
      if (confirmedMovedAt === undefined) {
        throw new Error(`${phase.name}: the confirmed tank never moved`);
      }
      if (phase.shape.latency >= 200) {
        const confirmedMs = confirmedMovedAt.at - keyAt;
        if (responseMs + 50 > confirmedMs) {
          throw new Error(
            `${phase.name}: prediction answered at ${responseMs.toFixed(0)} ms, ` +
              `the confirmed tick at ${confirmedMs.toFixed(0)} ms`,
          );
        }
      }

      let longest = 0;
      let lastTick = null;
      for (const sample of samples) {
        if (sample.predictedTick !== null) {
          if (lastTick !== null && sample.predictedTick > lastTick.predictedTick) {
            longest = Math.max(longest, sample.at - lastTick.at);
          }
          lastTick = sample;
        }
      }
      if (longest > 220) {
        throw new Error(`${phase.name}: the predicted tick froze for ${longest.toFixed(0)} ms`);
      }

      let extreme = base[direction.axis];
      let backwards = 0;
      let backPixels = 0;
      let extra = 0;
      let previous = null;
      for (const sample of samples) {
        if (sample.predicted === null) continue;
        const value = sample.predicted[direction.axis];
        if (previous !== null) {
          const elapsed = sample.at - previous.at;
          const due = elapsed / (1000 / 72);
          const ticked = sample.predictedTick - previous.predictedTick;
          extra = Math.max(extra, ticked - due);
        }
        previous = sample;
        if ((value - extreme) * direction.sign < 0) {
          backwards += 1;
          backPixels += Math.abs(value - extreme);
        }
        extreme = direction.sign > 0 ? Math.max(extreme, value) : Math.min(extreme, value);
      }
      if (extra > 5) {
        throw new Error(
          `${phase.name}: the predicted copy jumped ${extra.toFixed(1)} ticks ahead of the clock`,
        );
      }
      if (backwards > 4 || backPixels > 24) {
        throw new Error(
          `${phase.name}: the predicted tank rubber-banded ${backwards} times, ${backPixels} px`,
        );
      }

      await waitTicks(pages, startTick + 40);
      const settled = await page.evaluate(() => {
        const info = window.__prediction?.();
        return {
          confirmed: window.__xy(info?.confirmed?.[0]),
          predicted: window.__xy(info?.predicted?.[0]),
        };
      });
      if (
        settled.confirmed !== null &&
        settled.predicted !== null &&
        (settled.confirmed[0] !== settled.predicted[0] ||
          settled.confirmed[1] !== settled.predicted[1])
      ) {
        throw new Error(
          `${phase.name}: the stopped tank stayed apart ` +
            `${settled.predicted} vs confirmed ${settled.confirmed}`,
        );
      }
      const current = await Promise.all(pages.map(stateOf));
      const tick = Math.min(...current.map((state) => state.tick)) - 4;
      const frames = await Promise.all(pages.map((p) => tankAt(p, tick)));
      if (frames.some((frame) => frame === null)) {
        throw new Error(`${phase.name}: a client had no state for tick ${tick}`);
      }
      for (let k = 1; k < frames.length; k++) {
        for (let at = 0; at < frames[0].length; at++) {
          if (frames[k][at] !== frames[0][at]) {
            throw new Error(
              `${phase.name}: clients differ at tick ${tick}, slot ${Math.floor(at / wire.tankStride)} ` +
                `field ${at % wire.tankStride}: ${frames[0][at]} vs ${frames[k][at]}`,
            );
          }
        }
      }

      const end = position(frames[0], slot);
      const travelled = (end[direction.axis] - start[direction.axis]) * direction.sign;
      if (travelled < 2) {
        throw new Error(
          `${phase.name}: the moved tank did not reach the other clients (${travelled} px)`,
        );
      }
      await setShape(page, OFFLINE);
    }
  }

  const guest = pages[1];
  await guest.evaluate(() => {
    window.__resume = { last: null, lastAt: 0, maxJump: 0, on: true };
    const frame = () => {
      const now = performance.now();
      const tick = window.__prediction?.()?.predictedTick ?? null;
      if (tick !== null) {
        if (window.__resume.last !== null && tick > window.__resume.last) {
          const due = (now - window.__resume.lastAt) / (1000 / 72);
          window.__resume.maxJump = Math.max(
            window.__resume.maxJump,
            tick - window.__resume.last - due,
          );
        }
        window.__resume.last = tick;
        window.__resume.lastAt = now;
      }
      if (window.__resume.on) requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  await host.evaluate(() => window.__setup?.({ paused: true }));
  await sleep(1500);
  await host.evaluate(() => window.__setup?.({ paused: false }));
  await sleep(1000);
  const jump = await guest.evaluate(() => {
    window.__resume.on = false;
    return window.__resume.maxJump;
  });
  if (jump > 4) {
    throw new Error(`the predicted copy jumped ${jump.toFixed(1)} ticks over the pause`);
  }
});
