import type { Candidate, ConnectionInfo, Route } from './rtc';

/// How one ICE candidate reads: `udp 192.168.1.9:52100 (host)`.
function candidateText(candidate: Candidate): string {
  const where = candidate.port === null ? candidate.address : `${candidate.address}:${candidate.port}`;
  return `${candidate.protocol} ${where} (${candidate.type})`;
}

/// The two ends of a route: `udp 192.168.1.5:54321 (host) → udp 192.168.1.9:52100 (host)`.
function pairText(route: Route): string {
  const local = route.local ? candidateText(route.local) : '?';
  const remote = route.remote ? candidateText(route.remote) : '?';
  return `${local} \u2192 ${remote}`;
}

function tagOf(route: Route): string {
  if (route.kind === 'lan') return 'on the lan';
  return 'direct';
}

function listText(candidates: Candidate[]): string {
  return candidates.length === 0 ? 'none' : candidates.map(candidateText).join(', ');
}

/// The lines under a peer path: the winning pair, every candidate each side
/// offered, and the negotiation state.
export function peerDetail(conn: ConnectionInfo | null, state: string): string {
  if (!conn) return state === 'failed' ? 'no path found' : 'connecting\u2026';
  const head = conn.route ? `${tagOf(conn.route)} \u00b7 ${pairText(conn.route)}` : 'no route';
  return `${head}\nlocal: ${listText(conn.local)}\nremote: ${listText(conn.remote)}\n${stateLines(conn)}`;
}

function stateLines(conn: ConnectionInfo | null): string {
  if (!conn) return 'no connection';
  const { connection, ice, gathering } = conn.state;
  return `ice ${ice} \u00b7 gather ${gathering} \u00b7 conn ${connection}`;
}

/// The tooltip for a peer path, naming each hop in the chain.
export function peerTitle(conn: ConnectionInfo | null, state: string): string {
  if (state === 'failed' && (!conn || !conn.route)) {
    return 'No direct WebRTC path to this player was found (each side is behind a NAT).';
  }
  const route = conn?.route;
  if (!route) return `Trying a direct link to this player\u2026`;
  if (route.kind === 'lan') {
    return (
      `A direct WebRTC channel to this player.\n${pairText(route)}\n` +
      `Both ends are on the same network, so nothing leaves the LAN and no server carries the game.`
    );
  }
  return (
    `A direct WebRTC channel to this player across the internet.\n${pairText(route)}\n` +
    `The two devices reached each other without a server.`
  );
}
