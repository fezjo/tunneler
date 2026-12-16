import { iceServers } from './server';
import { Latency, newConnection, sampleConnection, type ConnectionInfo } from './rtc';
import { SignalSocket, type SignalFrame } from './signal';

export interface ProbePath {
  conn: ConnectionInfo | null;
  latency: Latency;
  state: 'checking' | 'connected' | 'failed';
}

interface Edge {
  signalId: number;
  pc: RTCPeerConnection;
  channel: RTCDataChannel | null;
  peer: number;
  path: ProbePath;
  timer: number;
}

const PROBE_TIMEOUT_MS = 5000;

/**
 * Measures the direct way to reach the other players. Each pair swaps a
 * throwaway handshake through `/signal` and reads the route and round-trip
 * time it settles on. The lower signal id offers.
 */
export class Probe {
  private signal: SignalSocket | null = null;
  private ice: RTCIceServer[] = [];
  private edges = new Map<number, Edge>();
  private poll: number | null = null;
  private closed = false;

  constructor(
    private room: string,
    private you: () => number,
  ) {}

  start(): void {
    void this.setup();
    this.poll = window.setInterval(() => void this.sample(), 1000);
  }

  private async setup(): Promise<void> {
    this.ice = await iceServers();
    if (this.closed) return;
    const signal = new SignalSocket(this.room, {
      peer: (id) => this.open(id),
      handshake: (from, frame) => void this.handshake(from, frame).catch((err) => console.error(err)),
    });
    this.signal = signal;
    signal.connect();
  }

  close(): void {
    this.closed = true;
    if (this.poll !== null) clearInterval(this.poll);
    this.signal?.close();
    this.signal = null;
    for (const edge of this.edges.values()) {
      clearTimeout(edge.timer);
      edge.pc.close();
    }
    this.edges.clear();
  }

  /// A peer's path by player id, once a handshake names it.
  pathFor(id: number): ProbePath {
    for (const edge of this.edges.values()) if (edge.peer === id) return edge.path;
    return { conn: null, latency: new Latency(), state: 'checking' };
  }

  private open(signalId: number): void {
    if (signalId === this.signal?.selfId) return;
    const edge = this.newEdge(signalId);
    if (edge && this.signal!.selfId < signalId) void this.offer(edge);
  }

  private newEdge(signalId: number): Edge | undefined {
    if (this.edges.has(signalId) || signalId === this.signal?.selfId || this.closed) return undefined;
    const pc = newConnection(this.ice);
    const edge: Edge = {
      signalId,
      pc,
      channel: pc.createDataChannel('probe'),
      peer: 0,
      path: { conn: null, latency: new Latency(), state: 'checking' },
      timer: window.setTimeout(() => {
        if (edge.path.state === 'checking') edge.path.state = 'failed';
      }, PROBE_TIMEOUT_MS),
    };
    pc.onicecandidate = (e) => {
      if (e.candidate) this.send(signalId, { candidate: e.candidate.toJSON() });
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === 'connected') {
        clearTimeout(edge.timer);
        edge.path.state = 'connected';
      } else if (pc.connectionState === 'failed') {
        edge.path.state = 'failed';
      }
    };
    edge.channel!.onopen = () => {
      clearTimeout(edge.timer);
      edge.path.state = 'connected';
    };
    this.edges.set(signalId, edge);
    return edge;
  }

  private async offer(edge: Edge): Promise<void> {
    await edge.pc.setLocalDescription(await edge.pc.createOffer());
    this.send(edge.signalId, {
      pid: this.you(),
      sdp: edge.pc.localDescription?.toJSON(),
    });
  }

  private async handshake(from: number, data: SignalFrame): Promise<void> {
    const edge = this.edges.get(from) ?? this.newEdge(from);
    if (!edge) return;
    if (data.pid) edge.peer = data.pid;
    if (data.sdp?.type === 'offer') {
      await edge.pc.setRemoteDescription(data.sdp);
      await edge.pc.setLocalDescription(await edge.pc.createAnswer());
      this.send(from, {
        pid: this.you(),
        sdp: edge.pc.localDescription?.toJSON(),
      });
    } else if (data.sdp?.type === 'answer') {
      await edge.pc.setRemoteDescription(data.sdp);
    } else if (data.candidate) {
      await edge.pc.addIceCandidate(data.candidate);
    }
  }

  private send(to: number, payload: object): void {
    this.signal?.send(to, payload);
  }

  private async sample(): Promise<void> {
    for (const edge of this.edges.values()) {
      edge.path.conn = await sampleConnection(edge.pc, edge.path.latency);
    }
  }
}
