// A pane that follows a remote player is that player's view. Its own tank is
// the camera anchor, so it is drawn on the confirmed tile; every other tank in
// that pane comes from the interpolated stream. The local pane keeps the
// predicted local tank and interpolates the remote one.

import { roleText, runTest, sleep, tickAtLeast } from './harness.mjs';

const ROOM = 'PANES';

await runTest('a remote pane anchors its tank and interpolates the rest', async ({ url, page }) => {
  const host = await page();
  const guest = await page();
  await host.goto(`${url}/?room=${ROOM}&debug=1`);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await guest.goto(`${url}/?room=${ROOM}&debug=1`);
  await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });

  await host.evaluate(() => {
    const details = document.querySelector('#lobby-advanced')?.closest('details');
    if (details) details.open = true;
  });
  await host
    .locator('#lobby-advanced label', { hasText: 'predict local tank' })
    .locator('input[type=checkbox]')
    .check();
  await host.locator('#lobby-ready').click();
  await guest.locator('#lobby-ready').click();
  for (const p of [host, guest]) await p.waitForFunction(tickAtLeast, 60, { timeout: 30000 });
  const key = await guest.evaluate(() => {
    const state = window.__state();
    const slot = state?.slots?.[0] ?? 1;
    const wire = window.__wire;
    const x = state.tanks[slot * wire.tankStride + wire.x];
    const y = state.tanks[slot * wire.tankStride + wire.y];
    const solid = (c) => wire.solid.includes(c);
    const options = [
      ['ArrowRight', x + 1, y],
      ['ArrowDown', x, y + 1],
      ['ArrowLeft', x - 1, y],
      ['ArrowUp', x, y - 1],
    ];
    return options.find(([, nx, ny]) => !solid(window.__terrainAt(nx, ny)))?.[0] ?? 'ArrowRight';
  });
  await guest.locator('body').click({ position: { x: 10, y: 10 } });
  const sampling = host.evaluate(async () => {
    window.__panes = [];
    window.__watchPanes = true;
    await new Promise((r) => setTimeout(r, 400));
    window.__watchPanes = false;
    return window.__panes;
  });
  await guest.keyboard.down(key);
  await sleep(500);
  await guest.keyboard.up(key);
  const panes = await sampling;

  const byPane = new Map();
  for (const entry of panes) {
    if (!byPane.has(entry.pane)) {
      byPane.set(entry.pane, {
        paneTank: entry.paneTank,
        poses: new Map(),
        offsets: [],
        follow: [],
      });
    }
    const pane = byPane.get(entry.pane);
    pane.poses.set(entry.tank, entry.pose);
    if (entry.tank === entry.paneTank) {
      pane.offsets.push(entry.x - entry.camX);
      pane.follow.push(`${entry.x},${entry.y}`);
    }
  }
  const localPane = [...byPane.values()].find((pane) => pane.paneTank === 0);
  const remotePane = [...byPane.values()].find((pane) => pane.paneTank === 1);
  if (!localPane || !remotePane) throw new Error(`missing panes: ${JSON.stringify([...byPane])}`);

  if (localPane.poses.get(0) !== null) {
    throw new Error('the local pane interpolated the predicted local tank');
  }
  if (localPane.poses.get(1)?.interpolated !== true) {
    throw new Error('the local pane did not interpolate the remote tank');
  }
  const localInRemote = remotePane.poses.get(0);
  if (localInRemote === null || localInRemote.interpolated !== true) {
    throw new Error('the remote pane drew the local tank outside the interpolated stream');
  }
  if (remotePane.poses.get(1) !== null) {
    throw new Error('the remote pane interpolated the tank its camera follows');
  }
  if (new Set(remotePane.follow).size < 2) {
    throw new Error('the followed tank never moved, so the camera was not tested');
  }
  const spread = Math.max(...remotePane.offsets) - Math.min(...remotePane.offsets);
  if (spread > 0) {
    throw new Error(`the followed tank drifted ${spread} tiles against its camera`);
  }

  // A spectator cannot predict, but the room's prediction means its remote
  // tanks still come from the interpolated stream.
  const spectator = await page();
  await spectator.goto(`${url}/?room=${ROOM}&spectate=1&debug=1`);
  await spectator.waitForFunction(tickAtLeast, 60, { timeout: 30000 });
  await sleep(300);
  const info = await spectator.evaluate(() => window.__prediction?.() ?? null);
  if (info === null) throw new Error('the spectator has no game');
  if (info.predicting !== false) throw new Error('the spectator started a predicted copy');
  if (info.remoteInterp !== true) throw new Error('the spectator did not interpolate remote tanks');
  const spectatorPanes = await spectator.evaluate(async () => {
    window.__panes = [];
    window.__watchPanes = true;
    await new Promise((r) => setTimeout(r, 200));
    window.__watchPanes = false;
    return window.__panes;
  });
  const spectatorByPane = new Map();
  for (const entry of spectatorPanes) {
    if (!spectatorByPane.has(entry.pane)) {
      spectatorByPane.set(entry.pane, { paneTank: entry.paneTank, poses: new Map() });
    }
    spectatorByPane.get(entry.pane).poses.set(entry.tank, entry.pose);
  }
  if (spectatorByPane.size === 0) throw new Error('the spectator drew no tanks');
  for (const pane of spectatorByPane.values()) {
    if (pane.poses.get(pane.paneTank) !== null) {
      throw new Error('the spectator pane interpolated the tank its camera follows');
    }
    for (const [tank, pose] of pane.poses) {
      if (tank !== pane.paneTank && (pose === null || pose.interpolated !== true)) {
        throw new Error('the spectator drew a tank outside the interpolated stream');
      }
    }
  }
});
