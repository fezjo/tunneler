import { spawn } from 'node:child_process';
import { existsSync, watch } from 'node:fs';
import { createServer } from 'node:net';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const root = join(web, '..');
const netAddr = process.env.TUNNELER_ADDR ?? '0.0.0.0:1989';
const wasmArgs = [
  'build',
  'crates/tunneler-wasm',
  '--target',
  'web',
  '--out-dir',
  '../../web/src/wasm/pkg',
  '--out-name',
  'tunneler_wasm',
];

let building = false;
let buildQueued = false;

function wasmBuild() {
  if (building) {
    buildQueued = true;
    return;
  }
  building = true;
  console.log('[wasm] building');
  const child = spawn('wasm-pack', wasmArgs, { cwd: root, stdio: 'inherit' });
  child.on('error', () => {
    building = false;
    console.error('[wasm] wasm-pack is not installed');
  });
  child.on('exit', (code) => {
    building = false;
    console.log(`[wasm] ${code === 0 ? 'ok' : `failed (${code})`}`);
    if (buildQueued) {
      buildQueued = false;
      wasmBuild();
    } else if (code === 0 && dist) {
      rebuildDist();
    }
  });
}

let server = null;
let serverDirty = false;
let serverBusy = false;

function portFree(host, port) {
  return new Promise((resolve) => {
    const probe = createServer();
    probe.once('error', () => resolve(false));
    probe.once('listening', () => probe.close(() => resolve(true)));
    probe.listen(port, host);
  });
}

async function startServer() {
  const at = netAddr.lastIndexOf(':');
  const host = netAddr.slice(0, at);
  const port = Number(netAddr.slice(at + 1));
  if (!(await portFree(host, port))) {
    console.error(
      `[net] ${netAddr} is already in use — another tunneler-net is probably running.\n` +
        '      stop it and restart:  pkill -f tunneler-net',
    );
    process.exit(1);
  }
  console.log('[net] starting');
  const child = spawn('cargo', ['run', '-p', 'tunneler-net'], {
    cwd: root,
    stdio: 'inherit',
    detached: true,
  });
  child.on('exit', (code) => {
    if (server !== child) return;
    server = null;
    console.log(`[net] exited (${code})`);
  });
  server = child;
}

function killGroup(child) {
  if (!child || !child.pid) return;
  try {
    process.kill(-child.pid, 'SIGINT');
  } catch {
    child.kill('SIGINT');
  }
}

function stopServer() {
  return new Promise((resolve) => {
    const dying = server;
    server = null;
    if (!dying) return resolve();
    const timer = setTimeout(resolve, 2000);
    dying.once('exit', () => {
      clearTimeout(timer);
      resolve();
    });
    killGroup(dying);
  });
}

async function restartServer() {
  serverDirty = true;
  if (serverBusy) return;
  serverBusy = true;
  while (serverDirty) {
    serverDirty = false;
    await stopServer();
    await startServer();
  }
  serverBusy = false;
}

function protoGen() {
  console.log('[proto] generating');
  const child = spawn('npm', ['run', 'proto'], { cwd: web, stdio: 'inherit' });
  child.on('error', () => console.error('[proto] npm is not installed'));
}

let rebuildTimer = null;

function rebuild() {
  clearTimeout(rebuildTimer);
  rebuildTimer = setTimeout(() => {
    wasmBuild();
    restartServer();
  }, 150);
}

let vite = null;
let dist = null;
const viteBin = join(web, 'node_modules', '.bin', 'vite');

function startDist() {
  console.log('[dist] building');
  const child = spawn(viteBin, ['build', '--watch'], { cwd: web, stdio: 'inherit' });
  child.on('error', () => {
    console.error('[web] could not start the dist build');
    shutdown(1);
  });
  dist = child;
}

function rebuildDist() {
  const old = dist;
  dist = null;
  old.once('exit', startDist);
  old.kill('SIGINT');
}

function shutdown(code = 0) {
  vite?.kill('SIGINT');
  dist?.kill('SIGINT');
  killGroup(server);
  server = null;
  process.exit(code);
}
process.on('SIGINT', shutdown);
process.on('SIGTERM', shutdown);

async function boot() {
  await startServer();
  wasmBuild();
  watch(join(root, 'crates'), { recursive: true }, (_event, file) => {
    if (file?.endsWith('.proto')) {
      protoGen();
      rebuild();
    } else if (file?.endsWith('.rs') || file?.endsWith('.toml')) {
      rebuild();
    }
  });
  watch(join(root, 'Cargo.toml'), rebuild);

  if (!existsSync(viteBin)) {
    console.error('[web] missing web/node_modules — run:  cd web && npm ci');
    shutdown(1);
  }

  startDist();

  vite = spawn(viteBin, [], { cwd: web, stdio: 'inherit' });
  vite.on('error', () => {
    console.error('[web] could not start the dev server');
    shutdown(1);
  });
  vite.on('exit', (code) => shutdown(code ?? 0));
}

void boot();
