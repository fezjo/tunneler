/** The links a player opens to reach a room. A server room's link opens the
 * server's page (its LAN address when the server is on this machine); a peer
 * room's link opens the page when others can reach it, else the tunnel that
 * carries both the client and the signalling. Pure, so the rules can be checked
 * without a page. */

export function isLoopback(host: string): boolean {
  return host === 'localhost' || host === '127.0.0.1' || host === '::1' || host === '[::1]';
}

/// True when two URLs name the same server, ignoring a trailing slash, an
/// `index.html`, and the query a room link adds. The loopback spellings are one
/// server: `localhost` and `127.0.0.1` on the same port are the same machine.
export function sameServer(a: URL, b: URL): boolean {
  return hostKey(a) === hostKey(b) && path(a) === path(b);
}

function hostKey(url: URL): string {
  const host = isLoopback(url.hostname) ? 'localhost' : url.hostname;
  return `${url.protocol}//${host}${url.port ? `:${url.port}` : ''}`;
}

function path(url: URL): string {
  return url.pathname.replace(/\/index\.html?$/i, '/').replace(/\/$/, '');
}

/// The page directory of a server base, so a room link lands on the page rather
/// than on a file or a prefix without its slash.
export function pageDir(url: URL): URL {
  const page = new URL(url);
  page.search = '';
  page.hash = '';
  const path = page.pathname.replace(/\/index\.html?$/i, '/');
  page.pathname = path.endsWith('/') ? path : `${path}/`;
  return page;
}

/// The page a joiner opens for a room on `server`: the LAN address of a server
/// on this machine, the page itself when it is the server, else the server's own
/// page. Null when the room is on this machine and no LAN address is known.
export function serverPage(server: URL, page: URL, lan: URL | null): URL | null {
  if (isLoopback(server.hostname)) return lan && pageDir(lan);
  if (sameServer(server, page)) return pageDir(page);
  return pageDir(server);
}

/// The page a peer room's link opens: the page when other devices can reach it,
/// else the signalling server, which serves the client itself.
export function peerPage(page: URL, signal: URL, pageIsPublic: boolean): URL {
  return pageDir(pageIsPublic ? page : signal);
}

interface RoomLink {
  base: string | URL;
  peer?: boolean;
  /// The server that carries signalling, for a peer room.
  signal?: string | URL;
}

/// A room's join URL: `base` with the room parameters. `base` is the page that
/// hosts the room, so a server room needs no `server`; a peer room names the
/// server its signalling goes through when that is not the page.
export function roomUrl(room: string, link: RoomLink): URL {
  const url = new URL(link.base);
  url.search = '';
  url.searchParams.set('room', room);
  if (link.peer) {
    url.searchParams.set('direct', '1');
    pin(url, link.signal);
  }
  return url;
}

function pin(url: URL, server: string | URL | undefined): void {
  if (!server) return;
  const base = new URL(server);
  if (!sameServer(url, base)) url.searchParams.set('server', base.href);
}
