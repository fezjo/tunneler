import {
  ClientMessage,
  Config,
  Driver,
  ServerMessage,
  type BotPlan,
  type Cheat,
  type Options,
  type RoomMoved,
} from '../proto/tunneler';
import { serverWs, wsBaseUrl } from './server';
import { Probe, type ProbePath } from './probe';
import { peerDetail, peerTitle } from './path';
import { defaultSetup, type MatchSetup } from '../ui/setup';
import { Latency, RollingLatency, type ConnectionInfo, type LatencySummary } from './rtc';
import { shapeDown, shapeUp } from './shape';
import { TICKS_PER_SECOND } from '../clock';
import { add, mark, record } from '../pipeline';
import { applyMatchTraffic, InputSender, type TickInputs } from './apply.ts';

const PING_MS = 1000 / TICKS_PER_SECOND;
const MAX_RTT_MS = 5_000;

export interface LobbyPlayer {
  id: number;
  names: string[];
  ready: boolean;
  connected: boolean;
  locals: number;
  teams: number[];
  colors: number[];
  detached: boolean;
}

interface LobbyBot {
  team: number;
  color: number;
  name: string;
  driver: Driver;
  source: string;
}

export interface LobbyState {
  players: LobbyPlayer[];
  teams: number;
  host: number;
  options: MatchSetup;
  /// The AI tanks' seats, in slot order.
  bots: LobbyBot[];
}

function toSetup(options: Options | undefined): MatchSetup {
  return options?.rules ?? defaultSetup();
}

export type NetState = 'connecting' | 'lobby' | 'playing' | 'rejected' | 'error' | 'closed';

export interface NetEvents {
  status: (state: NetState, detail?: string) => void;
  welcome: (room: string, build: string, ai: boolean) => void;
  kicked: () => void;

  lobby: (state: LobbyState) => void;
  options: (options: MatchSetup) => void;
  moved: (moved: RoomMoved) => void;

  start: (config: Config) => void;
  snapshot: (
    config: Config,
    tick: number,
    state: Uint8Array,
    restore?: boolean,
    periodic?: boolean,
  ) => void;
  /// Whether a periodic snapshot is worth decompressing: the local sim has
  /// not reached its tick yet.
  wantsPeriodicSnapshot: (tick: number) => boolean;
  event: (text: string) => void;
  hash: (tick: number, value: number) => void;
  pause: (paused: boolean, silent: boolean) => void;
  speed: (speed: number) => void;
  botsFrozen: (frozen: boolean) => void;
  botDebug: (enabled: boolean, bots: BotPlan[], tick: number) => void;
  mapEdit: (cheat: Cheat) => void;
  between: (ticksLeft: number) => void;
  stopped: () => void;

  latency: (ms: number[], interp: number[], jitter: number[], lag: number[]) => void;
  inputs: () => void;
}

interface Session {
  room: string;
  token: string;
}

const SESSION_KEY = 'tunneler.session';

function storedSession(): Session | null {
  try {
    const value = JSON.parse(sessionStorage.getItem(SESSION_KEY) ?? 'null');
    return value && typeof value.room === 'string' && typeof value.token === 'string'
      ? value
      : null;
  } catch {
    return null;
  }
}

export function sessionToken(room: string): string {
  const session = storedSession();
  const code = room.trim().toUpperCase();
  return session && session.room === code ? session.token : '';
}

/** What the sim needs to be told, whichever transport carries it. */
interface TransportState {
  you: number;
  room: string;
  token: string;
  pending: TickInputs[];
}

/** Feed one authoritative message to the client: the welcome fixes the local
 * player, a lobby refreshes the room, inputs queue for the sim, and so on. Both
 * the server socket and a peer's data channel deliver these. */
export async function applyServerMessage(
  msg: ServerMessage,
  state: TransportState,
  events: NetEvents,
): Promise<void> {
  if (await applyMatchTraffic(msg, state.pending, events)) return;
  if (msg.welcome) {
    state.you = msg.welcome.id;
    state.room = msg.welcome.room;
    state.token = msg.welcome.token;
    sessionStorage.setItem(
      SESSION_KEY,
      JSON.stringify({ room: state.room, token: msg.welcome.token }),
    );
    events.welcome(state.room, msg.welcome.build, msg.welcome.ai);
  } else if (msg.lobby) {
    events.lobby({
      players: msg.lobby.players,
      teams: msg.lobby.teams,
      host: msg.lobby.host,
      options: toSetup(msg.lobby.options),
      bots: msg.lobby.bots,
    });
  } else if (msg.start) {
    if (msg.start.config) {
      events.status('playing');
      events.start(msg.start.config);
    }
  } else if (msg.options) {
    events.options(toSetup(msg.options));
  } else if (msg.roomMoved) {
    events.moved(msg.roomMoved);
  } else if (msg.matchStopped) {
    events.status('lobby');
    events.stopped();
  } else if (msg.kicked) {
    events.kicked();
  } else if (msg.error) {
    events.status('rejected', msg.error.message);
  }
}

/** One way game traffic can reach a peer, and what was measured for it. */
export interface TransportReport {
  name: string;
  status: 'off' | 'checking' | 'connected' | 'failed';
  p50: number | null;
  p95: number | null;
  p99: number | null;
  detail: string;
  title: string;
  /// This path carries the match's inputs (as opposed to merely being reachable,
  /// or carrying the lobby).
  used: boolean;
}

/** A peer's transports, keyed by the player id it reaches (`0` while unknown). */
export interface PeerReport {
  id: number;
  transports: TransportReport[];
}

/** The client messages a player can send, built the same way for the server
 * socket and for a peer channel. */
export abstract class Transport {
  /** Inputs received, in tick order, waiting to be applied. */
  readonly pending: TickInputs[] = [];
  you = 0;
  room = '';
  token = '';
  /** The orderer streams one tick at a time, so the sim follows messages on arrival. */
  ticksOnArrival = false;
  /** Whether a local copy can answer faster than this transport already does. */
  get predictsLocally(): boolean {
    return true;
  }
  /** The probe measuring paths to every peer, when this transport runs one. */
  probe: Probe | null = null;
  private sender = new InputSender();

  abstract send(message: ClientMessage): boolean;

  abstract close(): void;

  /// Stop this transport's callbacks, so a replaced transport cannot drive the
  /// screen while its socket closes.
  setEvents(_events: NetEvents): void {}

  /// The probe measures the paths to every peer, so the panel lists them even in
  /// a peer room. It lives in its own signalling room.
  protected ensureProbe(): void {
    if (this.you && this.room && !this.probe) {
      this.probe = new Probe(`${this.room}-probe`, () => this.you);
      this.probe.start();
    }
  }

  /// Send a latency probe if the transport supports one.
  ping(): void {}

  /// Report this client's measured game latency to the room.
  reportLatency(ms: number, interp: number, jitter: number): void {
    this.send({ latencyReport: { ms, interp, jitter } });
  }

  /// Whether this transport measures the game path's round trip.
  measuresPings(): boolean {
    return false;
  }

  /// The game path's recent round trip, when the transport measures it.
  gameLatency(): LatencySummary | null {
    return null;
  }

  /// The round-trip tail that sizes prediction. The p95 covers normal jitter
  /// without letting a rare spike set a permanently high input delay.
  predictionRtt(): number | null {
    const latency = this.gameLatency();
    return latency?.p95 ?? latency?.p50 ?? null;
  }

  /// Whether `predictionRtt` already includes the in-app shaped link.
  shapedRtt = true;

  /// This client's measured round trip to each player it has a direct edge to,
  /// keyed by player id. Null means the edge is not answering.
  peerLatency(): Map<number, number | null> {
    return new Map();
  }

  /// Forget measured round trips after the shaped link changed.
  resetLatency(): void {}

  /// The paths from this client to one peer, for the lobby's connection panel.
  /// A peer room has its edge; a server room has the probe's attempts.
  peerPaths(_id: number): TransportReport[] {
    return [];
  }

  setReady(ready: boolean): void {
    this.send({ ready: { ready } });
  }

  setConfigure(teams: number[], colors: number[], player = 0): void {
    this.send({ configure: { teams, colors, player } });
  }

  setTeamCount(teams: number): void {
    this.send({ setTeams: { teams } });
  }

  setBots(bots: number): void {
    this.send({ setBots: { bots } });
  }

  configureBot(index: number, team: number, color: number): void {
    this.send({ configureBot: { index, team, color } });
  }

  setEntrants(names: string[]): void {
    this.send({ setEntrants: { names } });
  }

  randomizeTeams(): void {
    this.send({ randomizeTeams: {} });
  }

  setOptions(options: MatchSetup): void {
    this.send({ setOptions: { options: { rules: options } } });
  }

  setLocals(locals: number): void {
    this.send({ setLocals: { locals } });
  }

  setName(name: string, slot = 0, player = 0): void {
    this.send({ setName: { name, player, slot } });
  }

  setHost(id: number): void {
    this.send({ setHost: { id } });
  }

  startMatch(): void {
    this.send({ startMatch: {} });
  }

  /// Forget the cached input, so the next frame resends the current buttons.
  protected forgetSent(): void {
    this.sender.forget();
  }

  /// Resend the current buttons on the next frame, after a forced snapshot.
  resendInput(): void {
    this.forgetSent();
  }

  sendInput(buttons: number[], tick: number): void {
    this.sender.send(buttons, tick, (message) => this.send(message));
  }

  resync(): void {
    this.pending.length = 0;
    this.send({ resync: {} });
  }

  skipHold(): void {
    this.send({ skipHold: {} });
  }

  /// Step out of the running match for the lobby, or rejoin it (the server
  /// answers with a snapshot).
  setMatch(inMatch: boolean): void {
    this.pending.length = 0;
    this.send({ setMatch: { inMatch } });
  }

  /// Host only: end the running match for everyone, back to the lobby.
  stopMatch(): void {
    this.pending.length = 0;
    this.send({ stopMatch: {} });
  }

  sendCheat(cheat: Cheat): void {
    this.send({ cheat });
  }

  sendPause(paused: boolean, silent = false): void {
    this.send({ pause: { paused, silent } });
  }

  roomMoved(room: string, peer: boolean): boolean {
    return this.send({ roomMoved: { room, peer } });
  }
}

/**
 * WebSocket client for the authoritative server. It only ferries messages; the
 * sim itself lives in the wasm `Game`, driven by the inputs the server sends.
 */
export class Net extends Transport {
  ticksOnArrival = true;

  private ws: WebSocket | null = null;
  private chain: Promise<void> = Promise.resolve();
  private closed = false;
  private joinLocals = 1;
  private game = new RollingLatency();
  private pinged = 0;

  constructor(private events: NetEvents) {
    super();
  }

  override setEvents(events: NetEvents): void {
    this.events = events;
  }

  connect(
    room: string,
    host: boolean,
    locals?: number,
    base?: string,
    proboj = false,
  ): void {
    this.closed = false;
    this.joinLocals = locals ?? this.joinLocals;
    const code = room.trim().toUpperCase();
    const params = new URLSearchParams({ room: code, locals: String(this.joinLocals) });
    if (host) params.set('host', '1');
    if (host && proboj) params.set('proboj', '1');
    const joinToken = sessionToken(code);
    if (joinToken) params.set('token', joinToken);
    this.token = joinToken;
    const ws = new WebSocket(`${base ? wsBaseUrl(base) : serverWs()}/ws?${params}`);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    this.pending.length = 0;
    this.game.clear();
    this.pinged = 0;
    this.probe?.close();
    this.probe = null;
    this.events.status('connecting');
    ws.onopen = () => {
      this.forgetSent();
      this.events.status('lobby');
    };
    ws.onmessage = (e) => {
      const at = performance.now();
      const data = new Uint8Array(e.data as ArrayBuffer);
      shapeDown(data.length, () => {
        if (this.closed || this.ws !== ws) return;
        this.chain = this.chain.then(() => this.receive(data, at)).catch((err) => console.error(err));
      });
    };
    ws.onerror = () => this.events.status('error', 'connection failed');
    ws.onclose = () => this.events.status('closed');
  }

  close(): void {
    this.closed = true;
    this.ws?.close();
    this.ws = null;
    this.game.clear();
    this.probe?.close();
    this.probe = null;
  }

  /// The measured direct/TURN path to each other player, from the probe. A lean
  /// socket-only room has no peer link of its own, so this is how the panel
  /// learns whether a direct link would beat the server.
  peerPaths(id: number): TransportReport[] {
    return peerTransportRows(this.probe, id, null);
  }

  override ping(): void {
    const now = performance.now();
    if (now - this.pinged < PING_MS) return;
    if (this.send({ ping: { at: now } })) this.pinged = now;
  }

  override measuresPings(): boolean {
    return true;
  }

  override gameLatency(): LatencySummary | null {
    if (this.ws?.readyState !== WebSocket.OPEN) return null;
    return this.game.summary();
  }

  override resetLatency(): void {
    this.game.clear();
  }

  send(message: ClientMessage): boolean {
    const ws = this.ws;
    if (ws?.readyState !== WebSocket.OPEN) return false;
    const bytes = ClientMessage.encode(message).finish();
    return shapeUp(bytes.length, () => {
      if (ws.readyState === WebSocket.OPEN) ws.send(bytes);
    });
  }

  private async receive(data: Uint8Array, at = performance.now()): Promise<void> {
    const started = mark();
    record('queue', started - at);
    let msg: ServerMessage;
    try {
      msg = ServerMessage.decode(data);
    } catch (e) {
      console.error('dropped a malformed server message', e);
      return;
    }
    add('decode', started);
    const applied = performance.now();
    const queue = applied - at;
    if (msg.pong) {
      const rtt = performance.now() - msg.pong.at;
      if (rtt >= 0 && rtt <= MAX_RTT_MS) this.game.add(rtt);
      if (rtt > 30) this.events.event(`pong ${rtt.toFixed(0)}ms queue ${queue.toFixed(0)}ms`);
    }
    if (msg.inputs && queue > 25) {
      this.events.event(`input queue ${queue.toFixed(0)}ms tick ${msg.inputs.tick}`);
    }
    if (msg.snapshot) {
      this.events.event(`snap recv ${msg.snapshot.tick} queue ${queue.toFixed(0)}ms`);
    }
    const applyAt = mark();
    await applyServerMessage(msg, this, this.events);
    add('apply', applyAt);
    if (!this.closed) this.ensureProbe();
  }
}

/// The panel row for one live peer connection.
function connectionReport(
  pc: RTCPeerConnection,
  conn: ConnectionInfo | null,
  latency: Latency,
): TransportReport {
  const connected = pc.connectionState === 'connected' && conn?.route != null;
  const state = pc.connectionState === 'failed' ? 'failed' : 'checking';
  return {
    name: 'DIRECT PEER',
    status: connected ? 'connected' : state,
    p50: connected ? latency.p50 : null,
    p95: connected ? latency.p95 : null,
    p99: null,
    detail: peerDetail(conn, state),
    title: peerTitle(conn, state),
    used: connected,
  };
}

/// The rows for one peer: the probe's attempted paths, with the live edge's path
/// marked in use.
export function peerTransportRows(
  probe: Probe | null,
  peerId: number,
  edge: { pc: RTCPeerConnection; conn: ConnectionInfo | null; latency: Latency } | null,
): TransportReport[] {
  const rows = probe ? [probeRow(probe.pathFor(peerId))] : [];
  if (!edge) return rows;
  const report = connectionReport(edge.pc, edge.conn, edge.latency);
  const match = rows.find((row) => row.name === report.name);
  if (match) match.used = report.used;
  else rows.push(report);
  return rows;
}

/// One row per attempted path. The probe only measures; the server still
/// carries a server room, so no row here is "in use" — the lobby marks the
/// server relay instead.
function probeRow(path: ProbePath): TransportReport {
  const connected = path.state === 'connected' && path.conn?.route != null;
  return {
    name: 'DIRECT PEER',
    status: connected ? 'connected' : path.state === 'failed' ? 'failed' : 'checking',
    p50: connected ? path.latency.p50 : null,
    p95: connected ? path.latency.p95 : null,
    p99: null,
    detail: peerDetail(path.conn, path.state),
    title: peerTitle(path.conn, path.state),
    used: false,
  };
}
