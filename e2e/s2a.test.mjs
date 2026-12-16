// S2a: the phone hosts a peer room registered on the laptop's server; the
// laptop finds it in the list and joins. The phone runs the authoritative room
// and fans the match over one WebRTC edge per joiner.

import { runTest } from './harness.mjs';
import { peerRoom } from './rooms.mjs';
import {
  cheat,
  discoveryLinkQr,
  discoveryList,
  fullMatch,
  hostStop,
  lobbyEdits,
  panel,
  pauseResume,
  reconnectEdge,
  reconnectSignal,
  resync,
  stepOutRejoin,
  twoLocalTanks,
} from './steps.mjs';

const devices = Number(process.env.E2E_DEVICES) || 2;

await runTest(
  `S2a: phone-hosted peer room found in the list (${devices} devices)`,
  async (ctx) => {
    const room = await peerRoom(ctx, { devices });
    await lobbyEdits(room);
    await twoLocalTanks(room);
    await fullMatch(room);
    await cheat(room);
    await pauseResume(room);
    await hostStop(room);
    await stepOutRejoin(room);
    await resync(room);
    await reconnectSignal(room);
    await discoveryList(room);
    await discoveryLinkQr(room);
    await panel(room);
    await reconnectEdge(room);
  },
  { bind: '0.0.0.0' },
);
