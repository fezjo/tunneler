import { execFileSync, spawn } from 'node:child_process';
import { existsSync } from 'node:fs';
import { mkdir, readdir, writeFile } from 'node:fs/promises';
import { homedir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const web = join(dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);
const port = 5300 + Math.floor(Math.random() * 600);

async function findChrome() {
  if (process.env.CHROME) return process.env.CHROME;
  const cache = join(homedir(), '.cache/ms-playwright');
  for (const dir of await readdir(cache).catch(() => [])) {
    if (!dir.startsWith('chromium')) continue;
    for (const bin of ['chrome-linux64/chrome', 'chrome-linux/chrome']) {
      const path = join(cache, dir, bin);
      if (existsSync(path)) return path;
    }
  }
  return 'chromium';
}

function waitFor(child, url) {
  return new Promise((resolve, reject) => {
    let poll = 0;
    const stop = (done, value) => {
      clearInterval(poll);
      done(value);
    };
    child.on('error', (error) => stop(reject, error));
    child.on('exit', (code) => stop(reject, new Error(`${child.spawnfile} exited (${code})`)));
    poll = setInterval(async () => {
      try {
        const res = await fetch(url);
        if (res.ok) stop(resolve, undefined);
      } catch {
        // not up yet
      }
    }, 200);
  });
}

async function cdp(debugPort, path) {
  const res = await fetch(`http://127.0.0.1:${debugPort}${path}`, { method: 'PUT' });
  return res.json();
}

function client(ws) {
  const socket = new WebSocket(ws);
  const pending = new Map();
  let id = 0;
  socket.addEventListener('message', (event) => {
    const message = JSON.parse(event.data);
    pending.get(message.id)?.(message);
    pending.delete(message.id);
  });
  const ready = new Promise((resolve) => socket.addEventListener('open', resolve));
  const send = async (method, params = {}) => {
    await ready;
    return new Promise((resolve, reject) => {
      const call = ++id;
      pending.set(call, (message) =>
        message.error ? reject(new Error(message.error.message)) : resolve(message.result),
      );
      socket.send(JSON.stringify({ id: call, method, params }));
    });
  };
  return { send, close: () => socket.close() };
}

const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

const vite = spawn(
  join(web, 'node_modules/.bin/vite'),
  ['--host', '127.0.0.1', '--port', String(port), '--strictPort'],
  { cwd: web, stdio: 'ignore' },
);
let chrome = null;

try {
  chrome = spawn(
    await findChrome(),
    [
      '--headless=new',
      '--no-sandbox',
      '--disable-gpu',
      '--hide-scrollbars',
      '--mute-audio',
      `--remote-debugging-port=${port + 1000}`,
      '--window-size=800,700',
      '--force-device-scale-factor=1',
      'about:blank',
    ],
    { stdio: 'ignore' },
  );
  await waitFor(vite, `http://127.0.0.1:${port}/rules-capture.html`);
  await waitFor(chrome, `http://127.0.0.1:${port + 1000}/json/version`);
  const target = await cdp(port + 1000, '/json/new');
  const page = client(target.webSocketDebuggerUrl);
  await page.send('Page.enable');
  await page.send('Page.navigate', { url: `http://127.0.0.1:${port}/rules-capture.html` });

  for (let attempt = 0; attempt < 240; attempt++) {
    const { result } = await page.send('Runtime.evaluate', {
      expression: 'window.__rulesCapture?.ready === true',
      returnByValue: true,
    });
    if (result.value) break;
    await sleep(100);
    if (attempt === 239) throw new Error('capture page did not become ready');
  }

  const { result: namesResult } = await page.send('Runtime.evaluate', {
    expression: 'window.__rulesCapture.names()',
    returnByValue: true,
  });
  const names = args.length === 0 || args.includes('all') ? namesResult.value : args;
  const outDir = join(web, '..', 'docs/rules/media');
  await mkdir(outDir, { recursive: true });

  for (const name of names) {
    const meta = await page.send('Runtime.evaluate', {
      expression: `window.__rulesCapture.meta(${JSON.stringify(name)})`,
      returnByValue: true,
    });
    const { frames, fps } = meta.result.value;
    const response = await page.send('Runtime.evaluate', {
      expression: `window.__rulesCapture.run(${JSON.stringify(name)})`,
      returnByValue: true,
      awaitPromise: true,
    });
    if (response.exceptionDetails) {
      throw new Error(response.exceptionDetails.exception?.description ?? response.exceptionDetails.text);
    }
    const images = response.result.value;
    if (!Array.isArray(images) || images.length !== frames) {
      throw new Error(`${name}: captured ${images?.length ?? 0} of ${frames} frames`);
    }
    const first = Buffer.from(images[0].split(',')[1], 'base64');
    console.log(`${name}: ${first.readUInt32BE(16)}x${first.readUInt32BE(20)}, ${images.length} frames`);

    const framesDir = join('/tmp/tunneler', `rules-${name}-${process.pid}`);
    await mkdir(framesDir, { recursive: true });
    for (let i = 0; i < images.length; i++) {
      const data = images[i].split(',')[1];
      await writeFile(join(framesDir, `${String(i).padStart(4, '0')}.png`), Buffer.from(data, 'base64'));
    }

    if (frames === 1) {
      const out = join(outDir, `${name}.png`);
      execFileSync('cp', [join(framesDir, '0000.png'), out]);
      console.log(out);
      continue;
    }

    const out = join(outDir, `${name}.gif`);
    execFileSync(
      'ffmpeg',
      [
        '-y',
        '-framerate',
        String(fps),
        '-i',
        join(framesDir, '%04d.png'),
        '-filter_complex',
        '[0:v]split[a][b];[a]palettegen=max_colors=32[p];[b][p]paletteuse=dither=none',
        '-loop',
        '0',
        out,
      ],
      { stdio: 'ignore' },
    );
    console.log(out);
  }
  page.close();
} finally {
  vite.kill();
  chrome?.kill();
}
