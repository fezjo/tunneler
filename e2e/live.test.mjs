// The host steps out of a running match, changes view and simulation options
// plus the bot roster from the lobby, and rejoins while the canvas keeps drawing.

import { runTest } from './harness.mjs';
import { serverRoom } from './rooms.mjs';
import { hostLiveOptions } from './steps.mjs';

await runTest(
  'host changes options and roster from the lobby mid-match',
  async (ctx) => {
    const room = await serverRoom(ctx, { devices: 2 });
    await hostLiveOptions(room);
  },
  { bind: '0.0.0.0' },
);
