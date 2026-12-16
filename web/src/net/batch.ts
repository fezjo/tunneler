import { ServerMessage } from '../proto/tunneler.ts';

const BROADCAST = 1;
const DIRECT = 0;
const BROADCAST_MATCH = 3;

interface Entry {
  tag: number;
  id: number;
  msg: ServerMessage;
}

/// Where a host's batch goes: to every client, to the host's own client, or to
/// another player by id.
export interface Routes {
  broadcast(msg: ServerMessage, match: boolean): void;
  deliver(msg: ServerMessage): void;
  send(id: number, msg: ServerMessage): void;
}

/// Unpacks a `RoomHost` batch: a tag byte, an id for `DIRECT`/`TARGETED`, a
/// `u32` length, then the encoded message.
export function decodeBatch(bytes: Uint8Array): Entry[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const entries: Entry[] = [];
  let i = 0;
  while (i < bytes.length) {
    const tag = bytes[i++];
    let id = 0;
    if (tag !== BROADCAST && tag !== BROADCAST_MATCH) {
      id = view.getUint32(i, true);
      i += 4;
    }
    const len = view.getUint32(i, true);
    i += 4;
    entries.push({ tag, id, msg: ServerMessage.decode(bytes.subarray(i, i + len)) });
    i += len;
  }
  return entries;
}

/// The player id a `RoomHost::join` batch welcomes, so the host can name the
/// edge it just opened.
export function directId(bytes: Uint8Array): number {
  for (const entry of decodeBatch(bytes)) if (entry.tag === DIRECT) return entry.id;
  return 0;
}

export function routeBatch(bytes: Uint8Array, you: number, routes: Routes): void {
  for (const { tag, id, msg } of decodeBatch(bytes)) {
    if (tag === BROADCAST || tag === BROADCAST_MATCH) routes.broadcast(msg, tag === BROADCAST_MATCH);
    else if (id === you) routes.deliver(msg);
    else routes.send(id, msg);
  }
}
