/// One ICE candidate: where a device can be reached, and how.
export interface Candidate {
  type: string;
  protocol: string;
  address: string;
  port: number | null;
}

/// The route a path settled on: which link won, the two ends of it, and the
/// latest round-trip time.
export interface Route {
  kind: 'lan' | 'internet';
  local: Candidate | null;
  remote: Candidate | null;
  ms: number | null;
}

/// The internal negotiation state of a peer connection.
interface IceState {
  connection: string;
  ice: string;
  gathering: string;
}

/// Everything a peer connection will tell us: the winning route, every
/// candidate each side offered, and the negotiation state.
export interface ConnectionInfo {
  route: Route | null;
  local: Candidate[];
  remote: Candidate[];
  state: IceState;
}

/// A rolling window of round-trip times, reported as percentiles so a jittery
/// link reads as a stable p50/p95 instead of a flickering number.
export class Latency {
  private samples: number[] = [];
  private warmed = false;

  /// Drop the first sample of a window: at connect it covers setup (DNS, TLS,
  /// ICE), and after a clear it may be a round trip sent under the old
  /// conditions. Either would hold the p95 until the window filled.
  add(ms: number): void {
    if (!Number.isFinite(ms) || ms < 0) return;
    if (!this.warmed) {
      this.warmed = true;
      return;
    }
    this.samples.push(ms);
    if (this.samples.length > 32) this.samples.shift();
  }

  get p50(): number | null {
    return quantile(this.samples, 0.5);
  }

  clear(): void {
    this.samples.length = 0;
    this.warmed = false;
  }

  get p95(): number | null {
    return quantile(this.samples, 0.95);
  }
}

export interface LatencySummary {
  p50: number | null;
  p95: number | null;
  p99: number | null;
  last: number | null;
  age: number | null;
  samples: number;
}

/// A time-based window: samples older than the window are dropped.
export class RollingLatency {
  private samples: { at: number; ms: number }[] = [];
  private windowMs: number;

  constructor(windowMs = 60_000) {
    this.windowMs = windowMs;
  }

  add(ms: number, now = performance.now()): void {
    if (!Number.isFinite(ms) || ms < 0) return;
    this.samples.push({ at: now, ms });
    this.trim(now);
  }

  clear(): void {
    this.samples.length = 0;
  }

  summary(now = performance.now()): LatencySummary | null {
    this.trim(now);
    if (this.samples.length === 0) return null;
    const values = this.samples.map((sample) => sample.ms).sort((a, b) => a - b);
    const at = (q: number): number =>
      values[Math.min(values.length - 1, Math.floor(q * values.length))];
    const newest = this.samples[this.samples.length - 1];
    return {
      p50: at(0.5),
      p95: at(0.95),
      p99: at(0.99),
      last: newest.ms,
      age: Math.max(0, now - newest.at),
      samples: values.length,
    };
  }

  private trim(now: number): void {
    const oldest = now - this.windowMs;
    let drop = 0;
    while (drop < this.samples.length && this.samples[drop].at < oldest) drop += 1;
    if (drop > 0) this.samples.splice(0, drop);
  }
}

function quantile(values: number[], q: number): number | null {
  if (values.length === 0) return null;
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))];
}

export function newConnection(servers: RTCIceServer[]): RTCPeerConnection {
  return new RTCPeerConnection({ iceServers: servers });
}

/// Offer this connection's candidates to `send`, and report a dead connection
/// to `fail`.
export function watchConnection(
  pc: RTCPeerConnection,
  send: (candidate: RTCIceCandidateInit) => void,
  fail: () => void,
): void {
  pc.onicecandidate = (e) => {
    if (e.candidate) send(e.candidate.toJSON());
  };
  pc.onconnectionstatechange = () => {
    if (pc.connectionState === 'failed' || pc.connectionState === 'closed') fail();
  };
}

/// Read a connection's current route, feeding its round-trip time to `latency`.
export async function sampleConnection(
  pc: RTCPeerConnection,
  latency: Latency,
): Promise<ConnectionInfo> {
  const conn = await readConnection(pc);
  if (conn.route?.ms != null) latency.add(conn.route.ms);
  return conn;
}

async function readConnection(pc: RTCPeerConnection): Promise<ConnectionInfo> {
  const stats = await pc.getStats();
  const byId = new Map<string, any>();
  const local: Candidate[] = [];
  const remote: Candidate[] = [];
  stats.forEach((report: any) => {
    if (report.type === 'local-candidate') {
      byId.set(report.id, report);
      local.push(candidateOf(report));
    } else if (report.type === 'remote-candidate') {
      byId.set(report.id, report);
      remote.push(candidateOf(report));
    }
  });
  const pair = selectedPair(stats);
  const route = pair ? routeOf(pair, byId) : null;
  return {
    route,
    local,
    remote,
    state: {
      connection: pc.connectionState,
      ice: pc.iceConnectionState,
      gathering: pc.iceGatheringState,
    },
  };
}

/// The pair the transport is carrying data on. ICE can leave other nominated
/// succeeded pairs behind, so neither the first nor the last one is the route.
export function selectedPair(stats: RTCStatsReport): any {
  let selectedId: string | null = null;
  const pairs: any[] = [];
  stats.forEach((report: any) => {
    if (report.type === 'transport') selectedId = report.selectedCandidatePairId ?? selectedId;
    else if (report.type === 'candidate-pair') pairs.push(report);
  });
  const live = (pair: any) => pair.state === 'succeeded' && pair.nominated;
  const carrying = (pair: any) => live(pair) && (pair.bytesSent ?? 0) + (pair.bytesReceived ?? 0) > 0;
  return (
    pairs.find((pair) => pair.id === selectedId) ??
    pairs.find(carrying) ??
    pairs.find(live) ??
    null
  );
}

function routeOf(pair: any, byId: Map<string, any>): Route | null {
  const remote = byId.get(pair.remoteCandidateId);
  if (!remote) return null;
  const local = byId.get(pair.localCandidateId);
  return {
    kind: kindOf(remote.candidateType as string),
    local: local ? candidateOf(local) : null,
    remote: candidateOf(remote),
    ms:
      typeof pair.currentRoundTripTime === 'number'
        ? Math.round(pair.currentRoundTripTime * 1000)
        : null,
  };
}

function candidateOf(report: any): Candidate {
  return {
    type: report.candidateType ?? '?',
    protocol: report.protocol ?? '?',
    address: report.address ?? '',
    port: typeof report.port === 'number' ? report.port : null,
  };
}

function kindOf(candidateType: string): Route['kind'] {
  if (candidateType === 'srflx' || candidateType === 'prflx') return 'internet';
  return 'lan';
}
