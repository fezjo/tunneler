import { ClientMessage, ServerMessage } from '../proto/tunneler';
import { iceServers } from './server';
import {
  applyServerMessage,
  peerTransportRows,
  sessionToken,
  Transport,
  type NetEvents,
  type TransportReport,
} from './net';
import { PeerLink, sendShaped } from './peer';
import { SignalSocket, type SignalFrame } from './signal';
import { RoomHost } from '../wasm/pkg/tunneler_wasm.js';
import { HostTicker } from './hostclock.ts';
import { decodeBatch, directId, routeBatch, type Routes } from './batch.ts';

const RTT_POLL_MS = 1000;
const RETRY_MS = 2000;
const RETRY_LIMIT = 3;
const SIGNAL_RETRY_MS = 2000;
const HOST_RETURN_MS = 20_000;
const JOIN_TIMEOUT_MS = 15_000;

/// One WebRTC edge to another player, over a single reliable ordered channel
/// carrying the authoritative stream and the joiner's messages.
interface Edge {
  id: number;
  room: number;
  link: PeerLink;
  channel: RTCDataChannel | null;
  /// Local tanks the joiner asked to drive; zero spectates.
  locals: number;
  /// Seat token from an earlier connection to this room, if any.
  token: string;
}

interface Retry {
  attempts: number;
  room: number;
  timer: number | null;
}

type Role = 'host' | 'join';

/**
 * Peer-to-peer transport. Every pair of players swaps a WebRTC handshake
 * through the server's targeted signalling, then the host's browser runs the
 * authoritative room: it holds one edge per joiner and fans each batch out
 * without waiting on any one of them. The server carries no game data.
 */
export class P2p extends Transport {
  /// How the peer connection resolved: over the local network or the internet.
  path: 'lan' | 'internet' | null = null;
  ticksOnArrival = true;
  shapedRtt = false;
  /// The host runs the authoritative room locally, so prediction only adds
  /// delay to its own inputs.
  get predictsLocally(): boolean {
    return this.role !== 'host';
  }

  private host: RoomHost | null = null;
  private role: Role = 'join';
  private ice: RTCIceServer[] = [];
  private edges = new Map<number, Edge>();
  private retries = new Map<number, Retry>();
  private signal: SignalSocket | null = null;
  private ticker = new HostTicker(
    () => this.host!,
    (bytes) => this.route(bytes),
  );
  private poll: number | null = null;
  private chain: Promise<void> = Promise.resolve();
  private closed = false;
  private hostLost: number | null = null;
  private joinTimer: number | null = null;
  private hostStarted = false;
  private joinLocals = 1;
  private base?: string;

  constructor(private events: NetEvents) {
    super();
  }

  override setEvents(events: NetEvents): void {
    this.events = events;
  }

  connect(
    room: string,
    role: Role,
    locals?: number,
    base?: string,
    proboj = false,
  ): void {
    this.room = room.trim().toUpperCase();
    this.role = role;
    this.joinLocals = locals ?? this.joinLocals;
    this.token = role === 'join' ? sessionToken(this.room) : '';
    this.base = base;
    this.pending.length = 0;
    this.events.status('connecting');
    if (this.joinTimer !== null) clearTimeout(this.joinTimer);
    this.joinTimer = null;
    if (role === 'join') {
      this.joinTimer = window.setTimeout(() => {
        this.joinTimer = null;
        if (!this.closed && this.role === 'join') {
          this.events.status('rejected', 'the direct host did not answer');
        }
      }, JOIN_TIMEOUT_MS);
    }
    if (role === 'host') {
      this.host = new RoomHost(this.room, Math.floor(Math.random() * 0xffffffff), proboj);
      this.hostStarted = false;
    }
    void this.setup();
  }

  private startHost(): void {
    if (this.hostStarted || !this.host) return;
    this.hostStarted = true;
    for (const entry of decodeBatch(this.host.join_as(null, this.joinLocals))) {
      this.deliver(entry.msg);
    }
    this.ticker.start();
  }

  private async setup(): Promise<void> {
    this.ice = await iceServers(this.base);
    if (this.closed) return;
    const signal = new SignalSocket(this.room, {
      peer: (id) => this.onPeer(id),
      handshake: (from, frame) =>
        void this.onHandshake(from, frame).catch((err) => console.error(err)),
      open: () => {
        if (this.role !== 'host') return;
        this.startHost();
        for (const edge of this.edges.values()) {
          if (edge.channel?.readyState !== 'open') void edge.link.offer();
        }
      },
      error: () => this.events.status('error', 'signalling failed'),
      close: () => {
        if (this.closed || this.signal !== signal) return;
        this.signal = null;
        if (this.role !== 'host') {
          this.events.status('error', 'signalling closed');
          return;
        }
        window.setTimeout(() => {
          if (!this.closed && this.signal === null) void this.setup();
        }, SIGNAL_RETRY_MS);
      },
    }, this.base);
    this.signal = signal;
    signal.connect();
    if (this.poll !== null) clearInterval(this.poll);
    this.poll = window.setInterval(() => void this.pollEdges(), RTT_POLL_MS);
  }

  /// A peer arriving, or one already here. Only the host opens edges; a joiner
  /// waits for the host's offer.
  private onPeer(id: number): void {
    if (this.role === 'host') this.openEdge(id);
  }

  private openEdge(peer: number, room = 0): PeerLink | null {
    if (this.edges.has(peer) || this.closed) return null;
    const link = this.newLink(peer, true);
    this.edges.set(peer, {
      id: peer,
      room,
      link,
      channel: link.channel,
      locals: 1,
      token: '',
    });
    void link.offer();
    return link;
  }

  private acceptEdge(peer: number, locals: number, token: string): Edge {
    const edge: Edge = {
      id: peer,
      room: 0,
      link: this.newLink(peer, false),
      channel: null,
      locals,
      token,
    };
    this.edges.set(peer, edge);
    return edge;
  }

  private newLink(id: number, offerer: boolean): PeerLink {
    return new PeerLink(id, this.ice, {
      label: 'game',
      offerer,
      extra: () => ({
        locals: this.joinLocals,
        token: this.role === 'join' ? this.token : '',
      }),
      signal: (link, frame) => this.signal?.send(link.id, frame),
      open: (link) => this.edgeOpen(link),
      message: (link, data) => this.receive(link, new Uint8Array(data as ArrayBuffer)),
      dropped: (link) => this.dropEdge(link),
    });
  }

  private async onHandshake(from: number, data: SignalFrame): Promise<void> {
    const token = typeof data.token === 'string' ? data.token : '';
    const edge =
      this.edges.get(from) ??
      (data.sdp?.type === 'offer' && this.role === 'join' && this.edges.size === 0
        ? this.acceptEdge(from, data.locals ?? 1, token)
        : null);
    if (!edge) return;
    if (data.locals !== undefined) edge.locals = data.locals;
    if (token) edge.token = token;
    await edge.link.handshake(data);
  }

  /// A joiner's channel opened: seat it in the authoritative room and route the
  /// welcome. The host's room already ticks, whether or not anyone joins.
  private edgeOpen(link: PeerLink): void {
    const edge = this.edges.get(link.id);
    if (!edge || edge.link !== link) return;
    if (this.joinTimer !== null) {
      clearTimeout(this.joinTimer);
      this.joinTimer = null;
    }
    edge.channel = link.channel;
    this.retries.delete(edge.id);
    this.clearHostLost();
    if (this.role === 'host' && !edge.room) {
      const batch = this.host!.join_as(edge.token || null, edge.locals);
      edge.room = directId(batch);
      this.claimRoom(edge);
      this.route(batch);
    } else if (this.role === 'host') {
      this.route(this.host!.client(edge.room, ClientMessage.encode({ resync: {} }).finish()));
    }
    this.events.status('lobby');
  }

  /// A reattached player's new edge replaces its old edge and pending retries.
  private claimRoom(edge: Edge): void {
    if (!edge.room) return;
    for (const [id, retry] of [...this.retries]) {
      if (retry.room !== edge.room || id === edge.id) continue;
      if (retry.timer !== null) clearTimeout(retry.timer);
      this.retries.delete(id);
    }
    for (const other of [...this.edges.values()]) {
      if (other === edge || other.room !== edge.room) continue;
      this.edges.delete(other.id);
      other.link.close();
    }
  }

  private dropEdge(link: PeerLink): void {
    const edge = this.edges.get(link.id);
    if (!edge || this.closed) return;
    this.edges.delete(link.id);
    link.close();
    if (this.role === 'host') this.reconnect(edge);
    else this.hostLost ??= window.setTimeout(() => this.events.status('closed'), HOST_RETURN_MS);
    this.refreshPath();
  }

  /// Reopen a dropped host edge. A replacement that opens no channel before the
  /// next retry is treated as another drop, so a peer that is gone reaches the
  /// retry limit and its seat is released instead of being retried forever.
  private reconnect(edge: Edge): void {
    const previous = this.retries.get(edge.id);
    const attempts = previous?.attempts ?? 0;
    if (attempts >= RETRY_LIMIT) {
      this.retries.delete(edge.id);
      if (edge.room) this.route(this.host!.leave(edge.room));
      return;
    }
    if (previous?.timer != null) clearTimeout(previous.timer);
    const next = attempts + 1;
    const timer = window.setTimeout(() => {
      if (this.closed) return;
      const retry = this.retries.get(edge.id);
      if (!retry || retry.timer !== timer) return;
      retry.timer = null;
      const link = this.openEdge(edge.id, edge.room);
      if (!link) {
        this.retries.delete(edge.id);
        return;
      }
      window.setTimeout(() => this.lapse(edge.id, link), RETRY_MS);
    }, RETRY_MS * next);
    this.retries.set(edge.id, { attempts: next, room: edge.room, timer });
  }

  /// A retry that never carried a channel counts as a drop of its own.
  private lapse(id: number, link: PeerLink): void {
    const edge = this.edges.get(id);
    if (edge?.link === link && edge.channel?.readyState !== 'open') this.dropEdge(link);
  }

  private clearHostLost(): void {
    if (this.hostLost !== null) clearTimeout(this.hostLost);
    this.hostLost = null;
  }

  close(): void {
    this.clearHostLost();
    if (this.joinTimer !== null) clearTimeout(this.joinTimer);
    this.joinTimer = null;
    this.ticker.stop();
    if (this.poll !== null) clearInterval(this.poll);
    this.poll = null;
    this.signal?.close();
    this.signal = null;
    const edges = [...this.edges.values()];
    this.closed = true;
    this.edges.clear();
    for (const retry of this.retries.values()) {
      if (retry.timer !== null) clearTimeout(retry.timer);
    }
    this.retries.clear();
    this.probe?.close();
    this.probe = null;
    for (const edge of edges) edge.link.close();
    this.host?.free();
    this.host = null;
  }

  send(message: ClientMessage): boolean {
    const bytes = ClientMessage.encode(message).finish();
    if (this.role === 'host') {
      this.route(this.host!.client(this.you, bytes));
      return true;
    }
    const edge = this.edges.values().next().value;
    return sendShaped(edge?.channel ?? null, bytes);
  }

  peerPaths(id: number): TransportReport[] {
    return peerTransportRows(this.probe, id, this.edgeFor(id)?.link ?? null);
  }

  override peerLatency(): Map<number, number | null> {
    const latency = new Map<number, number | null>();
    for (const edge of this.edges.values()) {
      if (!edge.room) continue;
      if (edge.channel?.readyState !== 'open') {
        latency.set(edge.room, null);
        continue;
      }
      const ms = edge.link.latency.p50 ?? edge.link.conn?.route?.ms;
      if (ms != null) latency.set(edge.room, ms);
    }
    return latency;
  }

  /// A joiner's game path is its one edge to the host. The host runs the
  /// authoritative room locally, so it needs no lead. ICE measures below the
  /// in-app shaped link, so `shapedRtt` is false and the caller adds it.
  override predictionRtt(): number | null {
    if (this.role === 'host') return null;
    const edge = this.edges.values().next().value;
    return (
      edge?.link.latency.p95 ??
      edge?.link.latency.p50 ??
      edge?.link.conn?.route?.ms ??
      null
    );
  }

  private receive(link: PeerLink, data: Uint8Array): void {
    const edge = this.edges.get(link.id);
    if (!edge) return;
    if (this.role === 'host') {
      if (edge.room) this.route(this.host!.client(edge.room, data));
      return;
    }
    this.chain = this.chain
      .then(() => this.onServerMessage(edge, data))
      .catch((err) => console.error(err));
  }

  private async onServerMessage(edge: Edge, data: Uint8Array): Promise<void> {
    const msg = ServerMessage.decode(data);
    if (msg.lobby?.host) edge.room = msg.lobby.host;
    await applyServerMessage(msg, this, this.events);
    if (!this.closed) this.ensureProbe();
  }

  private async pollEdges(): Promise<void> {
    for (const edge of this.edges.values()) await edge.link.sample();
    this.refreshPath();
  }

  private refreshPath(): void {
    const kinds = [...this.edges.values()].flatMap((edge) => edge.link.conn?.route?.kind ?? []);
    this.path = kinds.includes('lan') ? 'lan' : (kinds[0] ?? null);
  }

  private route(bytes: Uint8Array): void {
    routeBatch(bytes, this.you, this.routes);
  }

  private routes: Routes = {
    broadcast: (msg, match) => this.broadcast(msg, match),
    deliver: (msg) => this.deliver(msg),
    send: (id, msg) => {
      const edge = this.edgeFor(id);
      if (!edge) return;
      this.sendToEdge(edge, msg);
      if (msg.kicked) this.evict(edge);
    },
  };

  /// The host removed this edge's player; close the link without retrying it.
  private evict(edge: Edge): void {
    this.edges.delete(edge.id);
    this.retries.delete(edge.id);
    edge.link.close();
    this.refreshPath();
  }

  private edgeFor(room: number): Edge | undefined {
    for (const edge of this.edges.values()) if (edge.room === room) return edge;
    return undefined;
  }

  private broadcast(msg: ServerMessage, match: boolean): void {
    if (!(match && this.host!.is_detached(this.you))) this.deliver(msg);
    for (const edge of this.edges.values()) {
      if (!edge.room || (match && this.host!.is_detached(edge.room))) continue;
      this.sendToEdge(edge, msg);
    }
  }

  private sendToEdge(edge: Edge, msg: ServerMessage): void {
    sendShaped(edge.channel, ServerMessage.encode(msg).finish());
  }

  private deliver(msg: ServerMessage): void {
    this.chain = this.chain
      .then(() => applyServerMessage(msg, this, this.events))
      .then(() => {
        if (!this.closed) this.ensureProbe();
      })
      .catch((err) => console.error(err));
  }
}
