// The host moves a server lobby to a direct peer room and back. Every guest
// follows with its name and ready flag, and the old server room empties.

import { roleText, runTest } from './harness.mjs';

const DEVICES = Number(process.env.E2E_DEVICES ?? 2);
const ROOM = `MOVE${DEVICES}`;

const roomOf = (page) => page.evaluate(() => window.__room());

async function openRoom(page, url) {
  await page.goto(`${url}/?room=${ROOM}&debug=1`);
  await page.locator('#lobby-presence').waitFor({ state: 'visible', timeout: 20000 });
}

const seated = ({ name, ready }) => {
  const room = window.__room();
  const me = room.state?.players.find((player) => player.id === room.you);
  return me?.names[0] === name && me.ready === ready;
};

async function move(pages, button, kind) {
  const old = (await roomOf(pages[0])).room;
  await pages[0].evaluate((selector) => document.querySelector(selector).click(), button);
  for (const page of pages) {
    await page.waitForFunction(
      ({ old, kind }) => {
        const room = window.__room();
        return room.kind === kind && room.room && room.room !== old;
      },
      { old, kind },
      { timeout: 30000 },
    );
  }
  const rooms = new Set(await Promise.all(pages.map(async (page) => (await roomOf(page)).room)));
  if (rooms.size !== 1) throw new Error(`the ${kind} move split the lobby: ${[...rooms]}`);
  for (const [i, guest] of pages.slice(1).entries()) {
    await guest.waitForFunction(seated, { name: `GUEST${i + 1}`, ready: true }, { timeout: 10000 });
  }
}

await runTest(`moves a ${DEVICES}-client lobby server -> peer -> server`, async ({ url, page }) => {
  const host = await page();
  await openRoom(host, url);
  await host.waitForFunction(roleText, 'you are the host', { timeout: 20000 });
  const pages = [host];
  for (let i = 1; i < DEVICES; i++) {
    const guest = await page();
    await openRoom(guest, url);
    await guest.waitForFunction(roleText, 'waiting for the host', { timeout: 20000 });
    const { you } = await roomOf(guest);
    await guest.evaluate(
      ({ key, name }) => {
        const input = document.querySelector(`#lobby-board .tank-name-input[data-key="${key}"]`);
        input.value = name;
        input.dispatchEvent(new Event('change', { bubbles: true }));
      },
      { key: `${you}:0`, name: `GUEST${i}` },
    );
    await guest.locator('#lobby-ready').click();
    await guest.waitForFunction(seated, { name: `GUEST${i}`, ready: true }, { timeout: 10000 });
    pages.push(guest);
  }
  if (!(await pages[1].locator('#lobby-transport-peer').isDisabled()))
    throw new Error('a guest could switch the room');

  await move(pages, '#lobby-transport-peer', 'peer');
  await host.waitForFunction(
    async (room) => {
      const rooms = await (await fetch('/rooms')).json();
      return !rooms.some((entry) => entry.code === room && entry.players > 0);
    },
    ROOM,
    { timeout: 30000, polling: 1000 },
  );
  await move(pages, '#lobby-transport-server', 'server');
});
