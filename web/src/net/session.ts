import { Net, type LobbyState, type NetEvents, type Transport } from './net';
import { P2p } from './p2p';
import { serverBase, signalHref } from './server';

export type RoomKind = 'server' | 'peer';

interface RoomTarget {
  kind: RoomKind;
  room: string;
  base: string;
  role: 'host' | 'join';
  locals: number;
  proboj?: boolean;
}

const HOST_KIND_KEY = 'tunneler.host-kind';
const HOST_ROOM_KEY = 'tunneler.host-room';

export function hostRoomKind(): RoomKind {
  return sessionStorage.getItem(HOST_KIND_KEY) === 'peer' ? 'peer' : 'server';
}

export function setHostRoomKind(kind: RoomKind): void {
  sessionStorage.setItem(HOST_KIND_KEY, kind);
}

export function hostRoomId(): string {
  return sessionStorage.getItem(HOST_ROOM_KEY) ?? '';
}

export function setHostRoomId(room: string | null): void {
  if (room) sessionStorage.setItem(HOST_ROOM_KEY, room.toUpperCase());
  else sessionStorage.removeItem(HOST_ROOM_KEY);
}

export function roomTarget(
  kind: RoomKind,
  room: string,
  role: 'host' | 'join',
  locals: number,
  proboj = false,
): RoomTarget {
  return {
    kind,
    room,
    base: kind === 'peer' ? signalHref() : serverBase().href,
    role,
    locals,
    proboj,
  };
}

export function connectTarget(target: RoomTarget, events: NetEvents): Transport {
  if (target.kind === 'peer') {
    const p2p = new P2p(events);
    p2p.connect(target.room, target.role, target.locals, target.base, target.proboj);
    return p2p;
  }
  const net = new Net(events);
  net.connect(target.room, target.role === 'host', target.locals, target.base, target.proboj);
  return net;
}

export function silentEvents(): NetEvents {
  return {
    status: () => {},
    welcome: () => {},
    kicked: () => {},

    lobby: () => {},
    options: () => {},
    moved: () => {},

    start: () => {},
    snapshot: () => {},
    wantsPeriodicSnapshot: () => true,
    event: () => {},
    hash: () => {},
    pause: () => {},
    speed: () => {},
    botsFrozen: () => {},
    botDebug: () => {},
    mapEdit: () => {},
    between: () => {},
    stopped: () => {},

    latency: () => {},
    inputs: () => {},
  };
}

interface CandidateResult {
  ok: boolean;
  detail?: string;
}

/// A room opened while the current one is still live. Its messages stay quiet
/// until `activate`, so a failed candidate leaves the current room untouched.
/// It is ready once its lobby seats this client.
export class Candidate {
  readonly transport: Transport;
  private lobby: LobbyState | null = null;
  private active = false;
  private result: CandidateResult | null = null;
  private waiter: ((result: CandidateResult) => void) | null = null;
  private timer: number | null = null;

  constructor(
    target: RoomTarget,
    private events: NetEvents,
  ) {
    const live =
      <A extends unknown[]>(fn: (...args: A) => void) =>
      (...args: A) => {
        if (this.active) fn(...args);
      };
    const forwarding: NetEvents = {
      welcome: live(events.welcome),
      kicked: live(events.kicked),
      options: live(events.options),
      moved: live(events.moved),
      start: live(events.start),
      snapshot: live(events.snapshot),
      wantsPeriodicSnapshot: (tick) => !this.active || events.wantsPeriodicSnapshot(tick),
      event: live(events.event),
      hash: live(events.hash),
      pause: live(events.pause),
      speed: live(events.speed),
      botsFrozen: live(events.botsFrozen),
      botDebug: live(events.botDebug),
      mapEdit: live(events.mapEdit),
      between: live(events.between),
      stopped: live(events.stopped),
      latency: live(events.latency),
      inputs: live(events.inputs),
      status: (state, detail) => {
        if (this.active) events.status(state, detail);
        else if (state === 'rejected' || state === 'error' || state === 'closed')
          this.finish(false, detail ?? state);
      },
      lobby: (state) => {
        this.lobby = state;
        if (this.active) events.lobby(state);
        else if (state.players.some((p) => p.id === this.transport.you && p.connected)) this.finish(true);
      },
    };
    this.transport = connectTarget(target, forwarding);
    this.timer = window.setTimeout(() => this.finish(false, 'timed out'), 20000);
  }

  wait(): Promise<CandidateResult> {
    if (this.result) return Promise.resolve(this.result);
    return new Promise((resolve) => (this.waiter = resolve));
  }

  activate(): void {
    if (this.active) return;
    this.active = true;
    this.events.status('lobby');
    if (this.lobby) this.events.lobby(this.lobby);
  }

  close(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.transport.close();
  }

  private finish(ok: boolean, detail?: string): void {
    if (this.result) return;
    this.result = { ok, detail };
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.waiter?.(this.result);
    this.waiter = null;
  }
}
