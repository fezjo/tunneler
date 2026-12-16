// The "what every scenario must exercise" checklist, one plain function per
// item. Each takes a room handle from `rooms.mjs`, works in the lobby it finds,
// starts a match when it needs one, and leaves the room in the lobby (except
// `reconnectEdge`, which deliberately strands the last joiner).

import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import {
  connectedRemoteType,
  gameChannelsOpen,
  hasGameChannel,
  lobbyVisible,
  readHashes,
  roleText,
  sleep,
  tickAtLeast,
} from './harness.mjs';
import { enterOnlineLobby, joinListedRoom } from './rooms.mjs';

const jsqr = readFileSync(createRequire(import.meta.url).resolve('jsqr'), 'utf8');
const TICKS_PER_SECOND = 72;
const PROPAGATION_MS = 20_000;
const CLEAR = 'Clear all dirt';

const tickOf = (page) => page.evaluate(() => window.__tick);
const statusText = (page) => page.evaluate(() => document.querySelector('#status')?.textContent ?? '');
const allTicks = (room) => Promise.all(room.pages.map(tickOf));
const allHashes = (room) => Promise.all(room.pages.map(readHashes));

const commonTicks = (hashes) => {
  const [first, ...rest] = hashes;
  return Object.keys(first)
    .filter((t) => rest.every((h) => t in h))
    .map(Number)
    .sort((a, b) => a - b);
};
const latestCommon = (hashes, above = -1) => {
  const ticks = commonTicks(hashes).filter((tick) => tick > above);
  return ticks.length ? ticks[ticks.length - 1] : null;
};

const tankCount = (page) =>
  page.evaluate(() => {
    return window.__confirmed().tank_data().length / 7;
  });

const roomPlayers = (page, code) =>
  page.evaluate(async (want) => {
    const rooms = await (await fetch('/rooms')).json();
    return rooms.find((r) => r.code === want)?.players ?? -1;
  }, code);

const roomInfo = (page, code) =>
  page.evaluate(async (want) => {
    const rooms = await (await fetch('/rooms')).json();
    const r = rooms.find((x) => x.code === want);
    return r ? { players: r.players, kind: r.kind } : null;
  }, code);

async function resetRecording(room) {
  for (const p of room.pages) {
    await p.evaluate(() => {
      window.__hashes = {};
      window.__inputs = {};
      window.__tick = -1;
    });
  }
}

async function startMatch(room) {
  await resetRecording(room);
  for (const p of room.pages) {
    if (await p.evaluate(lobbyVisible)) await p.locator('#lobby-ready').click();
  }
  for (const p of room.pages) await p.waitForFunction(tickAtLeast, 40, { timeout: 30000 });
}

async function endMatch(room) {
  const stop = room.host.locator('#pause-stop');
  for (let i = 0; i < 5 && !(await stop.isVisible()); i++) {
    await room.host.keyboard.press('Escape');
    await sleep(150);
  }
  await stop.click();
  for (const p of room.pages) await p.waitForFunction(lobbyVisible, null, { timeout: 10000 });
}

async function inStep(room, above = -1) {
  const deadline = Date.now() + 15000;
  let observed = null;
  for (;;) {
    const hashes = await allHashes(room);
    const tick = latestCommon(hashes, above);
    if (tick !== null) {
      const values = hashes.map((h) => h[tick]);
      observed = { tick, values };
      if (new Set(values).size === 1) return tick;
    }
    if (Date.now() > deadline) {
      if (observed) {
        throw new Error(`worlds differ at tick ${observed.tick}: ${observed.values.join(', ')}`);
      }
      throw new Error(
        above < 0
          ? 'the pages never hashed a common tick'
          : `the pages never hashed a common tick above ${above}`,
      );
    }
    await sleep(250);
  }
}

const badge = (page, cls, text) =>
  page.waitForFunction(
    (want) => document.querySelector(`#lobby-board .badge.${want.cls}`)?.textContent === want.text,
    { cls, text },
    { timeout: PROPAGATION_MS },
  );

const hostSprite = (page) =>
  page.evaluate(() => {
    const row = [...document.querySelectorAll('#lobby-board .tank-row')].find((r) =>
      r.querySelector('.badge.host'),
    );
    return row?.querySelector('.tank-sprite')?.style.backgroundImage ?? '';
  });

const spriteHash = (sprite) => {
  let hash = 0x811c9dc5;
  for (let i = 0; i < sprite.length; i++) {
    hash = Math.imul(hash ^ sprite.charCodeAt(i), 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, '0');
};

const readyRows = (page, count) =>
  page.waitForFunction(
    (want) =>
      document.querySelectorAll('#lobby-board .tank-row.ready:not(:has(.badge.bot))').length === want,
    count,
    { timeout: PROPAGATION_MS },
  );

const boardRows = (page) => page.locator('#lobby-board .tank-row').count();

const roundsToWin = (page) =>
  page.evaluate(
    () =>
      document
        .querySelector('button[title="More rounds to win"]')
        ?.closest('.board-group')
        ?.querySelector('b')?.textContent ?? '',
  );

/// The lobby: a bot seat, a rename, a team move, a colour, an option, a ready
/// toggle, then a force-start with no one ready. Postcondition: everyone is
/// back in the lobby after a match that ran in step.
export async function lobbyEdits(room) {
  const host = room.host;
  const guest = room.guests[0];
  const pages = room.pages;

  const rounds = await roundsToWin(guest);
  if (rounds === '') throw new Error('the guest board shows no rounds-to-win counter');
  await guest
    .locator('button[title="More rounds to win"]')
    .dispatchEvent('pointerdown', { button: 0 });
  if ((await roundsToWin(guest)) !== rounds) {
    throw new Error('a disabled step button changed a host-only option for the guest');
  }

  await host.locator('button[title="More GBOT"]').dispatchEvent('pointerdown', { button: 0 });
  for (const p of pages) await badge(p, 'bot', 'GBOT');

  await host
    .locator('.tank-row')
    .filter({ has: host.locator('.badge.host') })
    .locator('.tank-name-input')
    .evaluate((input) => {
      input.value = 'HOSTIE';
      input.dispatchEvent(new Event('change', { bubbles: true }));
    });
  for (const p of pages) {
    await p.waitForFunction(
      () =>
        [...document.querySelectorAll('#lobby-board .tank-name-input, #lobby-board .tank-name')].some(
          (e) => (e.value ?? e.textContent).includes('HOSTIE'),
        ),
      null,
      { timeout: PROPAGATION_MS },
    );
  }

  const other = host.locator('.tank-row').filter({ hasNot: host.locator('.badge.host') }).first();
  await other.locator('.team-pick').click();
  await other.locator('.team-menu button[title="Team 2"]').click();
  for (const p of [host, guest]) {
    await p.waitForFunction(
      () => [...document.querySelectorAll('#lobby-board .team-pick')].some((b) => b.textContent === 'T2'),
      null,
      { timeout: PROPAGATION_MS },
    );
  }
  const own = host.locator('.tank-row').filter({ has: host.locator('.badge.host') });
  const wasSprite = await hostSprite(host);
  await own.locator('.popup > button.tank-sprite').click();
  const colour = own.locator('.color-menu button.tank-sprite:not(.on)').first();
  const colourName = await colour.getAttribute('title');
  await colour.click();
  const settled = async () => {
    const now = await Promise.all(pages.map(hostSprite));
    return now[0] !== '' && now[0] !== wasSprite && new Set(now).size === 1;
  };
  let matched = false;
  const colourDeadline = Date.now() + PROPAGATION_MS;
  while (Date.now() < colourDeadline) {
    if (await settled()) {
      matched = true;
      break;
    }
    await sleep(200);
  }
  if (!matched) {
    const now = await Promise.all(pages.map(hostSprite));
    throw new Error(
      `${colourName} did not reach everyone: ${now.map(spriteHash).join(', ')}`,
    );
  }

  await host.locator('button[aria-label="Shuffle the tanks over the teams"]').click();

  await host
    .locator('#lobby-rules label.opt', { hasText: 'mines' })
    .locator('input[type=checkbox]')
    .check();
  for (const p of pages) {
    await p.waitForFunction(
      () =>
        [...document.querySelectorAll('#lobby-rules label.opt')]
          .find((l) => l.textContent.includes('mines'))
          ?.querySelector('input')?.checked === true,
      null,
      { timeout: PROPAGATION_MS },
    );
  }

  await guest.locator('#lobby-ready').click();
  await guest.waitForFunction(
    () => document.querySelector('#lobby-ready').textContent === 'UNREADY',
    null,
    { timeout: PROPAGATION_MS },
  );
  await host.waitForFunction(
    () => document.querySelectorAll('#lobby-board .tank-row.ready:not(:has(.badge.bot))').length > 0,
    null,
    { timeout: PROPAGATION_MS },
  );
  await guest.locator('#lobby-ready').click();
  await readyRows(host, 0);

  const rows = await boardRows(host);
  const disabled = await host.locator('#lobby-start').evaluate((b) => b.disabled);
  if (disabled) throw new Error('START is disabled with every team occupied and no one ready');
  await resetRecording(room);
  await host.locator('#lobby-start').click();
  for (const p of pages) await p.waitForFunction(tickAtLeast, 40, { timeout: 30000 });

  for (const [i, p] of pages.entries()) {
    const n = await tankCount(p);
    if (n !== rows) throw new Error(`page ${i} sim has ${n} tanks, the lobby board listed ${rows}`);
  }
  await inStep(room);
  await endMatch(room);
}

/// A device driving two local tanks: a guest grows to two, force-start, both
/// sims hold the extra tank and stay in step while the guest drives both.
/// Postcondition: back in the lobby, in step.
export async function twoLocalTanks(room) {
  const host = room.host;
  const guest = room.guests[0];

  await guest.locator('button[title="More local human"]').dispatchEvent('pointerdown', { button: 0 });
  await host.waitForFunction(
    () => document.querySelector('#lobby-board .badge.locals')?.textContent === '\u00d72',
    null,
    { timeout: PROPAGATION_MS },
  );

  const rows = await boardRows(host);
  await resetRecording(room);
  await host.locator('#lobby-start').click();
  for (const p of room.pages) await p.waitForFunction(tickAtLeast, 40, { timeout: 30000 });
  for (const [i, p] of room.pages.entries()) {
    const n = await tankCount(p);
    if (n !== rows) throw new Error(`page ${i} sim has ${n} tanks, the lobby board listed ${rows}`);
  }

  const before = await allTicks(room);
  await guest.keyboard.down('KeyW');
  await guest.keyboard.down('ArrowUp');
  await sleep(600);
  await guest.keyboard.up('KeyW');
  await guest.keyboard.up('ArrowUp');
  const after = await allTicks(room);
  for (const [i] of room.pages.entries()) {
    if (!(after[i] > before[i])) throw new Error(`page ${i} sim stalled while driving: ${before[i]}->${after[i]}`);
  }
  await inStep(room);
  await endMatch(room);
}

/// A full match: every tick advances on every page, and the periodic hashes
/// agree. Postcondition: back in the lobby, in step.
export async function fullMatch(room) {
  await startMatch(room);
  const before = await allTicks(room);
  await sleep(500);
  const after = await allTicks(room);
  for (const [i] of room.pages.entries()) {
    if (!(after[i] > before[i])) throw new Error(`page ${i} sim stalled: ${before[i]}->${after[i]}`);
  }
  await inStep(room);
  await endMatch(room);
}

/// A host cheat: the host runs `Clear all dirt`, every page reaches the same
/// changed hash, and a non-host palette never finds it. Postcondition: back in
/// the lobby.
export async function cheat(room) {
  await startMatch(room);
  await inStep(room);
  const host = room.host;
  const guest = room.guests[0];

  const openPalette = async (page) => {
    await page.keyboard.press('Backquote');
    await page.locator('#palette-list li').first().waitFor({ state: 'visible', timeout: 5000 });
  };
  const search = async (page, text) => {
    await page.locator('#palette-input').fill(text);
    return page.locator('#palette-list li').allTextContents();
  };
  const simTools = ['Freeze bots', 'Step ticks', 'Save snapshot', 'Set speed'];
  const requireSimTools = async (page, who) => {
    for (const name of simTools) {
      const items = await search(page, name);
      if (!items.some((text) => text.includes(name))) {
        throw new Error(`${who} palette lost ${name}: ${items.join(' | ')}`);
      }
    }
  };
  const forbidSimTools = async (page, who) => {
    for (const name of simTools) {
      const items = await search(page, name);
      if (items.some((text) => text.includes(name))) {
        throw new Error(`${who} palette lists the host-only cheat ${name}: ${items.join(' | ')}`);
      }
    }
  };

  const h0 = await readHashes(host);
  const g0 = await readHashes(guest);
  const t0 = latestCommon([h0, g0]);
  if (t0 === null) throw new Error('no hashed tick common to both pages before the cheat');
  if (h0[t0] !== g0[t0]) {
    throw new Error(`worlds already differ at tick ${t0}: host ${h0[t0]}, guest ${g0[t0]}`);
  }
  const v0 = h0[t0];

  await openPalette(host);
  await requireSimTools(host, 'host');
  await search(host, CLEAR);
  await host.locator('#palette-list li', { hasText: CLEAR }).click();
  await openPalette(host);
  const top = await host.locator('#palette-list li').first().textContent();
  if (top?.includes(CLEAR) !== true) {
    throw new Error(`the used cheat is not on top of the palette: ${top}`);
  }
  await host.keyboard.press('Escape');

  const advancePast = async (after) => {
    const deadline = Date.now() + 15000;
    for (;;) {
      const h = await readHashes(host);
      const g = await readHashes(guest);
      const t = latestCommon([h, g]);
      if (t !== null && t > after) return { t, h, g };
      if (Date.now() > deadline) throw new Error(`no common tick past ${after} within 15s`);
      await sleep(250);
    }
  };

  const { t: t1, h: h1, g: g1 } = await advancePast(t0);
  if (h1[t1] !== g1[t1]) {
    throw new Error(`cheat did not reach the guest: tick ${t1} host ${h1[t1]}, guest ${g1[t1]}`);
  }
  if (h1[t1] === v0) throw new Error(`cheat changed nothing: hash ${v0} still current at tick ${t1}`);
  await advancePast(t1);

  await openPalette(guest);
  const items = await search(guest, CLEAR);
  if (items.some((text) => text.includes(CLEAR))) {
    throw new Error(`guest palette lists the server-only cheat: ${items.join(' | ')}`);
  }
  await forbidSimTools(guest, 'guest');
  await guest.keyboard.press('Escape');
  await endMatch(room);
}

/// Pause and resume: every sim freezes while paused and advances again after.
/// Postcondition: back in the lobby.
export async function pauseResume(room) {
  await startMatch(room);
  await room.host.keyboard.press('Escape');
  await room.host.locator('#pause-toggle').click();
  for (const p of room.guests) await p.locator('#pause').waitFor({ state: 'visible', timeout: 5000 });

  let paused = await allTicks(room);
  for (let i = 0; ; i++) {
    await sleep(200);
    const next = await allTicks(room);
    if (next.every((tick, page) => tick === paused[page])) break;
    if (i === 50) throw new Error(`the pages never went quiet after pausing: ${next.join(', ')}`);
    paused = next;
  }

  const preResume = await allTicks(room);
  await room.host.locator('#pause-toggle').click();
  for (const [i, p] of room.pages.entries()) {
    try {
      await p.waitForFunction((tick) => window.__tick > tick, preResume[i], { timeout: 10000 });
    } catch {
      throw new Error(`page ${i} did not resume: ${preResume[i]}->${await tickOf(p)}`);
    }
  }
  await endMatch(room);
}

/// The host stopping the match: everyone lands back in the lobby. Starts its
/// own match, so it is independent of what ran before.
export async function hostStop(room) {
  await startMatch(room);
  await endMatch(room);
}

/// The host steps out, changes live options and the roster, and rejoins. The
/// canvas must keep drawing and the sim must resume. Postcondition: lobby.
export async function hostLiveOptions(room) {
  await startMatch(room);
  const host = room.host;
  const guest = room.guests[0];

  await host.keyboard.press('Escape');
  await host.locator('#pause').waitFor({ state: 'visible', timeout: 5000 });
  await host.locator('#pause-quit').click();
  await host.locator('#lobby-rejoin').waitFor({ state: 'visible', timeout: 5000 });

  await host.locator('label[title="See only the cone you face"] select').selectOption('2');
  await host.getByTitle('More fov').click();
  await host.locator('label[title="Lay mines in the dirt"] input').check();
  const rows = await boardRows(host);
  await host.getByTitle('More GBOT').click();
  await host.waitForFunction(
    (n) => document.querySelectorAll('#lobby-board .tank-row').length === n + 1,
    rows,
    { timeout: PROPAGATION_MS },
  );

  const frozen = await tickOf(host);
  await host.locator('#lobby-rejoin').click();
  try {
    await host.waitForFunction((t) => window.__tick > t, frozen, { timeout: 15000 });
  } catch {
    throw new Error(
      `host never resumed after rejoin: frozen ${frozen}, #status ${await statusText(host)}`,
    );
  }

  const painted = await host.evaluate(() => {
    const canvases = [...document.querySelectorAll('.panes canvas')].filter(
      (canvas) => canvas.offsetParent !== null,
    );
    for (const canvas of canvases) {
      const data = canvas.getContext('2d').getImageData(0, 0, canvas.width, canvas.height).data;
      for (let i = 0; i < data.length; i += 4) {
        if (data[i] || data[i + 1] || data[i + 2]) return true;
      }
    }
    return false;
  });
  if (!painted) throw new Error('the game canvas stayed black after rejoin');

  const guestTick = await tickOf(guest);
  await sleep(400);
  if ((await tickOf(guest)) <= guestTick) throw new Error('guest stalled while the host edited');

  await inStep(room, await tickOf(host));
  await endMatch(room);
}

async function stepRoundsToWin(room, title) {
  const before = await roundsToWin(room.guests[0]);
  await room.host.locator(`button[title="${title}"]`).dispatchEvent('pointerdown', { button: 0 });
  await room.guests[0]
    .locator('.board-group:has(button[title="More rounds to win"]) b')
    .filter({ hasNotText: new RegExp(`^${before}$`) })
    .waitFor({ timeout: PROPAGATION_MS });
}

/// A player stepping out of the running match to the lobby and rejoining from a
/// snapshot, then out of a between-round summary, so the Proboj room's
/// one-round match gets a second round. Postcondition: back in the lobby.
export async function stepOutRejoin(room) {
  await stepRoundsToWin(room, 'More rounds to win');
  await startMatch(room);
  const host = room.host;
  const guest = room.guests[0];

  await guest.keyboard.press('Escape');
  await guest.locator('#pause').waitFor({ state: 'visible', timeout: 5000 });
  await guest.locator('#pause-quit').click();
  await guest.locator('#lobby-rejoin').waitFor({ state: 'visible', timeout: 5000 });
  if (!(await guest.evaluate(lobbyVisible))) throw new Error('#lobby is not visible after quit');

  const frozen = await tickOf(guest);
  await sleep(600);
  const still = await tickOf(guest);
  if (still > frozen) throw new Error(`guest tick advanced while out: ${frozen}->${still}`);

  const hostBefore = await tickOf(host);
  try {
    await host.waitForFunction((t) => window.__tick > t, hostBefore, { timeout: 5000 });
  } catch {
    throw new Error(`host tick stalled while guest out: ${hostBefore}->${await tickOf(host)}`);
  }

  const rejoinTick = await tickOf(host);
  await guest.locator('#lobby-rejoin').click();
  try {
    await guest.waitForFunction((t) => window.__tick > t, still, { timeout: 15000 });
  } catch {
    throw new Error(`guest never resumed after rejoin: frozen ${still}, #status ${await statusText(guest)}`);
  }
  const stepTick = await inStep(room, rejoinTick);
  console.log(`stepOutRejoin: host tick ${rejoinTick}, common tick ${stepTick}`);

  // Stepping out from the between-round summary must reveal the lobby, not
  // leave the summary page sitting on top of it.
  await host.keyboard.press('Backquote');
  await host.locator('#palette-list li').first().waitFor({ state: 'visible', timeout: 5000 });
  await host.locator('#palette-input').fill('wins round');
  await host.locator('#palette-list li', { hasText: 'Team 1' }).click();
  await guest.locator('#round-screen').waitFor({ state: 'visible', timeout: 60000 });
  await guest.keyboard.press('Escape');
  await guest.locator('#pause').waitFor({ state: 'visible', timeout: 5000 });
  await guest.locator('#pause-quit').click();
  await guest.locator('#lobby-rejoin').waitFor({ state: 'visible', timeout: 5000 });
  if (!(await guest.evaluate(() => document.querySelector('#round-screen').hidden))) {
    throw new Error('#round-screen stayed over the lobby after quitting from the summary');
  }
  await endMatch(room);
  await stepRoundsToWin(room, 'Less rounds to win');
}

/// Resync: the joiner's terrain is cleared behind the room's back. The next
/// hash catches it and its resync snapshot heals it. Postcondition: back in the
/// lobby, in step.
export async function resync(room) {
  await startMatch(room);
  await inStep(room);
  const host = room.host;
  const guest = room.guests[0];

  let hostHashes = await readHashes(host);
  let guestHashes = await readHashes(guest);
  if (commonTicks([hostHashes, guestHashes]).every((t) => hostHashes[t] !== guestHashes[t])) {
    throw new Error('no common agreeing tick before the perturbation');
  }

  for (let i = 0; i < 400; i++) {
    const at = await tickOf(guest);
    if (at % 360 >= 5 && at % 360 <= 60) break;
    await sleep(20);
  }
  const perturbed = await guest.evaluate(() => {
    const game = window.__confirmed();
    const before = game.hash32();
    const clearDirt = new Uint8Array([0x08, 0xb3, 0x02]); // Cheat { op: MAP_CLEAR_DIRT = 307 }
    for (let i = 0; i < 3; i++) game.apply_cheat(clearDirt);
    return { tick: window.__tick, changed: before !== game.hash32() };
  });
  if (!perturbed.changed) throw new Error('clearing dirt did not change the world');
  const perturbedAt = perturbed.tick;

  const before = await allTicks(room);
  const started = Date.now();
  let healed = [];
  while (Date.now() - started < 4000) {
    const now = [await readHashes(host), await readHashes(guest)];
    healed = commonTicks(now).filter((t) => t > perturbedAt && now[0][t] === now[1][t]);
    if (healed.length > 0) break;
    await sleep(50);
  }
  const took = Date.now() - started;
  if (healed.length === 0) {
    throw new Error(`no common tick ${took} ms after the perturbation at ${perturbedAt}`);
  }
  if (took > 3000) {
    throw new Error(`healing took ${took} ms after the perturbation at ${perturbedAt}`);
  }
  await sleep(300);
  hostHashes = await readHashes(host);
  guestHashes = await readHashes(guest);
  const last = latestCommon([hostHashes, guestHashes], perturbedAt);
  if (last === null || hostHashes[last] !== guestHashes[last]) {
    throw new Error(`still diverged at tick ${last}: host ${hostHashes[last]}, guest ${guestHashes[last]}`);
  }
  const after = await allTicks(room);
  for (const [i] of room.pages.entries()) {
    if (!(after[i] > before[i])) throw new Error(`page ${i} stalled while healing: ${before[i]}->${after[i]}`);
  }
  await endMatch(room);
}

/// The server socket dropping: the client shows reconnecting, reconnects to the
/// same seat, and the match runs on. Server carrier only.
export async function reconnectServer(room) {
  await startMatch(room);
  const host = room.host;
  const guest = room.guests[0];

  const hostBefore = await tickOf(host);
  const closed = await guest.evaluate(() => {
    const socket = (window.__sockets || [])[0];
    if (!socket) return false;
    socket.close();
    return true;
  });
  if (!closed) throw new Error('no server socket was recorded to close');

  try {
    await guest.waitForFunction(() => window.__reconnecting, null, { timeout: 5000 });
  } catch {
    throw new Error(`#status never showed reconnecting, shows: ${await statusText(guest)}`);
  }

  await sleep(300);
  const frozen = await tickOf(guest);
  try {
    await guest.waitForFunction((t) => window.__tick > t, frozen, { timeout: 15000 });
  } catch {
    throw new Error(`guest never re-entered the match: frozen ${frozen}, #status ${await statusText(guest)}`);
  }

  const players = await roomPlayers(guest, room.code);
  if (players !== room.pages.length) {
    throw new Error(`room holds ${players} players after reconnect, expected ${room.pages.length}`);
  }
  const hostAfter = await tickOf(host);
  if (hostAfter <= hostBefore) throw new Error(`host tick stalled during reconnect: ${hostBefore}->${hostAfter}`);
  await inStep(room);
  await endMatch(room);
}

const signalCount = (page) => page.evaluate(() => (window.__signals || []).length);
const dropMainSignal = (page, code) =>
  page.evaluate((want) => {
    const socket = (window.__signals || []).find(
      (s) => new URL(s.url).searchParams.get('room') === want && s.readyState === WebSocket.OPEN,
    );
    if (!socket) return false;
    socket.close();
    return true;
  }, code);
const signallingReopened = (page, before) =>
  page.waitForFunction(
    (n) =>
      (window.__signals || []).length > n &&
      (window.__signals || []).some((s) => s.readyState === WebSocket.OPEN),
    before,
    { timeout: 10000 },
  );

/// The signalling socket dropping, on the host and on a joiner: the established
/// peer edges are left alone and the match runs on. Peer carrier only.
export async function reconnectSignal(room) {
  await startMatch(room);
  const host = room.host;
  const joiners = room.guests;

  const serverSockets = await host.evaluate(() => (window.__serverSockets || []).length);
  if (serverSockets !== 0) {
    throw new Error(`a peer host opened ${serverSockets} /ws server sockets, expected none`);
  }

  const before = await allTicks(room);
  const pcsBefore = await Promise.all(joiners.map((p) => p.evaluate(() => window.__pcs.length)));
  const hostSignals = await signalCount(host);
  if (!(await dropMainSignal(host, room.code))) {
    throw new Error('no host signalling socket was recorded to close');
  }
  await signallingReopened(host, hostSignals);
  await sleep(3000);
  const afterHostDrop = await allTicks(room);
  for (const [i] of room.pages.entries()) {
    if (afterHostDrop[i] <= before[i]) {
      throw new Error(`page ${i} tick stalled after the host signalling drop: ${before[i]}->${afterHostDrop[i]}`);
    }
  }
  for (const [i, p] of joiners.entries()) {
    const pcs = await p.evaluate(() => window.__pcs.length);
    if (pcs !== pcsBefore[i]) {
      throw new Error(`a joiner built a new edge after the host signalling drop: ${pcsBefore[i]}->${pcs} pcs`);
    }
  }
  await inStep(room);
  for (const p of joiners) await p.waitForFunction(hasGameChannel, null, { timeout: 5000 });

  const joiner = joiners[0];
  const jBefore = await tickOf(joiner);
  if (!(await dropMainSignal(joiner, room.code))) {
    throw new Error('no joiner signalling socket was recorded to close');
  }
  await sleep(3000);
  if ((await tickOf(joiner)) <= jBefore) {
    throw new Error(`joiner tick stalled after its signalling drop: ${jBefore}->${await tickOf(joiner)}`);
  }
  await joiner.waitForFunction(hasGameChannel, null, { timeout: 5000 });
  await inStep(room);
  await endMatch(room);
}

/// A peer edge dropping: the host and the other joiners carry the match on.
/// Peer carrier only. Terminal: the dropped joiner is not brought back.
export async function reconnectEdge(room) {
  await startMatch(room);
  const client = room.guests[room.guests.length - 1];
  const survivors = room.pages.filter((p) => p !== client);

  const before = await Promise.all(survivors.map(tickOf));
  await client.evaluate(() =>
    (window.__channels || []).filter((c) => c.label === 'game').forEach((c) => c.close()),
  );
  await room.host.waitForFunction(gameChannelsOpen, room.guests.length - 1, { timeout: 15000 });
  await sleep(1000);
  const after = await Promise.all(survivors.map(tickOf));
  for (const [i] of survivors.entries()) {
    if (!(after[i] > before[i])) throw new Error(`survivor ${i} stalled after a peer edge dropped`);
  }
  if (survivors.length > 1) {
    const hashes = await Promise.all(survivors.map(readHashes));
    const tick = latestCommon(hashes);
    if (tick === null) throw new Error('the survivors never hashed a common tick');
    const values = hashes.map((h) => h[tick]);
    if (new Set(values).size !== 1) {
      throw new Error(`survivors differ at tick ${tick}: ${values.join(', ')}`);
    }
  }
  for (const p of room.guests.filter((p) => p !== client)) {
    await p.waitForFunction(hasGameChannel, null, { timeout: 5000 });
  }
}

async function waitForPlayers(room, page, expected) {
  for (let i = 0; i < 120; i++) {
    const info = await roomInfo(page, room.code);
    if (info && info.players === expected) return;
    await sleep(250);
  }
  throw new Error(
    `room ${room.code} lists ${JSON.stringify(await roomInfo(page, room.code))}, expected ${expected} players`,
  );
}

async function waitForRows(room, expected) {
  await room.host.waitForFunction(
    (want) => document.querySelectorAll('#lobby-board .tank-row').length === want,
    expected,
    { timeout: 30000 },
  );
}

async function leaveRoom(room, page, expectedRows) {
  await page.locator('#lobby-leave').click();
  await page.locator('#lobby-join').waitFor({ state: 'visible', timeout: 8000 });
  await waitForRows(room, expectedRows);
  await page.context().close();
}

/// Discovery by the room list: a device with no code finds the room, joins,
/// leaves, and rejoins from the list; the room releases the seat each time and
/// the fresh edge carries the lobby. Postcondition: the probe is closed and the
/// room holds its original pages.
export async function discoveryList(room) {
  const base = room.pages.length;
  const baseRows = await boardRows(room.host);

  const probe = await room.ctx.page();
  if (room.tunnelUrl) await probe.route('http://localhost:1989/**', (route) => route.abort());
  await enterOnlineLobby(probe, room.tunnelUrl ?? room.url);
  await joinListedRoom(probe, room.code);
  await waitForRows(room, baseRows + 1);
  if (room.kind === 'server') await waitForPlayers(room, probe, base + 1);

  await probe.locator('#lobby-leave').click();
  await probe.locator('#lobby-join').waitFor({ state: 'visible', timeout: 8000 });
  if (await probe.evaluate(() => !document.querySelector('#lobby-presence')?.hidden)) {
    throw new Error('the guest still shows the in-room panel after leaving');
  }
  await waitForRows(room, baseRows);
  if (room.kind === 'server') await waitForPlayers(room, probe, base);

  await joinListedRoom(probe, room.code);
  await waitForRows(room, baseRows + 1);
  if (room.kind === 'peer') {
    const info = await roomInfo(probe, room.code);
    if (!info || info.kind !== 'peer') {
      throw new Error(`/rooms does not list ${room.code} as a peer room: ${JSON.stringify(info)}`);
    }
  }

  await probe.locator('#lobby-ready').click();
  await probe.waitForFunction(
    () => document.querySelector('#lobby-ready').textContent === 'UNREADY',
    null,
    { timeout: 8000 },
  );
  await room.host.waitForFunction(
    () => document.querySelectorAll('#lobby-board .tank-row.ready:not(:has(.badge.bot))').length > 0,
    null,
    { timeout: 8000 },
  );
  await probe.locator('#lobby-ready').click();
  await leaveRoom(room, probe, baseRows);
}

async function decodeSvg(page, svg) {
  const dataUrl = `data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}`;
  return page.evaluate(async (url) => {
    const img = new Image();
    await new Promise((ok, bad) => {
      img.onload = ok;
      img.onerror = () => bad(new Error('the svg failed to load as an image'));
      img.src = url;
    });
    const size = 512;
    const canvas = document.createElement('canvas');
    canvas.width = size;
    canvas.height = size;
    const ctx = canvas.getContext('2d');
    ctx.fillStyle = '#fff';
    ctx.fillRect(0, 0, size, size);
    ctx.drawImage(img, 0, 0, size, size);
    const { data, width, height } = ctx.getImageData(0, 0, size, size);
    return jsQR(data, width, height)?.data ?? null;
  }, dataUrl);
}

/// Discovery by link and QR: every drawn code decodes to the link the panel
/// prints next to it, names the room, and opening it lands in the room.
/// Postcondition: the QR overlay is closed and the scan page is closed.
export async function discoveryLinkQr(room) {
  const host = room.host;
  await host.locator('#lobby-qr').click();
  await host.locator('#qr-codes .qr-code').first().waitFor({ state: 'visible', timeout: 10000 });
  await host.addScriptTag({ content: jsqr });

  const codes = await host.evaluate(() =>
    [...document.querySelectorAll('#qr-codes .qr-code')].map((box) => ({
      label: box.querySelector('.qr-label')?.textContent ?? '',
      url: box.querySelector('.qr-url')?.textContent ?? '',
      svg: box.querySelector('.qr-image svg')?.outerHTML ?? null,
    })),
  );
  if (codes.length === 0) throw new Error('the QR panel drew no codes');

  const wantDirect = room.kind === 'peer';
  for (const [i, c] of codes.entries()) {
    if (!c.svg) throw new Error(`code ${i} (${c.label}) has no svg`);
    const decoded = await decodeSvg(host, c.svg);
    if (decoded === null) throw new Error(`jsQR could not decode code ${i} (${c.label})`);
    if (decoded !== c.url) {
      throw new Error(
        `code ${i} (${c.label}) decodes to ${JSON.stringify(decoded)}, the panel prints ${JSON.stringify(c.url)}`,
      );
    }
    const link = new URL(decoded);
    if (link.protocol !== 'http:' && link.protocol !== 'https:') {
      throw new Error(`code ${i} (${c.label}) is not an http(s) link: ${decoded}`);
    }
    if (link.searchParams.get('room') !== room.code) {
      throw new Error(
        `code ${i} (${c.label}) points at room ${JSON.stringify(link.searchParams.get('room'))}, ` +
          `the host is in ${JSON.stringify(room.code)}`,
      );
    }
  }
  const joinLink = codes
    .map((c) => c.url)
    .find((url) => url.includes(`room=${room.code}`) && (!wantDirect || url.includes('direct=1')));
  if (!joinLink) throw new Error(`no ${room.kind} join code among ${JSON.stringify(codes)}`);

  await host.locator('#qr-close').click();
  await host.locator('#qr').waitFor({ state: 'hidden', timeout: 5000 });

  const baseRows = await boardRows(host);
  const scan = await room.ctx.page();
  await scan.route('http://localhost:1989/**', (route) => route.abort());
  await scan.goto(joinLink);
  await scan.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
  await scan.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
  const joined = await scan.evaluate(() => ({
    room: new URLSearchParams(location.search).get('room'),
    direct: new URLSearchParams(location.search).get('direct'),
  }));
  if (joined.room !== room.code) {
    throw new Error(`opening the code landed in room ${JSON.stringify(joined.room)}, not ${JSON.stringify(room.code)}`);
  }
  if (wantDirect && joined.direct !== '1') {
    throw new Error(`the peer join code landed without direct=1: ${JSON.stringify(joined)}`);
  }
  await leaveRoom(room, scan, baseRows);
}

/// Discovery by a host reload: reloading the host page keeps the room and the
/// host's seat, and the match runs on in step with the other devices. Server
/// carrier only; a peer room lives in the host's browser.
export async function hostReload(room) {
  await startMatch(room);
  const host = room.host;
  const rows = await boardRows(host);
  const sprite = await hostSprite(host);

  await host.reload();
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  await waitForRows(room, rows);
  const reloadedSprite = await hostSprite(host);
  if (sprite === '' || reloadedSprite !== sprite) {
    throw new Error(
      `the host row changed after the reload: ${spriteHash(sprite)} -> ${spriteHash(reloadedSprite)}`,
    );
  }

  const info = await roomInfo(host, room.code);
  if (!info || info.players !== room.pages.length) {
    throw new Error(
      `after the host reload room ${room.code} lists ${JSON.stringify(info)}, ` +
        `expected ${room.pages.length} players`,
    );
  }

  const before = await allTicks(room);
  await sleep(500);
  const after = await allTicks(room);
  for (const [i] of room.pages.entries()) {
    if (!(after[i] > before[i])) {
      throw new Error(`page ${i} stalled after the host reload: ${before[i]}->${after[i]}`);
    }
  }
  await inStep(room);
  await endMatch(room);
}

/// The connection panel: exactly the expected path is marked in use, it claims
/// the game, and the ICE pair the data uses matches it. On a server room there
/// is no ICE pair to compare.
export async function panel(room) {
  const host = room.host;
  await host.evaluate(() => {
    document.querySelector('#lobby-peers').open = true;
  });
  await host.waitForFunction(
    (want) =>
      [...document.querySelectorAll('#lobby-peer-body .conn-row')].some(
        (row) =>
          row.querySelector('.conn-name')?.textContent === want && row.classList.contains('chosen'),
      ),
    room.expectedPath,
    { timeout: 20000 },
  );

  const rows = await host.evaluate(() =>
    [...document.querySelectorAll('#lobby-peer-body .conn-row')].map((row) => ({
      name: row.querySelector('.conn-name')?.textContent ?? '',
      used: row.classList.contains('chosen'),
      status: row.querySelector('.conn-status')?.textContent ?? '',
    })),
  );
  const used = rows.filter((row) => row.used);
  if (used.length !== 1 || used[0].name !== room.expectedPath) {
    throw new Error(`expected exactly the ${room.expectedPath} row in use, got ${JSON.stringify(rows)}`);
  }
  if (!used[0].status.includes('the game')) {
    throw new Error(`the in-use row does not claim the game: ${JSON.stringify(used[0])}`);
  }
  if (room.expectedPath !== 'SERVER RELAY') {
    const type = await connectedRemoteType(host);
    if (type !== 'host') throw new Error(`expected a host ICE pair, got ${JSON.stringify(type)}`);
    if (room.guests[0]) {
      const joinType = await connectedRemoteType(room.guests[0]);
      if (joinType !== 'host') {
        throw new Error(`expected a host ICE pair on a joiner, got ${JSON.stringify(joinType)}`);
      }
    }
  }
}
