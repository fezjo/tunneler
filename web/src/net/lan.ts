import { basePath, classifyHost, fetchWithTimeout, isLocalServer, serverHttp } from './server';

const SCAN_TIMEOUT_MS = 400;
const LAN_PORT = 1989;

interface LanRoom {
  code: string;
  base: string;
  players: number;
}

interface LanScan {
  /// `http://host:1989` for every server that answered.
  servers: string[];
}

/// Enumerate Tunneler servers on this machine's subnet. A browser cannot hear
/// UDP, so this uses the page's own address when it is an IP, else learns the
/// local address through WebRTC, and probes the /24.
export async function scanLan(): Promise<LanScan> {
  const prefix = originPrefix() ?? (await webRtcPrefix());
  if (!prefix) return { servers: [] };
  if (location.protocol === 'https:' && classifyHost(`${prefix}.1`) !== 'local') {
    return { servers: [] };
  }
  const probes = Array.from({ length: 254 }, (_, i) => probe(`http://${prefix}.${i + 1}`));
  const servers = (await Promise.all(probes)).filter((base): base is string => base !== null);
  return { servers };
}

/// Publish the rooms on a local server this machine runs, so a device behind
/// the same public address can find them from a page hosted elsewhere.
export async function announceLocalRooms(): Promise<void> {
  if (!isLocalServer() || classifyHost(location.hostname) === 'local') return;
  const base = serverHttp();
  try {
    const [roomsRes, addressesRes] = await Promise.all([
      fetch(`${base}/rooms`, { cache: 'no-store', signal: AbortSignal.timeout(2000) }),
      fetch(`${base}/addresses`, { cache: 'no-store', signal: AbortSignal.timeout(2000) }),
    ]);
    if (!roomsRes.ok || !addressesRes.ok) return;
    const rooms = (await roomsRes.json()) as { code: string; players: number; kind?: string }[];
    const { port, addresses } = (await addressesRes.json()) as {
      port: number;
      addresses: string[];
    };
    const target = `${publishedBase()}/lan/rooms`;
    for (const room of rooms) {
      if (room.kind === 'peer') continue;
      for (const address of addresses) {
        await fetch(target, {
          method: 'POST',
          headers: { 'content-type': 'application/json' },
          body: JSON.stringify({ code: room.code, address, port, players: room.players }),
          signal: AbortSignal.timeout(2000),
        }).catch(() => {});
      }
    }
  } catch {
    // no local server, or the page's server does not publish rooms
  }
}

/// Rooms a host behind this public address published for its local server.
export async function publishedRooms(): Promise<LanRoom[]> {
  if (classifyHost(location.hostname) === 'lan') return [];
  try {
    const res = await fetch(`${publishedBase()}/lan/rooms`, {
      cache: 'no-store',
      signal: AbortSignal.timeout(2000),
    });
    return res.ok ? ((await res.json()) as LanRoom[]) : [];
  } catch {
    return [];
  }
}

function publishedBase(): string {
  return `${location.origin}${basePath()}`.replace(/\/$/, '');
}

/// The /24 the page itself is served from, when it is a private IPv4.
function originPrefix(): string | null {
  const host = location.hostname;
  if (!/^\d{1,3}(\.\d{1,3}){3}$/.test(host)) return null;
  if (classifyHost(host) !== 'lan') return null;
  return host.split('.').slice(0, 3).join('.');
}

async function webRtcPrefix(): Promise<string | null> {
  const ip = await localIPv4();
  return ip ? ip.split('.').slice(0, 3).join('.') : null;
}

async function probe(host: string): Promise<string | null> {
  const base = `${host}:${LAN_PORT}`;
  const reply = await fetchWithTimeout(`${base}/health`, SCAN_TIMEOUT_MS, { cache: 'no-store' });
  return reply?.ok ? base : null;
}

/// The machine's IPv4, leaked by an ICE host candidate. Chrome replaces these
/// with an mDNS `.local` name, in which case this returns null.
function localIPv4(): Promise<string | null> {
  if (typeof RTCPeerConnection === 'undefined') return Promise.resolve(null);
  const pc = new RTCPeerConnection({ iceServers: [] });
  return new Promise((resolve) => {
    const done = (value: string | null): void => {
      pc.close();
      resolve(value);
    };
    const timer = setTimeout(() => done(null), 1000);
    pc.onicecandidate = (e) => {
      const found = /(\d{1,3}(?:\.\d{1,3}){3})/.exec(e.candidate?.candidate ?? '');
      if (found) {
        clearTimeout(timer);
        done(found[1]);
      }
    };
    pc.createDataChannel('scan');
    pc.createOffer()
      .then((offer) => pc.setLocalDescription(offer))
      .catch(() => done(null));
  });
}
