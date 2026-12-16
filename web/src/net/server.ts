/** The authoritative server this client talks to. Normally the page's own
 * origin; the `server` query parameter points a statically hosted page at a
 * different server (a local one, or a tunnel to one). */

import { isLoopback } from './share';

export function serverOverride(): string | null {
  return new URLSearchParams(location.search).get('server');
}

/// Parse a server address typed or linked without a scheme. Loopback and
/// private addresses default to http, public hosts to the page's scheme.
export function parseServer(raw: string): URL | null {
  const text = raw.trim();
  if (!text) return null;
  try {
    const url = normalize(new URL(withScheme(text)));
    return url.protocol === 'http:' || url.protocol === 'https:' ? url : null;
  } catch {
    return null;
  }
}

const SERVERS_KEY = 'tunneler.servers';

export function addedServers(): string[] {
  try {
    const raw = JSON.parse(localStorage.getItem(SERVERS_KEY) ?? '[]') as unknown;
    return Array.isArray(raw) ? raw.filter((value): value is string => typeof value === 'string') : [];
  } catch {
    return [];
  }
}

export function rememberServer(href: string): void {
  const servers = addedServers().filter((value) => value !== href);
  servers.push(href);
  try {
    localStorage.setItem(SERVERS_KEY, JSON.stringify(servers.slice(-8)));
  } catch {
    // storage full or blocked; the server still works for this session
  }
}

let detected: string | null = null;

/// The server this client settled on, or a direct peer. A peer choice may name
/// the server its signalling runs through.
type ServerChoice = { kind: 'server'; base: URL } | { kind: 'peer'; base?: URL };

let chosen: ServerChoice | null = null;
let tunnel: URL | null = null;

/** Look for a server running on this machine, so a page hosted elsewhere can use
 * it without a `server` parameter. A page that a Tunneler server itself serves
 * always uses that server, so its room links name one server for everyone. */
export async function detectLocalServer(): Promise<void> {
  if (serverOverride() || isLoopback(location.hostname)) return;
  const [pageServer, localServer] = await Promise.all([
    isTunnelerServer(`${location.origin}${basePath()}`, 1500),
    isTunnelerServer('http://localhost:1989', 400),
  ]);
  if (!localServer) return;
  if (!pageServer) detected = 'localhost:1989';
}

async function isTunnelerServer(base: string, timeout: number): Promise<boolean> {
  const reply = await fetchWithTimeout(`${base.replace(/\/$/, '')}/health`, timeout);
  return reply?.ok === true && reply.text.trim() === 'ok';
}

interface HttpReply {
  ok: boolean;
  text: string;
  /// Milliseconds until the response headers arrived.
  ms: number;
}

/// A GET that gives up after `timeout` milliseconds, or null when it fails.
export async function fetchWithTimeout(
  url: string,
  timeout: number,
  init?: RequestInit,
): Promise<HttpReply | null> {
  const abort = new AbortController();
  const timer = setTimeout(() => abort.abort(), timeout);
  const start = performance.now();
  try {
    const res = await fetch(url, { ...init, signal: abort.signal });
    const ms = Math.round(performance.now() - start);
    return { ok: res.ok, text: await res.text(), ms };
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

/** The server this client settled on, or null to fall back to the page's own
 * choice (a `server` parameter, a detected local server, else the origin). */
export function setChosen(choice: ServerChoice | null): void {
  chosen = choice;
}

export function chosenChoice(): ServerChoice | null {
  return chosen;
}

export function serverBase(): URL {
  if (chosen?.base) return chosen.base;
  const raw = serverOverride() ?? detected;
  if (raw) return normalize(new URL(withScheme(raw)));
  return new URL(`${location.origin}${basePath()}`);
}

export function serverWs(): string {
  return wsOf(serverBase());
}

export function serverHttp(): string {
  return httpOf(serverBase());
}

/** The signalling socket for a peer room. A `server` parameter from a join link
 * wins, then a tunnel this client opened, then the page's own origin — so both
 * players signal through the same server, which need not be the page's. */
export function signalWs(): string {
  return wsOf(signalBase());
}

function signalHttp(): string {
  return httpOf(signalBase());
}

export function signalHref(): string {
  return signalBase().href;
}

/// The WebSocket base for the server or signalling address a room was opened on.
export function wsBaseUrl(base: string): string {
  return wsOf(normalize(new URL(withScheme(base))));
}

/// The HTTP base for the server or signalling address a room was opened on.
function httpBaseUrl(base: string): string {
  return httpOf(normalize(new URL(withScheme(base))));
}

function signalBase(): URL {
  if (chosen?.kind === 'peer' && chosen.base) return chosen.base;
  const override = serverOverride();
  if (override) return normalize(new URL(withScheme(override)));
  if (tunnel) return tunnel;
  return new URL(`${location.origin}${basePath()}`);
}

/// Remember (or forget) the public tunnel this client opened, so peer
/// signalling can run through it instead of the page's origin.
export function setTunnel(url: string | null): void {
  tunnel = url ? normalize(new URL(withScheme(url))) : null;
}

export function tunnelBase(): URL | null {
  return tunnel;
}

/** The public tunnel this client's server has open, if any. A host's tunnel is
 * server state, so a joiner's QR page can show the link too. */
export async function serverTunnel(): Promise<URL | null> {
  if (tunnel) return tunnel;
  try {
    const res = await fetch(`${serverHttp()}/tunnel`, { cache: 'no-store' });
    if (!res.ok) return null;
    const { url } = (await res.json()) as { url: string | null };
    return url ? normalize(new URL(withScheme(url))) : null;
  } catch {
    return null;
  }
}

/** One round-trip to a base's `/health`, or null when it does not answer. */
export async function healthMs(base: string): Promise<number | null> {
  const reply = await fetchWithTimeout(`${base.replace(/\/$/, '')}/health`, 2000, {
    cache: 'no-store',
  });
  return reply?.ok ? reply.ms : null;
}

/** The STUN/TURN servers the signalling server offers. */
export async function iceServers(base?: string): Promise<RTCIceServer[]> {
  try {
    const res = await fetch(`${base ? httpBaseUrl(base) : signalHttp()}/ice`);
    if (res.ok) {
      const body = (await res.json()) as { iceServers?: RTCIceServer[] };
      return body.iceServers ?? [];
    }
  } catch {
    // no config; host candidates only
  }
  return [];
}

function wsOf(base: URL): string {
  return `${base.protocol === 'https:' ? 'wss' : 'ws'}://${base.host}${withoutSlash(base.pathname)}`;
}

function httpOf(base: URL): string {
  return `${base.protocol}//${base.host}${withoutSlash(base.pathname)}`;
}

/// How a server address is reached.
type ServerClass = 'local' | 'lan' | 'public' | 'tunnel';

export function classifyHost(host: string): ServerClass {
  if (isLoopback(host)) return 'local';
  if (isPrivate(host)) return 'lan';
  if (host.endsWith('.trycloudflare.com')) return 'tunnel';
  return 'public';
}

/// The directory this page is served from, so the client follows a reverse
/// proxy's path prefix (`/tunneler/`) as well as the root (`/`).
export function basePath(): string {
  return location.pathname.slice(0, location.pathname.lastIndexOf('/') + 1);
}

/// Drop a trailing slash (`/tunneler/` -> `/tunneler`, `/` -> ``), so a caller
/// can append `/ws` or `/rooms` without doubling it.
function withoutSlash(path: string): string {
  return path.replace(/\/$/, '');
}

/// The page this browser was served from, as a room-link base.
export function pageBase(): URL {
  return new URL(`${location.origin}${basePath()}`);
}

/// The page a server serves on the LAN, or null when it cannot be learned. Only
/// a server on this machine, listening beyond loopback, has such an address.
export async function lanPage(base: URL = serverBase()): Promise<URL | null> {
  try {
    const res = await fetch(`${httpOf(base)}/addresses`);
    if (!res.ok) return null;
    const { port, addresses } = (await res.json()) as { port: number; addresses: string[] };
    if (addresses.length === 0) return null;
    return new URL(`http://${addresses[0]}:${port}${base.pathname}`);
  } catch {
    return null;
  }
}

/** True when the server this client talks to runs on this machine, so it can be
 * exposed with a tunnel. */
export function isLocalServer(): boolean {
  return isLoopback(serverBase().hostname);
}

/** The link a player elsewhere opens for a tunnel: the public page pointed at
 * the tunnel, or the tunnel itself when the page is not reachable from outside. */
export function tunnelJoinLink(tunnel: string, room: string): string {
  const viaPage = pageIsPublic();
  const url = viaPage ? new URL(location.href) : new URL(tunnel);
  url.search = '';
  url.searchParams.set('room', room);
  if (viaPage) url.searchParams.set('server', tunnel);
  return url.toString();
}

/// True when a device outside this network can open the page: a DNS name, a
/// tunnel, or any other non-private host.
export function pageIsPublic(): boolean {
  const host = location.hostname;
  return !isLoopback(host) && !/^\d{1,3}(\.\d{1,3}){3}$/.test(host) && !host.endsWith('.local');
}

function withScheme(raw: string): string {
  if (/^[a-z][a-z0-9+.-]*:\/\//i.test(raw)) return raw;
  const host = new URL(`http://${raw}`).hostname;
  const scheme =
    isLoopback(host) || isPrivate(host) ? 'http' : location.protocol === 'https:' ? 'https' : 'http';
  return `${scheme}://${raw}`;
}

function normalize(url: URL): URL {
  if (url.protocol === 'ws:') url.protocol = 'http:';
  if (url.protocol === 'wss:') url.protocol = 'https:';
  return url;
}

/// A private (RFC1918, link-local, or mDNS) address, i.e. one only reachable on
/// the same network.
function isPrivate(host: string): boolean {
  if (host.endsWith('.local')) return true;
  const parts = host.split('.').map(Number);
  if (parts.length !== 4 || parts.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) {
    return false;
  }
  const [a, b] = parts;
  return (
    a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254)
  );
}
