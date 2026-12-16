import './ts-hooks.mjs';
import { readFileSync } from 'node:fs';
import * as wasm from '../../src/wasm/pkg/tunneler_wasm.js';

wasm.initSync({
  module: readFileSync(new URL('../../src/wasm/pkg/tunneler_wasm_bg.wasm', import.meta.url)),
});

export const { RoomHost, Game } = wasm;
export const { Cheat, ClientMessage, Config, ServerMessage, CheatOp } = await import('../../src/proto/tunneler.ts');
export const { OnlineSim } = await import('../../src/online.ts');
export const { applyRecorded } = await import('../../src/replay/replay.ts');
export const { applyMatchTraffic, InputSender } = await import('../../src/net/apply.ts');
export const { directId, routeBatch } = await import('../../src/net/batch.ts');
export const { HostTicker } = await import('../../src/net/hostclock.ts');
export const { configKey } = await import('../../src/configkey.ts');
export const { TICKS_PER_SECOND } = await import('../../src/clock.ts');
export const { BTN_UP, BTN_DOWN, BTN_LEFT, BTN_RIGHT, BTN_FIRE } = await import('../../src/wire.ts');
export const { TANK_STRIDE } = await import('../../src/wire.ts');
export const { editRules } = await import('../../src/rules.ts');
