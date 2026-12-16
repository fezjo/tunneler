import { connect, createServer } from 'node:net';
import { serverBinary, sleep, startServer } from './harness.mjs';

export const LOCAL = 'http://127.0.0.1:1989';

/// A listener on this port is the lock. The kernel drops it when the process
/// dies, so no lock can go stale, and it is scoped to the network namespace
/// like 1989 itself.
const LOCK_PORT = 38984;
const LOCK_WAIT_MS = 240_000;

let lock = null;
let local = null;

function portOpen(port) {
  return new Promise((resolve) => {
    const socket = connect(port, '127.0.0.1');
    socket.once('connect', () => {
      socket.destroy();
      resolve(true);
    });
    socket.once('error', () => resolve(false));
  });
}

async function running(base) {
  try {
    const res = await fetch(`${base}/health`, { signal: AbortSignal.timeout(2000) });
    return (await res.text()) === 'ok';
  } catch {
    return false;
  }
}

function listen(port) {
  return new Promise((resolve, reject) => {
    const server = createServer();
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve(server));
  });
}

async function lockPort() {
  for (let waited = 0; ; waited += 100) {
    try {
      return await listen(LOCK_PORT);
    } catch (error) {
      if (error.code !== 'EADDRINUSE') throw error;
    }
    if (waited >= LOCK_WAIT_MS) {
      throw new Error(`port 1989 stayed locked by another e2e run for ${waited} ms`);
    }
    await sleep(100);
  }
}

function unlock() {
  lock?.close();
  lock = null;
}

/// True when a tunneler server answers on 1989. A server that just died can
/// still hold the port for a few milliseconds, so a failed health check is
/// retried before the port counts as someone else's.
async function tunnelerOn1989() {
  for (let i = 0; i < 20; i++) {
    if (!(await portOpen(1989))) return false;
    if (await running(LOCAL)) return true;
    await sleep(50);
  }
  throw new Error('port 1989 is in use by something other than tunneler-net');
}

/// Start a server on 1989, or reuse one already there. Returns the server to
/// stop, or null when the one that answered belongs to someone else. Holds the
/// lock until `closeLocalServer`.
export async function openLocalServer() {
  if (lock) throw new Error('port 1989 is already open in this process');
  lock = await lockPort();
  try {
    if (await tunnelerOn1989()) return null;
    local = await startServer(serverBinary(), 1989, '0.0.0.0');
    return local;
  } catch (error) {
    unlock();
    throw error;
  }
}

export async function closeLocalServer(server) {
  if (server) {
    await server.stop();
  }
  if (local === server) local = null;
  unlock();
}

const killLocal = () => local?.proc.kill('SIGKILL');

process.once('exit', killLocal);
for (const signal of ['SIGINT', 'SIGTERM']) {
  process.once(signal, async () => {
    await closeLocalServer(local);
    process.exit(1);
  });
}
