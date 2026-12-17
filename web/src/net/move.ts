import type { OnlineSession } from '../onlinesession';
import { Driver, type Player, type RoomMoved } from '../proto/tunneler';
import { notify } from '../ui/notify';
import { seatSources } from '../ui/onlinemodel';
import type { LobbyState } from './net';
import { Candidate, roomTarget, setHostRoomId, setHostRoomKind, silentEvents, type RoomKind } from './session';
import { chosenChoice, serverBase, serverHttp, setChosen, signalHref } from './server';
import { sameServer } from './share';

/// How long the host keeps the old room open after a move, so the notice
/// reaches every player before a browser-hosted room goes away.
const RETIRE_MS = 10_000;

export function randomRoomCode(): string {
  const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZ';
  return Array.from({ length: 4 }, () => chars[Math.floor(Math.random() * chars.length)]).join('');
}

export class RoomMove {
  opening = false;
  /// This client's seat in the room it moved from, re-sent once it is seated here.
  moved: Player | null = null;
  /// A ready host readies again only once this many players are back, so the
  /// first ready arrivals cannot start the match without the rest.
  private readyAt = 0;
  private peerAdvert: number | null = null;
  private advertCode = '';
  private advertBase = '';
  private advertAbort: AbortController | null = null;

  constructor(private s: OnlineSession) {}

  close(): void {
    this.stopAdvert();
  }

  roomSwitchReason(kind: RoomKind): string {
    const s = this.s;
    if (!s.isHost) return 'only the host can switch the room';
    if (s.client.state.running) return 'stop the match first';
    if (s.detached) return 'rejoin the match first';
    if (this.opening) return 'a move is in progress';
    if (kind === 'peer' && s.lobbyState?.bots.some((bot) => bot.driver === Driver.DRIVER_EXTERNAL))
      return 'external bots need the server';
    return '';
  }

  /// The server this room runs on, as this client reaches it. The next room
  /// lives on the same one, so whoever reached this room can reach that one.
  private roomServer(): URL {
    return this.s.peerRoom ? new URL(signalHref()) : serverBase();
  }

  /// Host only: open a room on the other transport, give it this lobby's
  /// settings, then tell the old room where everyone goes.
  async switchRoom(kind: RoomKind): Promise<void> {
    const s = this.s;
    const c = s.client;
    const reason = this.roomSwitchReason(kind);
    if (reason) {
      notify(reason, 'negative');
      return;
    }
    const old = s.net;
    if (!old || !s.netEvents) return;
    const peer = kind === 'peer';
    this.opening = true;
    const room = peer ? randomRoomCode() : '';
    const before = chosenChoice();
    const base = this.roomServer();
    setChosen(peer ? { kind: 'peer', base } : { kind: 'server', base });
    const target = roomTarget(kind, room, 'host', c.locals, c.settings.options.probojUi);
    const candidate = new Candidate(target, s.netEvents);
    const result = await candidate.wait();
    this.opening = false;
    const state = s.lobbyState;
    const me = state?.players.find((p) => p.id === old.you);
    if (!result.ok || !state || !me || s.net !== old || !s.isHost || c.state.running) {
      setChosen(before);
      candidate.close();
      if (!result.ok) notify(`could not open the ${kind} room: ${result.detail}`, 'negative');
      return;
    }
    const net = candidate.transport;
    net.setOptions(state.options);
    net.setTeamCount(state.teams);
    net.setEntrants(seatSources(state.bots));
    state.bots.forEach((bot, i) => net.configureBot(i, bot.team, bot.color));
    if (!old.roomMoved(net.room, peer)) {
      setChosen(before);
      candidate.close();
      notify('the room is not reachable; staying here', 'negative');
      return;
    }
    old.setEvents(silentEvents());
    window.setTimeout(() => old.close(), RETIRE_MS);
    s.net = net;
    s.currentRoom = net.room;
    s.peerRoom = peer;
    s.namesSent = false;
    this.moved = { ...me, ready: false };
    this.readyAt = me.ready ? state.players.filter((p) => p.connected).length : 0;
    setHostRoomKind(kind);
    if (peer) {
      this.advertisePeerRoom(net.room);
      setHostRoomId(net.room);
    } else {
      this.stopAdvert();
      setHostRoomId(null);
    }
    this.syncRoomUrl(net.room);
    candidate.activate();
  }

  /// Follow the host into the room it moved the lobby to, as a room link would.
  follow(moved: RoomMoved): void {
    const s = this.s;
    if (s.isHost) return;
    const me = s.lobbyState?.players.find((p) => p.id === s.net?.you) ?? null;
    const base = this.roomServer();
    setChosen(moved.peer ? { kind: 'peer', base } : { kind: 'server', base });
    void s.client.startOnline(moved.room, 'join', moved.peer, false, me);
  }

  restoreSeat(state: LobbyState): void {
    const net = this.s.net;
    if (!net || !state.players.some((p) => p.id === net.you)) return;
    if (this.moved) {
      net.setConfigure(this.moved.teams, this.moved.colors);
      if (this.moved.ready) net.setReady(true);
      this.moved = null;
    }
    if (this.readyAt > 0 && state.players.filter((p) => p.connected).length >= this.readyAt) {
      this.readyAt = 0;
      net.setReady(true);
    }
  }

  /// Keep the address bar on the room's own server, so reopening that URL
  /// rejoins this room instead of creating one on the page's server.
  syncRoomUrl(room: string): void {
    const url = new URL(location.href);
    url.searchParams.set('room', room);
    url.searchParams.delete('server');
    if (this.s.peerRoom) {
      url.searchParams.set('direct', '1');
    } else {
      url.searchParams.delete('direct');
    }
    const base = this.s.peerRoom ? new URL(signalHref()) : serverBase();
    if (!sameServer(url, base)) url.searchParams.set('server', base.href);
    history.replaceState(null, '', url);
  }

  /// Advertise a browser-owned room on the common server, refreshing within its
  /// TTL so others can find it.
  advertisePeerRoom(code: string): void {
    this.stopAdvert();
    this.advertCode = code;
    this.advertBase = serverHttp();
    const post = (): void => {
      this.advertAbort?.abort();
      const controller = new AbortController();
      this.advertAbort = controller;
      void fetch(`${this.advertBase}/rooms/peer`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ code }),
        signal: controller.signal,
      }).catch(() => {});
    };
    post();
    this.peerAdvert = window.setInterval(post, 10000);
  }

  stopAdvert(): void {
    if (this.peerAdvert !== null) {
      clearInterval(this.peerAdvert);
      this.peerAdvert = null;
    }
    this.advertAbort?.abort();
    this.advertAbort = null;
    const code = this.advertCode;
    const base = this.advertBase;
    this.advertCode = '';
    this.advertBase = '';
    if (!code) return;
    void fetch(`${base}/rooms/peer`, {
      method: 'DELETE',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code }),
    }).catch(() => {});
  }
}
