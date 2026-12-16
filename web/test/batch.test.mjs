import './netcode/ts-hooks.mjs';
import test from 'node:test';
import assert from 'node:assert/strict';
const { routeBatch } = await import('../src/net/batch.ts');
const { ServerMessage } = await import('../src/proto/tunneler.ts');

const TARGETED = 2;

function entry(tag, id, msg) {
  const body = ServerMessage.encode(msg).finish();
  const out = new Uint8Array(9 + body.length);
  const view = new DataView(out.buffer);
  out[0] = tag;
  view.setUint32(1, id, true);
  view.setUint32(5, body.length, true);
  out.set(body, 9);
  return out;
}

test('a targeted message for the host reaches the host and no edge', () => {
  const seen = [];
  routeBatch(entry(TARGETED, 1, { error: { message: 'x' } }), 1, {
    broadcast: () => seen.push('broadcast'),
    deliver: () => seen.push('deliver'),
    send: (id) => seen.push(`send ${id}`),
  });
  assert.deepEqual(seen, ['deliver']);
});
