import type { OnlineSession } from '../onlinesession';
import {
  addedServers,
  chosenChoice,
  classifyHost,
  healthMs,
  isLocalServer,
  lanPage,
  pageBase,
  pageIsPublic,
  parseServer,
  rememberServer,
  serverBase,
  serverHttp,
  serverOverride,
  serverTunnel,
  setChosen,
  setTunnel,
  signalHref,
  tunnelBase,
  tunnelJoinLink,
} from '../net/server';
import { isLoopback, peerPage, roomUrl, sameServer, serverPage } from '../net/share';
import { forcedDirect, hostRoomKind, setHostRoomKind, type RoomKind } from '../net/session';
import type { PeerReport, TransportReport } from '../net/net';
import { BadgeOrbit } from './badge';
import { notify } from './notify';
import { copyText } from './clipboard';
import { Latency } from '../net/rtc';
import { publishedRooms, scanLan } from '../net/lan';
import { openQr, type QrEntry } from '../net/qr';
import { el, SetupView, type SetupModel } from './setup';
import type { Client } from '../client';
import { localSetupModel } from './localmodel';
import { aiSeat, GOODBOY, onlineSetupModel, seatSources, type EntrantInfo } from './onlinemodel';

const LINEUP_KEY = 'tunneler.proboj.lineup';

function savedLineup(): string[] {
  try {
    const names = JSON.parse(localStorage.getItem(LINEUP_KEY) ?? '[]');
    return Array.isArray(names) ? names.filter((name): name is string => typeof name === 'string') : [];
  } catch {
    return [];
  }
}

function rememberLineup(names: string[]): void {
  try {
    localStorage.setItem(LINEUP_KEY, JSON.stringify(names));
  } catch {
    return;
  }
}

/// The badge over the code for the page as opened.
function pageLabel(host: string): string {
  const kind = classifyHost(host);
  if (kind === 'tunnel') return 'CLOUDFLARE';
  return kind === 'public' ? 'PUBLIC' : 'LOCAL';
}

/// The player-facing name for a room or match transport.
function transportName(kind: RoomKind): string {
  return kind === 'peer' ? 'direct' : kind;
}

function msText(ms: number | null): string | null {
  if (ms === null) return null;
  const rounded = Math.round(ms);
  return rounded === 0 ? '<1' : `${rounded}`;
}

function latencyText(t: TransportReport): string | null {
  const p50 = msText(t.p50);
  if (p50 === null) return null;
  const p95 = msText(t.p95);
  const p99 = msText(t.p99);
  const tail: string[] = [];
  if (p95 !== null && p95 !== p50) tail.push(`p95 ${p95}`);
  if (p99 !== null && p99 !== p95) tail.push(`p99 ${p99}`);
  return tail.length > 0 ? `p50 ${p50} \u00b7 ${tail.join(' \u00b7 ')} ms` : `${p50} ms`;
}

/// The live parts of one path row, kept so its text updates without the element
/// being replaced (which would drop a hover tooltip).
interface RowEls {
  root: HTMLElement;
  dot: HTMLElement;
  name: HTMLElement;
  status: HTMLElement;
  detail: HTMLElement;
}

interface RoomRow {
  code: string;
  players: number;
  kind?: string;
  base: string;
  remote: boolean;
}

export class Lobby {
  private el!: HTMLDivElement;
  private title!: HTMLHeadingElement;
  private badgeOrbit!: BadgeOrbit;
  private modeLocal!: HTMLButtonElement;
  private modeOnline!: HTMLButtonElement;
  private modeOnlineLabel!: HTMLSpanElement;
  private kindServer!: HTMLButtonElement;
  private kindDirect!: HTMLButtonElement;

  private join!: HTMLDivElement;
  private presence!: HTMLDivElement;
  private host!: HTMLButtonElement;
  private hostKindNote!: HTMLElement;
  private roomInput!: HTMLInputElement;
  private joinRoom!: HTMLButtonElement;
  private spectate!: HTMLInputElement;
  private rooms!: HTMLSpanElement;
  private scanButton!: HTMLButtonElement;
  private servers!: HTMLSpanElement;
  private serverInput!: HTMLInputElement;
  private addServerButton!: HTMLButtonElement;

  private setup!: HTMLDivElement;
  private board!: HTMLDivElement;
  private rules!: HTMLDivElement;
  private map!: HTMLDivElement;
  private advanced!: HTMLDivElement;
  private ready!: HTMLButtonElement;
  private start!: HTMLButtonElement;
  private options!: HTMLButtonElement;
  private back!: HTMLButtonElement;
  private rejoin!: HTMLButtonElement;
  private stop!: HTMLButtonElement;
  private hint!: HTMLElement;
  private room!: HTMLElement;
  private copy!: HTMLButtonElement;
  private qr!: HTMLButtonElement;
  private tunnel!: HTMLButtonElement;
  private leave!: HTMLButtonElement;
  private role!: HTMLElement;
  private transportRoot!: HTMLElement;
  private transportNow!: HTMLElement;
  private transportServer!: HTMLButtonElement;
  private transportPeer!: HTMLButtonElement;
  private peersRoot!: HTMLDetailsElement;
  private peerTabs!: HTMLElement;
  private peersNote!: HTMLElement;
  private peerBody!: HTMLElement;

  private selectedPeer: number | null = null;
  private serverLatency = new Latency();
  private serverFailed = false;
  private serverSampling = false;
  private serverSampledAt = 0;
  private lanServers: string[] = [];
  private lanScanning = false;
  private lanScannedAt = 0;
  private serverGeneration = 0;
  private catalog: EntrantInfo[] = [];
  private catalogAt = 0;
  private entrantsGen = 0;
  private readonly pendingSeats: { names: string[] | null } = { names: null };
  private restoredLineupFor: OnlineSession | null = null;
  private tabEls: { id: number; button: HTMLButtonElement }[] = [];
  private rowEls: RowEls[] = [];
  private roomsSignature: string | null = null;

  private localModel!: SetupModel;
  readonly lobbyModel!: SetupModel;
  readonly lobbyView: SetupView;

  constructor(private client: Client) {
    this.el = el<HTMLDivElement>('lobby');
    this.title = el<HTMLHeadingElement>('lobby-title');
    this.badgeOrbit = new BadgeOrbit(
      el<HTMLElement>('lobby-badge-wrap'),
      el<HTMLElement>('lobby-badge'),
      this.title,
      this.client.footprints,
    );
    this.badgeOrbit.createTanks();
    this.modeLocal = el<HTMLButtonElement>('lobby-mode-local');
    this.modeOnline = el<HTMLButtonElement>('lobby-mode-online');
    this.modeOnlineLabel = el<HTMLSpanElement>('lobby-mode-online-label');
    this.kindServer = el<HTMLButtonElement>('lobby-kind-server');
    this.kindDirect = el<HTMLButtonElement>('lobby-kind-direct');
    this.kindDirect.title = 'Host the room in this browser and connect directly to peers';

    this.join = el<HTMLDivElement>('lobby-join');
    this.presence = el<HTMLDivElement>('lobby-presence');
    this.host = el<HTMLButtonElement>('lobby-host');
    this.hostKindNote = el('lobby-host-kind');
    this.hostKindNote.textContent = 'Direct room: this browser hosts the match.';
    this.roomInput = el<HTMLInputElement>('lobby-room-input');
    this.joinRoom = el<HTMLButtonElement>('lobby-join-room');
    this.spectate = el<HTMLInputElement>('lobby-spectate');
    this.rooms = el<HTMLSpanElement>('lobby-rooms');
    this.scanButton = el<HTMLButtonElement>('lobby-scan');
    this.servers = el<HTMLSpanElement>('lobby-servers');
    this.serverInput = el<HTMLInputElement>('lobby-server-input');
    this.addServerButton = el<HTMLButtonElement>('lobby-server-add');

    this.setup = el<HTMLDivElement>('lobby-setup');
    this.board = el<HTMLDivElement>('lobby-board');
    this.rules = el<HTMLDivElement>('lobby-rules');
    this.map = el<HTMLDivElement>('lobby-map');
    this.advanced = el<HTMLDivElement>('lobby-advanced');
    this.ready = el<HTMLButtonElement>('lobby-ready');
    this.start = el<HTMLButtonElement>('lobby-start');
    this.options = el<HTMLButtonElement>('lobby-options');
    this.back = el<HTMLButtonElement>('lobby-back');
    this.rejoin = el<HTMLButtonElement>('lobby-rejoin');
    this.stop = el<HTMLButtonElement>('lobby-stop');
    this.hint = el('lobby-hint');
    this.room = el('lobby-room');
    this.copy = el<HTMLButtonElement>('lobby-copy');
    this.qr = el<HTMLButtonElement>('lobby-qr');
    this.tunnel = el<HTMLButtonElement>('lobby-tunnel');
    this.leave = el<HTMLButtonElement>('lobby-leave');
    this.role = el('lobby-role');
    this.transportRoot = el('lobby-transport');
    this.transportNow = el('lobby-transport-now');
    this.transportServer = el<HTMLButtonElement>('lobby-transport-server');
    this.transportPeer = el<HTMLButtonElement>('lobby-transport-peer');
    this.peersRoot = el<HTMLDetailsElement>('lobby-peers');
    this.peerTabs = el('lobby-peer-tabs');
    this.peersNote = el('lobby-peers-note');
    this.peerBody = el('lobby-peer-body');
    setInterval(() => {
      if (!this.el.hidden) this.renderPeers();
    }, 1000);

    this.localModel = localSetupModel(this.client, () => this.renderLobby());
    this.lobbyModel = onlineSetupModel({
      client: this.client,
      render: () => this.renderLobby(),
      catalog: () => this.catalog,
      pendingSeats: this.pendingSeats,
      rememberSeats: (names) => rememberLineup(names),
    });

    this.lobbyView = new SetupView(
      { board: this.board, rules: this.rules, map: this.map, advanced: this.advanced },
      this.localModel,
      this.client.tankSprites,
    );
  }

  private isHost(): boolean {
    return this.client.session?.isHost ?? false;
  }

  private peerRoom(): boolean {
    return this.client.session?.peerRoom ?? false;
  }

  private sharesPeer(): boolean {
    return chosenChoice()?.kind === 'peer' || this.peerRoom();
  }

  private serverAI(): boolean {
    return this.client.session?.serverAI ?? true;
  }

  wire(): void {
    this.modeLocal.addEventListener('click', () => this.showLobby('local'));
    this.modeOnline.addEventListener('click', () => this.showLobby('online'));
    this.kindServer.addEventListener('click', () => this.setHostKind('server'));
    this.kindDirect.addEventListener('click', () => this.setHostKind('peer'));

    const startRoom = (): void =>
      void this.client.startOnline(this.roomInput.value, 'join', undefined, this.spectate.checked);
    this.host.addEventListener(
      'click',
      () =>
        void this.client.startOnline(
          this.roomInput.value,
          'host',
          hostRoomKind() === 'peer',
          this.spectate.checked,
        ),
    );
    this.joinRoom.addEventListener('click', startRoom);
    this.scanButton.addEventListener('click', () => void this.rescanLan());
    this.addServerButton.addEventListener('click', () => void this.addServer());
    this.serverInput.addEventListener('keydown', (e) => {
      if (e.code === 'Enter') {
        e.preventDefault();
        void this.addServer();
      }
    });
    this.roomInput.addEventListener('input', () => {
      this.roomInput.value = this.roomInput.value
        .toUpperCase()
        .replace(/[^A-Z0-9]/g, '')
        .slice(0, 8);
      this.syncJoinButton();
    });
    this.roomInput.addEventListener('keydown', (e) => {
      if (e.code === 'Enter' && !this.joinRoom.disabled) startRoom();
    });
    this.syncJoinButton();

    this.copy.addEventListener('click', () => void this.copyLink());
    this.qr.addEventListener('click', () => void this.showQr());
    this.tunnel.addEventListener('click', () => void this.createTunnel());
    this.transportServer.addEventListener('click', () => this.chooseRoomKind('server'));
    this.transportPeer.addEventListener('click', () => this.chooseRoomKind('peer'));
    this.ready.addEventListener('click', () => {
      const me = this.client.session?.lobbyState?.players.find((p) => p.id === this.client.net?.you);
      this.client.net?.setReady(!me?.ready);
    });
    this.start.addEventListener('click', () => {
      if (this.client.lobbyMode === 'online') this.client.net?.startMatch();
      else this.client.match.startLocalFromSetup();
    });
    this.rejoin.addEventListener('click', () => this.rejoinMatch());
    this.stop.addEventListener('click', () => this.stopMatch());
    this.options.addEventListener('click', () => this.client.screen.openOptions());
    this.leave.addEventListener('click', () => {
      this.closeTunnel();
      this.client.showMenu();
      this.showLobby('online');
    });
    this.back.addEventListener('click', () => this.client.showMenu());
  }

  private syncJoinButton(): void {
    const empty = this.roomInput.value.trim() === '';
    this.joinRoom.disabled = empty;
    this.joinRoom.title = empty ? 'Enter a room code to join' : 'Join the room code';
  }

  private setHostKind(kind: RoomKind): void {
    if (forcedDirect() && kind === 'server') {
      notify('this link forces a direct peer room', 'neutral');
      return;
    }
    setHostRoomKind(kind);
    this.renderLobby();
  }

  private chooseRoomKind(kind: RoomKind): void {
    if (kind !== this.client.roomKind()) void this.client.session?.move.switchRoom(kind);
  }

  /// Show the lobby in local or online mode.
  showLobby(mode: 'local' | 'online'): void {
    this.client.lobbyMode = mode;
    this.selectedPeer = null;
    this.tabEls = [];
    this.rowEls = [];
    this.serverLatency = new Latency();
    this.serverFailed = false;
    this.serverSampledAt = 0;
    this.lobbyView.model = mode === 'local' ? this.localModel : this.lobbyModel;
    this.client.menu.hidden = true;
    this.el.hidden = false;
    this.applyUiMode();
    if (mode === 'online') {
      void this.refreshRooms();
      void this.refreshServers();
      void this.discoverLan();
    }
  }

  /// The catalog entry behind a computer seat's source name.
  entrant(name: string): EntrantInfo | undefined {
    return this.catalog.find((entry) => entry.name === name);
  }

  /// The bot catalog the online picker shows. A server that does not answer
  /// leaves only the in-process bot.
  async refreshEntrants(force = false): Promise<void> {
    if (!this.client.settings.options.probojUi) {
      this.catalog = this.serverAI() ? [GOODBOY] : [];
      this.catalogAt = 0;
      return;
    }
    if (!force && this.catalogAt !== 0 && Date.now() - this.catalogAt < 10_000) return;
    const gen = ++this.entrantsGen;
    try {
      const res = await fetch(`${serverHttp()}/entrants`, { cache: 'no-store' });
      if (gen !== this.entrantsGen) return;
      if (!res.ok) throw new Error(`no entrant catalog (${res.status})`);
      const list = (await res.json()) as EntrantInfo[];
      if (gen !== this.entrantsGen) return;
      if (!this.client.settings.options.probojUi) return;
      this.catalog = Array.isArray(list) ? list : [];
    } catch {
      if (gen !== this.entrantsGen) return;
      this.catalog = this.serverAI() ? [GOODBOY] : [];
    }
    if (gen !== this.entrantsGen) return;
    if (!this.client.settings.options.probojUi) return;
    if (!this.serverAI()) {
      this.catalog = this.catalog.filter((entry) => !aiSeat(entry.name));
    } else if (!this.catalog.some((entry) => entry.name === GOODBOY.name)) {
      this.catalog.unshift(GOODBOY);
    }
    this.catalogAt = Date.now();
    this.renderLobby();
  }

  applyUiMode(): void {
    const on = this.client.settings.options.probojUi;
    this.modeOnlineLabel.textContent = on ? 'ONLINE+PROBOJ' : 'ONLINE';
    if (!on) {
      this.catalog = this.serverAI() ? [GOODBOY] : [];
      this.catalogAt = 0;
      this.entrantsGen++;
      this.pendingSeats.names = null;
      this.dropExternalSeats();
    }
    this.renderLobby();
    if (on && this.client.lobbyMode === 'online') void this.refreshEntrants();
  }

  /// Game-only rooms keep only the in-process bot; a host sends the server the
  /// reduced seat list so the next match does not run hidden bots.
  private dropExternalSeats(): void {
    const s = this.client.session;
    const state = s?.lobbyState;
    const net = s?.net;
    if (!s || !state || !s.isHost || !net) return;
    if (net.room !== s.currentRoom && s.currentRoom) return;
    const seats = seatSources(state.bots).filter((name) => name === GOODBOY.name);
    if (seats.length === state.bots.length) return;
    net.setEntrants(seats);
  }

  hide(): void {
    this.el.hidden = true;
  }

  show(): void {
    this.el.hidden = false;
    this.renderLobby();
  }

  /// A fresh room state replaced the optimistic seat selection.
  lobbyChanged(): void {
    this.pendingSeats.names = null;
    this.restoreLineup();
  }

  private restoreLineup(): void {
    const s = this.client.session;
    const state = s?.lobbyState;
    if (!s?.isHost || !state || !this.client.settings.options.probojUi) return;
    const alone = state.players.filter((player) => player.connected).length === 1;
    if (!alone || state.bots.length > 0 || this.restoredLineupFor === s) return;
    if (s.net?.you !== 1) return;
    this.restoredLineupFor = s;
    const names = savedLineup();
    if (names.length > 0) s.net?.setEntrants(names);
  }

  /// Step out of the online match to the room lobby. The match runs on for
  /// everyone else and the server keeps this player's tanks standing still.
  leaveMatch(): void {
    const s = this.client.session;
    if (!s) return;
    s.detached = true;
    this.client.resetMatchView();
    s.net?.setMatch(false);
    this.client.menu.hidden = true;
    this.client.lobbyMode = 'online';
    this.lobbyView.model = this.lobbyModel;
    this.el.hidden = false;
    this.client.setStatus('');
    this.renderLobby();
  }

  /// Rejoin the running match; the server answers with a snapshot.
  rejoinMatch(): void {
    const s = this.client.session;
    if (!s) return;
    s.detached = false;
    s.net?.setMatch(true);
    this.client.setStatus('');
  }

  /// Host only: end the running match for everyone, back to the lobby.
  stopMatch(): void {
    this.client.net?.stopMatch();
  }

  /// List every server this client can reach, and let the player pin one. The
  /// same server under two spellings is one entry, so `localhost` and
  /// `127.0.0.1` do not fill the list twice.
  private async refreshServers(): Promise<void> {
    const generation = ++this.serverGeneration;
    const bases: Array<{ url: URL; label: string }> = [];
    const add = (base: string | null, label: string): void => {
      if (!base) return;
      let url: URL;
      try {
        url = new URL(base);
      } catch {
        return;
      }
      url.search = '';
      url.hash = '';
      if (bases.some((entry) => sameServer(entry.url, url))) return;
      bases.push({ url, label });
    };
    add(pageBase().href, 'this page');
    const override = serverOverride();
    if (override) add(parseServer(override)?.href ?? null, 'link');
    add('http://localhost:1989', 'this device');
    for (const base of this.lanServers) add(base, 'lan');
    add(tunnelBase()?.href ?? null, 'tunnel');
    for (const base of addedServers()) add(base, 'added');
    const chosen = chosenChoice();
    if (chosen?.kind === 'server') add(chosen.base.href, 'pinned');

    const active = serverBase();
    const health = await Promise.all(bases.map(({ url }) => healthMs(url.href)));
    if (generation !== this.serverGeneration) return;
    const buttons: HTMLButtonElement[] = [];
    const auto = document.createElement('button');
    auto.type = 'button';
    auto.textContent = 'AUTO';
    auto.title = 'Use the page default again';
    auto.addEventListener('click', () => this.chooseServer(null));
    buttons.push(auto);
    let listed = 0;
    const manual = chosenChoice()?.kind === 'server';
    bases.forEach(({ url, label }, index) => {
      const ms = health[index];
      const isActive = sameServer(url, active);
      if (ms === null && !isActive) return;
      const where = `${url.host}${url.pathname.replace(/\/$/, '')}`;
      const button = document.createElement('button');
      button.type = 'button';
      if (isActive) {
        const arrow = document.createElement('span');
        arrow.textContent = '\u25b8 ';
        if (manual) arrow.className = 'pin';
        button.append(arrow);
      }
      button.append(
        document.createTextNode(
          `${where} \u00b7 ${label} \u00b7 ${ms === null ? 'unreachable' : `${ms}ms`}`,
        ),
      );
      button.title = `Use ${url.href}`;
      button.addEventListener('click', () => this.chooseServer(new URL(url.href)));
      buttons.push(button);
      listed++;
    });
    this.servers.replaceChildren(...buttons);
    if (listed === 0) this.servers.append('none reachable');
  }

  private chooseServer(base: URL | null): void {
    setChosen(base ? { kind: 'server', base } : null);
    this.catalogAt = 0;
    this.renderLobby();
    void this.refreshEntrants();
    void this.refreshRooms();
    void this.refreshServers();
  }

  private async addServer(): Promise<void> {
    const url = parseServer(this.serverInput.value);
    if (!url) {
      this.fail('enter a server address');
      return;
    }
    const ms = await healthMs(url.href);
    if (ms === null) {
      const mixed = location.protocol === 'https:' && url.protocol === 'http:';
      this.fail(
        mixed
          ? `${url.host} is blocked by this https page; open ${url.href} directly`
          : `${url.host} did not answer`,
      );
      return;
    }
    rememberServer(url.href.replace(/\/$/, ''));
    this.serverInput.value = '';
    this.chooseServer(url);
  }

  /// Ask every reachable server — this one and any found on the LAN — which
  /// rooms are open, so a player does not have to be told a code.
  async refreshRooms(): Promise<void> {
    if (this.el.hidden || this.client.lobbyMode !== 'online' || this.client.session?.lobbyState)
      return;
    const sources = [serverHttp(), ...this.lanServers];
    const [lists, published] = await Promise.all([
      Promise.all(
        sources.map(async (base) => {
          try {
            const rooms = (await (await fetch(`${base}/rooms`)).json()) as {
              code: string;
              players: number;
              kind?: string;
            }[];
            return rooms.map((room) => ({ ...room, base, remote: false }));
          } catch {
            return [];
          }
        }),
      ),
      publishedRooms(),
    ]);
    const merged = new Map<string, RoomRow>();
    for (const room of lists.flat()) merged.set(`${room.base}|${room.code}`, room);
    for (const room of published) {
      const key = `${room.base}|${room.code}`;
      if (!merged.has(key)) merged.set(key, { ...room, kind: 'server', remote: true });
    }
    const rooms = [...merged.values()];
    const signature = rooms
      .map((room) => `${room.base}|${room.code}|${room.kind ?? ''}|${room.players}|${room.remote}`)
      .join('\n');
    if (signature === this.roomsSignature) return;
    this.roomsSignature = signature;
    if (rooms.length === 0) {
      this.rooms.textContent = 'no open rooms yet';
      return;
    }
    this.rooms.replaceChildren(
      ...rooms.map((room) => {
        const peer = room.kind === 'peer';
        const onLan = room.base !== serverHttp();
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'room';
        button.textContent = `${onLan ? 'LAN ' : ''}${room.code} \u00b7 ${room.players}${
          peer ? ' \u00b7 peer' : ''
        }`;
        button.title = room.remote
          ? `open ${room.base}`
          : peer
            ? `a room hosted by a player, ${room.players} in`
            : `${room.players} player${
                room.players === 1 ? '' : 's'
              } in room ${room.code}`;
        button.addEventListener('click', () => {
          if (room.remote) {
            location.href = `${room.base}/?room=${encodeURIComponent(room.code)}`;
            return;
          }
          if (onLan) setChosen({ kind: 'server', base: new URL(room.base) });
          void this.client.startOnline(room.code, 'join', peer, this.spectate.checked);
        });
        return button;
      }),
    );
  }

  /// Look for Tunneler servers on this network, so a phone on a public page can
  /// find a host without a link. Throttled; the SCAN LAN button forces a fresh
  /// scan.
  private async discoverLan(force = false): Promise<void> {
    if (this.lanScanning || (!force && Date.now() - this.lanScannedAt < 15000)) return;
    this.lanScanning = true;
    try {
      this.lanServers = (await scanLan()).servers;
      this.lanScannedAt = Date.now();
    } finally {
      this.lanScanning = false;
    }
    await this.refreshServers();
    if (!this.el.hidden && this.client.lobbyMode === 'online') await this.refreshRooms();
  }

  private async rescanLan(): Promise<void> {
    this.scanButton.disabled = true;
    this.scanButton.textContent = 'SCANNING\u2026';
    await this.discoverLan(true);
    this.scanButton.disabled = false;
    this.scanButton.textContent = 'SCAN LAN';
  }

  /// The page a joiner opens for this room: the room server's own page, or the
  /// page itself when it is that server. A peer room opens the page when others
  /// can reach it, else the tunnel. Null when no shareable page is known.
  private async joinLink(): Promise<URL | null> {
    const room = this.client.net?.room ?? '';
    if (this.sharesPeer()) {
      const page = pageBase();
      const signal = new URL(signalHref());
      if (isLoopback(page.hostname) && sameServer(page, signal)) {
        const lan = await lanPage(page);
        return lan && roomUrl(room, { base: lan, peer: true, signal: lan });
      }
      if (isLoopback(signal.hostname)) return null;
      return roomUrl(room, {
        base: peerPage(page, signal, pageIsPublic()),
        peer: true,
        signal,
      });
    }
    const server = serverBase();
    const lan = classifyHost(server.hostname) === 'local' ? await lanPage() : null;
    const base = serverPage(server, pageBase(), lan);
    return base && roomUrl(room, { base });
  }

  /// The tunnel link: the public page pointed at the tunnel, or the tunnel
  /// itself where the page is not reachable from outside.
  private tunnelLink(tunnel: URL, room: string): URL {
    if (!this.sharesPeer()) return new URL(tunnelJoinLink(tunnel.href, room));
    return roomUrl(room, {
      base: peerPage(pageBase(), tunnel, pageIsPublic()),
      peer: true,
      signal: tunnel,
    });
  }

  private async copyLink(): Promise<void> {
    const tunnel = tunnelBase() ?? (await serverTunnel());
    const link =
      (await this.joinLink()) ??
      (tunnel && this.tunnelLink(tunnel, this.client.net?.room ?? ''));
    if (!link) {
      this.fail('this room is only reachable from this machine; open a tunnel to share it');
      return;
    }
    if (await copyText(link.href)) {
      this.copy.textContent = 'COPIED';
    } else {
      this.copy.textContent = 'COPY FAILED';
      this.fail('the link could not be copied to the clipboard');
    }
    setTimeout(() => (this.copy.textContent = 'COPY LINK'), 1500);
  }

  /// Show the code for the room's own server, plus the tunnel when one is open.
  private async showQr(): Promise<void> {
    const room = this.client.net?.room ?? '';
    const entries: QrEntry[] = [];
    const link = await this.joinLink();
    if (link) entries.push({ label: pageLabel(link.hostname), url: link.href });
    const tunnel = this.sharesPeer() ? null : (tunnelBase() ?? (await serverTunnel()));
    if (tunnel && !sameServer(serverBase(), tunnel)) {
      const url = this.tunnelLink(tunnel, room).href;
      if (!entries.some((entry) => entry.url === url)) {
        entries.push({ label: 'CLOUDFLARE', url });
      }
    }
    openQr(entries);
  }

  /// Open a public tunnel to this machine's server and copy the link a player
  /// elsewhere can open.
  private async createTunnel(): Promise<void> {
    this.tunnel.disabled = true;
    this.tunnel.textContent = 'OPENING\u2026';
    try {
      const res = await fetch(`${serverHttp()}/tunnel`, { method: 'POST' });
      if (!res.ok)
        throw new Error((await res.text()).trim().slice(0, 200) || `the server refused (${res.status})`);
      const { url } = (await res.json()) as { url: string | null };
      if (!url) throw new Error('the server returned no tunnel URL');
      setTunnel(url);
      const link = this.tunnelLink(new URL(url), this.client.net?.room ?? '');
      if (await copyText(link.href)) {
        this.tunnel.textContent = 'LINK COPIED';
      } else {
        this.tunnel.textContent = 'COPY FAILED';
        this.fail(`the tunnel is open at ${url}, but the link could not be copied`);
      }
    } catch (e) {
      this.tunnel.textContent = 'LINK FAILED';
      this.fail(e instanceof Error ? e.message : 'the tunnel could not be opened');
    } finally {
      setTimeout(() => {
        this.tunnel.disabled = false;
        this.tunnel.textContent = 'CREATE LINK';
      }, 1500);
    }
  }

  private fail(message: string): void {
    notify(message, 'negative');
  }

  private closeTunnel(): void {
    setTunnel(null);
    if (!isLocalServer()) return;
    void fetch(`${serverHttp()}/tunnel`, { method: 'DELETE' }).catch(() => {});
  }

  /// One tab per other player, each listing how traffic can reach it. Rows are
  /// updated in place so a hovered tooltip is not thrown away on the next tick.
  private renderPeers(): void {
    const reports = this.peerReports();
    this.peersRoot.hidden = reports.length === 0;
    if (reports.length === 0) return;
    if (!reports.some((report) => report.id === this.selectedPeer)) {
      this.selectedPeer = reports[0].id;
    }
    this.renderTabs(reports);
    const chosen = reports.find((report) => report.id === this.selectedPeer) ?? reports[0];
    this.renderRows(chosen.transports);
    this.renderPeerNote();
  }

  private renderTabs(reports: PeerReport[]): void {
    const same =
      this.tabEls.length === reports.length &&
      this.tabEls.every((tab, i) => tab.id === reports[i].id);
    if (!same) {
      this.tabEls = reports.map((report) => ({ id: report.id, button: this.peerTab(report) }));
      this.peerTabs.replaceChildren(...this.tabEls.map((tab) => tab.button));
    }
    for (const tab of this.tabEls) {
      tab.button.textContent = this.peerName(tab.id);
      tab.button.classList.toggle('on', tab.id === this.selectedPeer);
    }
  }

  private renderRows(transports: TransportReport[]): void {
    const same =
      this.rowEls.length === transports.length &&
      this.rowEls.every((row, i) => row.name.textContent === transports[i].name);
    if (!same) {
      this.rowEls = transports.map(() => this.newRow());
      this.peerBody.replaceChildren(...this.rowEls.map((row) => row.root));
    }
    transports.forEach((transport, i) => {
      const row = this.rowEls[i];
      row.root.title = transport.title;
      row.root.classList.toggle('chosen', transport.used);
      row.dot.className = `conn-dot ${transport.status}`;
      row.name.textContent = transport.name;
      row.status.textContent = this.transportStatus(transport, this.carriesLobby(transport));
      row.detail.textContent = transport.detail;
      row.detail.hidden = transport.detail === '';
    });
  }

  private renderPeerNote(): void {
    this.peersNote.hidden = this.peerRoom();
    this.peersNote.textContent =
      "the game's inputs go over the server; these paths are measurements only";
  }

  /// One tab per other player: the paths to it, then how this client reaches
  /// the server.
  private peerReports(): PeerReport[] {
    const state = this.client.session?.lobbyState;
    if (!state) return [];
    const others = state.players.filter(
      (player) => player.connected && player.id !== this.client.net?.you,
    );
    if (others.length === 0) return [];
    const server = this.serverTransports();
    return others.map((player) => ({
      id: player.id,
      transports: [...(this.client.net?.peerPaths(player.id) ?? []), ...server],
    }));
  }

  /// How this client reaches the server, as one path with its own latency. The
  /// peer rows come from the transport; this is the server path.
  private serverTransports(): TransportReport[] {
    const server = serverHttp();
    const local = isLocalServer();
    const viaTunnel = classifyHost(new URL(server).hostname) === 'tunnel';
    const opened = tunnelBase();
    const game = this.client.net?.gameLatency() ?? null;
    if (!game) this.sampleServer();
    const p50 = game?.p50 ?? this.serverLatency.p50;
    const p95 = game?.p95 ?? this.serverLatency.p95;
    const p99 = game?.p99 ?? null;
    const source = game
      ? `Game socket round trip over the last 60 s (${game.samples} samples).`
      : 'HTTP /health round trip.';
    const note = viaTunnel
      ? 'Reached through a Cloudflare tunnel, which adds a hop.'
      : local
        ? 'The server runs on this machine, so there is no network hop.'
        : 'A direct connection to the server.';
    const also = opened && !viaTunnel ? `\n(A tunnel is also open at ${opened.host} for players elsewhere.)` : '';
    const what = this.peerRoom()
      ? 'The server lists and signals this peer room; the match does not run through it.'
      : "The server orders the inputs and carries the match's inputs.";
    const title =
      `${what}\n` +
      `Your browser \u2192 ${server} \u2192 the server \u2192 and back.\n` +
      `${source}\n${note}${also}`;
    return [
      {
        name: 'SERVER RELAY',
        status: p50 !== null ? 'connected' : this.serverFailed ? 'failed' : 'checking',
        p50,
        p95,
        p99,
        detail: local ? 'this device' : server,
        title,
        used: !this.peerRoom() && p50 !== null,
      },
    ];
  }

  /// Sample the server's round trip over time, so its percentile is meaningful.
  private sampleServer(): void {
    const now = Date.now();
    if (this.serverSampling || now - this.serverSampledAt < 2000) return;
    this.serverSampling = true;
    this.serverSampledAt = now;
    void healthMs(serverHttp()).then((ms) => {
      this.serverSampling = false;
      this.serverFailed = ms === null;
      if (ms !== null) this.serverLatency.add(ms);
    });
  }

  private peerTab(report: PeerReport): HTMLButtonElement {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = this.peerName(report.id);
    button.classList.toggle('on', report.id === this.selectedPeer);
    button.addEventListener('click', () => {
      this.selectedPeer = report.id;
      this.renderPeers();
    });
    return button;
  }

  private peerName(id: number): string {
    const player = this.client.session?.lobbyState?.players.find((p) => p.id === id);
    return player?.names[0] || (id ? `PLAYER ${id}` : 'peer');
  }

  private newRow(): RowEls {
    const root = document.createElement('div');
    root.className = 'conn-row';
    const head = document.createElement('div');
    head.className = 'conn-head';
    const dot = document.createElement('span');
    const name = document.createElement('span');
    name.className = 'conn-name';
    const status = document.createElement('span');
    status.className = 'conn-status';
    head.append(dot, name, status);
    const detail = document.createElement('div');
    detail.className = 'conn-detail';
    root.append(head, detail);
    return { root, dot, name, status, detail };
  }

  /// Whether this row carries the room while it is a lobby. The server row does
  /// when this client is on a server room; a peer edge does when the room is a
  /// peer room.
  private carriesLobby(transport: TransportReport): boolean {
    if (transport.name === 'SERVER RELAY') return !this.peerRoom();
    return this.peerRoom();
  }

  private transportStatus(transport: TransportReport, lobby: boolean): string {
    const latency = latencyText(transport);
    const roles = [lobby ? 'the lobby' : null, transport.used ? 'the game' : null]
      .filter(Boolean)
      .join(' and ');
    if (roles) return latency ? `${roles} \u00b7 ${latency}` : roles;
    if (transport.status === 'connected') return latency || 'available';
    if (transport.status === 'checking') return 'checking\u2026';
    if (transport.status === 'failed') return 'failed';
    return 'not available';
  }

  private renderTransport(s: OnlineSession): void {
    const host = s.isHost;
    const kind = this.client.roomKind();
    this.transportRoot.hidden = false;
    this.transportNow.textContent = transportName(kind);
    this.transportServer.classList.toggle('on', kind === 'server');
    this.transportPeer.classList.toggle('on', kind === 'peer');

    if (kind !== 'server') this.sampleServer();
    const serverReason =
      kind === 'server'
        ? ''
        : this.serverFailed
          ? 'no game server is reachable'
          : s.move.roomSwitchReason('server');
    const peerReason = kind === 'peer' ? '' : s.move.roomSwitchReason('peer');
    this.transportServer.disabled = !host || serverReason !== '';
    this.transportPeer.disabled = !host || peerReason !== '';
    this.transportServer.title =
      serverReason || 'Move the room to the game server; everyone follows';
    this.transportPeer.title = peerReason || 'Move the room into this browser; everyone follows';
  }

  private startTitle(tanks: number, teams: number): string {
    if (tanks < 2) return 'At least two tanks are needed';
    if (teams > tanks) return 'Add tanks or remove teams to start';
    return '';
  }

  renderLobby(): void {
    const onlineMode = this.client.lobbyMode === 'online';
    const s = this.client.session;
    const state = s?.lobbyState ?? null;
    const inRoom = onlineMode && state !== null;
    this.lobbyView.simple = !this.client.settings.options.probojUi;

    this.title.textContent = onlineMode ? 'ONLINE GAME' : 'LOCAL GAME';
    this.badgeOrbit.wrap.hidden = this.lobbyView.simple;
    if (!this.badgeOrbit.wrap.hidden) this.badgeOrbit.build();
    this.modeLocal.classList.toggle('on', !onlineMode);
    this.modeOnline.classList.toggle('on', onlineMode);
    this.join.hidden = !onlineMode || inRoom;
    this.presence.hidden = !inRoom;
    this.setup.hidden = onlineMode && !inRoom;
    const hostKind = hostRoomKind();
    this.hostKindNote.hidden = hostKind === 'server';
    this.kindServer.classList.toggle('on', hostKind === 'server');
    this.kindDirect.classList.toggle('on', hostKind === 'peer');
    this.kindServer.disabled = forcedDirect();
    this.kindServer.title = forcedDirect()
      ? 'This link forces a direct peer room'
      : 'Host the room on the game server';
    this.renderPeers();

    if (!inRoom || !s || !state) {
      this.transportRoot.hidden = true;
      const totalTanks = this.client.roster.players + this.client.localBotCount();
      this.start.hidden = onlineMode;
      this.start.disabled = totalTanks < 2 || this.client.roster.teams > totalTanks;
      this.start.title = this.startTitle(totalTanks, this.client.roster.teams);
      this.ready.hidden = true;
      this.rejoin.hidden = true;
      this.stop.hidden = true;
      if (!onlineMode) this.lobbyView.render();
      return;
    }

    const me = state.players.find((p) => p.id === s.net?.you);
    const connected = state.players.filter((p) => p.connected);
    const totalTanks = connected.reduce((n, p) => n + p.locals, 0) + state.bots.length;
    const allReady = connected.filter((p) => p.locals > 0).every((p) => p.ready);

    this.room.textContent = s.net?.room || '----';
    const hosting = s.isHost && !s.detached;
    const local = isLocalServer();
    this.tunnel.hidden = !hosting;
    this.tunnel.disabled = !local;
    this.tunnel.title = local
      ? 'Open a public link so a player elsewhere can join'
      : 'Only the machine running the server can open a tunnel';
    const host = document.createElement('span');
    host.className = 'badge host';
    host.textContent = 'host';
    this.role.replaceChildren(s.isHost ? 'you are the ' : 'waiting for the ', host);
    this.renderTransport(s);
    this.ready.textContent = me?.ready ? 'UNREADY' : 'READY';
    this.ready.classList.toggle('ready', Boolean(me?.ready));
    this.ready.hidden = s.detached || me?.locals === 0;
    this.start.hidden = s.detached || !s.isHost;
    this.start.disabled = totalTanks < 2 || state.teams > totalTanks;
    this.start.title = this.startTitle(totalTanks, state.teams);
    this.rejoin.hidden = !s.detached;
    this.stop.hidden = !s.detached || !s.isHost;

    this.hint.textContent = s.detached
      ? 'you left the match \u2014 changes apply live; rejoin when done'
      : totalTanks < 2
        ? 'share the link, waiting for at least one more tank'
        : state.teams > totalTanks
          ? 'more teams than tanks \u2014 add tanks or remove teams'
          : !allReady
            ? this.isHost()
              ? 'not everyone is ready \u2014 press START to begin anyway'
              : 'waiting for everyone to ready up'
            : 'starting\u2026';
    this.lobbyView.render();
  }
}
