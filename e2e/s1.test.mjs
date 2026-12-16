// S1: the laptop runs the server and hosts the room; the phone opens the
// laptop's address, finds the room in the list and joins. Server carrier.

import { runTest } from './harness.mjs';
import { serverRoom } from './rooms.mjs';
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
  reconnectServer,
  resync,
  stepOutRejoin,
  twoLocalTanks,
} from './steps.mjs';

const devices = Number(process.env.E2E_DEVICES) || 2;

await runTest(
  `S1: laptop server room, phone joins from the list (${devices} devices)`,
  async (ctx) => {
    const room = await serverRoom(ctx, { devices });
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
  },
  { bind: '0.0.0.0' },
);
