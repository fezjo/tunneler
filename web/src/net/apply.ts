import { ClientMessage, ServerMessage } from '../proto/tunneler.ts';
import { decodeSpeed } from '../clock.ts';
import { record } from '../pipeline.ts';
import type { NetEvents } from './net.ts';

export interface TickInputs {
  tick: number;
  buttons: number[];
  lag?: number[];
}

/** zlib (RFC1950), matching the server's `compress_to_vec_zlib`. */
export async function inflate(data: Uint8Array): Promise<Uint8Array> {
  const stream = new Blob([new Uint8Array(data)])
    .stream()
    .pipeThrough(new DecompressionStream('deflate'));
  return new Uint8Array(await new Response(stream).arrayBuffer());
}

const KEEPALIVE_MS = 1000;

/// Sends the local buttons when they change, and repeats held ones every
/// second so the server can tell a held key from a dead connection.
export class InputSender {
  private last: number[] = [];
  private sentAt = 0;

  forget(): void {
    this.last = [];
  }

  send(
    buttons: number[],
    tick: number,
    post: (message: ClientMessage) => boolean,
    now = performance.now(),
  ): void {
    const same = buttons.length === this.last.length && buttons.every((b, i) => b === this.last[i]);
    const held = buttons.some((b) => b !== 0);
    if (same && !(held && now - this.sentAt >= KEEPALIVE_MS)) return;
    if (post({ input: { buttons, tick } })) {
      this.last = buttons.slice();
      this.sentAt = now;
    }
  }
}

/** Feed one match message to the client: inputs queue for the sim, a hash is
 * remembered, a snapshot is unpacked. Returns false for lobby traffic. */
export async function applyMatchTraffic(
  msg: ServerMessage,
  pending: TickInputs[],
  events: NetEvents,
): Promise<boolean> {
  if (msg.inputs) {
    pending.push({ tick: msg.inputs.tick, buttons: msg.inputs.buttons, lag: msg.inputs.lag });
    events.inputs();
  } else if (msg.hash) {
    events.hash(msg.hash.tick, msg.hash.value);
  } else if (msg.snapshot?.config) {
    const { config, tick, state: bytes, compressed, restore, periodic } = msg.snapshot;
    events.speed(decodeSpeed(msg.snapshot.speed));
    events.botsFrozen(msg.snapshot.botsFrozen);
    if (periodic && !restore && !events.wantsPeriodicSnapshot(tick)) {
      events.event(`snapshot skip ${tick}`);
      return true;
    }
    const started = performance.now();
    const state = compressed ? await inflate(bytes) : bytes;
    record('inflate', performance.now() - started);
    events.event(
      `snapshot ${periodic ? 'timer' : 'sync'} ${tick} ${(performance.now() - started).toFixed(1)}ms`,
    );
    events.snapshot(config, tick, state, restore, periodic);
  } else if (msg.paused) {
    events.pause(msg.paused.paused, msg.paused.silent);
  } else if (msg.speed) {
    events.speed(decodeSpeed(msg.speed.speed));
  } else if (msg.botsFrozen) {
    events.botsFrozen(msg.botsFrozen.frozen);
  } else if (msg.botDebug) {
    events.botDebug(msg.botDebug.enabled, msg.botDebug.bots, msg.botDebug.tick);
  } else if (msg.mapEdit) {
    events.mapEdit(msg.mapEdit);
  } else if (msg.latency) {
    events.latency(msg.latency.ms, msg.latency.interp, msg.latency.jitter, msg.latency.lag);
  } else if (msg.roundHold) {
    events.between(msg.roundHold.ticksLeft);
  } else {
    return false;
  }
  return true;
}
