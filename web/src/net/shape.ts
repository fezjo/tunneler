interface NetShape {
  enabled: boolean;
  latency: number;
  jitter: number;
  loss: number;
  down: number;
  up: number;
  /// Extra round-trip latency added for two display frames each `every` ms.
  spike: number;
  every: number;
}

const OFF: NetShape = {
  enabled: false,
  latency: 0,
  jitter: 0,
  loss: 0,
  down: 0,
  up: 0,
  spike: 0,
  every: 0,
};

export const SHAPE_MAX = {
  latency: 500,
  jitter: 250,
  loss: 100,
  down: 1_000_000,
  up: 1_000_000,
  spike: 500,
  every: 10_000,
};

/// How long a spike lasts: two display frames at 60 Hz.
const SPIKE_MS = 34;

export const shape: NetShape = { ...OFF };

let epoch = 0;

/// Bumped whenever a condition changes, so a latency window can drop samples
/// taken under the old conditions instead of reporting them for seconds.
export function shapeEpoch(): number {
  return epoch;
}

function bumpShapeEpoch(): void {
  epoch++;
}

function markShapeChanged(): void {
  shape.enabled = true;
  bumpShapeEpoch();
}

export function setShapeEnabled(on: boolean): void {
  if (shape.enabled === on) return;
  shape.enabled = on;
  bumpShapeEpoch();
  if (!on) flushShape();
}

const RETRANSMIT_MS = [250, 500, 1000];
const MAX_QUEUED = 256;
const MAX_QUEUED_BYTES = 1 << 20;

interface Packet {
  at: number;
  bytes: number;
  deliver: () => void;
}

class Pipe {
  private queue: Packet[] = [];
  private queuedBytes = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;
  private freeAt = 0;
  private lastAt = 0;
  private rate: () => number;

  constructor(rate: () => number) {
    this.rate = rate;
  }

  push(bytes: number, deliver: () => void): boolean {
    if (!shape.enabled) {
      deliver();
      return true;
    }
    const now = performance.now();
    const rate = this.rate();
    let at = rate > 0 ? Math.max(now, this.freeAt) + (bytes * 8) / rate : now;
    at += shape.latency / 2;
    at += (Math.random() * shape.jitter) / 2;
    if (shape.spike > 0 && shape.every > 0 && now % shape.every < SPIKE_MS) at += shape.spike / 2;
    if (Math.random() * 100 < shape.loss) {
      at += RETRANSMIT_MS[Math.floor(Math.random() * RETRANSMIT_MS.length)];
    }
    at = Math.max(at, this.lastAt);
    if (at <= now) {
      this.freeAt = at;
      this.lastAt = at;
      deliver();
      return true;
    }
    if (this.queue.length >= MAX_QUEUED || this.queuedBytes + bytes > MAX_QUEUED_BYTES) {
      return false;
    }
    this.freeAt = at;
    this.lastAt = at;
    this.queuedBytes += bytes;
    this.queue.push({ at, bytes, deliver });
    this.arm();
    return true;
  }

  flush(): void {
    this.stop();
    this.deliver(this.queue.splice(0));
  }

  discard(): void {
    this.stop();
    this.queue.length = 0;
  }

  private stop(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.freeAt = 0;
    this.lastAt = 0;
    this.queuedBytes = 0;
  }

  private arm(): void {
    if (this.timer !== null) return;
    const head = this.queue[0];
    if (head === undefined) return;
    this.timer = setTimeout(() => this.drain(), Math.max(0, head.at - performance.now()));
  }

  private drain(): void {
    this.timer = null;
    const now = performance.now();
    let due = 0;
    while (due < this.queue.length && this.queue[due].at <= now) due++;
    if (due > 0) {
      const packets = this.queue.splice(0, due);
      for (const packet of packets) this.queuedBytes -= packet.bytes;
      this.deliver(packets);
    }
    this.arm();
  }

  private deliver(packets: Packet[]): void {
    for (const packet of packets) {
      try {
        packet.deliver();
      } catch (err) {
        console.error(err);
      }
    }
  }
}

const upload = new Pipe(() => shape.up);
const download = new Pipe(() => shape.down);

export function shapeUp(bytes: number, deliver: () => void): boolean {
  return upload.push(bytes, deliver);
}

export function shapeDown(bytes: number, deliver: () => void): boolean {
  return download.push(bytes, deliver);
}

export function flushShape(): void {
  upload.flush();
  download.flush();
}

function clearShape(): void {
  Object.assign(shape, OFF);
  bumpShapeEpoch();
}

export function resetShape(): void {
  clearShape();
  flushShape();
}

export function discardShape(): void {
  clearShape();
  upload.discard();
  download.discard();
}

export function setUploadLimit(value: number): void {
  if (value === 0 || value > shape.up) upload.flush();
  shape.up = value;
  markShapeChanged();
}

export function setDownloadLimit(value: number): void {
  if (value === 0 || value > shape.down) download.flush();
  shape.down = value;
  markShapeChanged();
}

function setCondition(key: 'latency' | 'jitter' | 'loss', value: number): void {
  shape[key] = value;
  markShapeChanged();
}

export function setLatency(value: number): void {
  setCondition('latency', value);
}

export function setJitter(value: number): void {
  setCondition('jitter', value);
}

export function setLoss(value: number): void {
  setCondition('loss', value);
}

export function setSpike(value: number): void {
  shape.spike = value;
  markShapeChanged();
}

export function setSpikeEvery(value: number): void {
  shape.every = value;
  markShapeChanged();
}

export function applyShape(network: Record<string, unknown>): void {
  const value = (key: keyof typeof SHAPE_MAX) =>
    Math.min(Math.max(Number(network[key]) || 0, 0), SHAPE_MAX[key]);
  setLatency(value('latency'));
  setJitter(value('jitter'));
  setLoss(value('loss'));
  setDownloadLimit(value('down'));
  setUploadLimit(value('up'));
  setSpike(value('spike'));
  setSpikeEvery(value('every'));
  setShapeEnabled(network.enabled === true);
}
