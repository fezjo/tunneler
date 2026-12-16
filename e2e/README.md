# WebRTC end-to-end

Automated browser tests that drive the real client against a locally spawned
`tunneler-net`. The `s*` files run a `docs/SCENARIOS.md` checklist over a room
opened on a carrier; the other `*.test.mjs` files cover one behaviour each.

## Run

```
cd e2e
npm install
npx playwright-core install chromium
npm test
```

From the repository root, `mise run e2e:setup` does the install steps once, and
`mise run e2e` runs the suite.

`npm test` runs the default suite, each file in its own process, and prints a
line as each run finishes and a summary at the end. In the default suite every
file runs at two devices; the `s*`, `room-move`, `outage`, `host-server`, `lan`,
`server-list` and `pinned-server` files also run at three. Three runs go at a
time (`E2E_JOBS` overrides). `host-server` and `lan` start a server on port 1989 and
hold a listener on port 38984 while they use it, so they wait for each other,
and for any other checkout running them on the same machine. The server is
built once before the runs start, and a run that outlives `E2E_TIMEOUT` (default
five minutes) is killed with its process group, servers and their cloudflared
included, and reported FAIL. A test stops its server with SIGTERM, so the server
takes its own children down, and SIGKILL only after five seconds. A failed run is reported at once;
`E2E_RETRIES=1` repeats it, which helps when three browsers at once starve a
latency measurement. Each file reads the device count from `E2E_DEVICES`
(default 2). For a targeted run at one count, call the file directly, for
example `E2E_DEVICES=3 node s1.test.mjs`.

Network-dependent, outside the default suite: `npm test -- tunnel.test.mjs`
runs the Cloudflare scenarios one after another on one server, so they share
the one quick tunnel it opens: a joiner's QR page shows the host's tunnel, `S4`
plays a server room through it, `S8a` finds and plays a browser-owned peer room
through it, and a server room's lobby stays idle through it for 150 s. The
tunnel is closed when the run ends, pass or fail. It runs at three devices only,
with a fifteen-minute timeout. It needs the internet and `cloudflared` on `PATH`
(without it, it prints `SKIP` and exits 77, which the runner reports as SKIP).

Prerequisites: a built server (`cargo build -p tunneler-net`) and a built client
(`cd web && npm run build`). The tests rebuild the server themselves unless
`E2E_SKIP_BUILD=1` is set.

## Bad links

`badnet.sh` runs a command in a private network namespace whose loopback carries
a netem qdisc, so a local server room or peer room really sees latency, jitter,
loss and a bandwidth cap. It needs no root and leaves the host network alone:

```
./badnet.sh --netem "delay 80ms 20ms distribution normal loss 1%" -- \
  env E2E_SKIP_BUILD=1 node s1.test.mjs
./badnet.sh --netem "delay 150ms rate 1mbit" -- \
  env E2E_SKIP_BUILD=1 node s2a.test.mjs
```

Build and `npm install` before entering the namespace: it has no network, and a
host server on `localhost:1989` is not visible inside it. See
[Network conditions](#network-conditions) for the parameters. By default the server they spawn offers no STUN, so
ICE uses host candidates only.

## Network conditions

`badnet.sh` shapes both carriers: the server's WebSocket and a local peer room's
WebRTC edges. The netem parameters are the kernel's:

- **latency**: `delay 100ms` makes a round trip 200 ms.
- **jitter**: `delay 100ms 20ms distribution normal`; the second value is the
  spread around the delay.
- **loss**: `loss 2%` is random; `loss gemodel 5% 10% 70% 0.1%` makes bursts.
  TCP carries the server socket, so loss shows up as retransmit stalls; SCTP does
  the same for a data channel.
- **bandwidth**: `rate 1mbit` is one token bucket on loopback. Two-way traffic
  shares it, so each direction gets about half under load.
- **reorder and corruption**: `delay 10ms reorder 25% 50%` (reordering needs a
  delay), `duplicate 1%`, `corrupt 0.1%`.

The namespace has no outside network. Build the server, the client and
`e2e/node_modules` before entering it; `E2E_SKIP_BUILD=1` avoids a redundant
`cargo build`. For manual play, start the server and the browser inside it:

```
cargo build --release -p tunneler-net
e2e/badnet.sh --netem "delay 150ms loss 3% rate 1mbit" -- bash
target/release/tunneler-net &
chromium --no-sandbox http://127.0.0.1:1989
```

The namespace maps you to root, so Chromium needs `--no-sandbox`. Host an online
room in one tab and join it from the other.

Asymmetric up and down needs a real interface rather than loopback: a root
qdisc on `wlan0` shapes only that machine's upload, so shape the other device's
upload too or add an ingress qdisc through `ifb`. Chrome DevTools' network
throttling covers HTTP and WebSocket only, not WebRTC. For deterministic
in-test shaping, `harness.mjs`'s `SHAPE_RTC` delays a page's data-channel sends;
`outage.mjs` cuts and refuses connections.

### Measuring a real link

`remote-measure.mjs` drives one page for `--seconds` and prints a `REPORT` line
with the client's measurement overlay (see the measurement overlay in
`docs/NETWORKING.md`). Both ends must load a build that contains the overlay.

```
node remote-measure.mjs --role host --room NAME --seconds 60 \
  --url http://127.0.0.1:1989

node remote-measure.mjs --role join --room NAME --seconds 60 \
  --url https://<public page>/tunneler --user tunneler
```

The host opens the room and waits; start the joiner within that window. The two
roles may use different URLs, so the host can play over the LAN while the joiner
comes in through the public name. `--pass` fills the page's password,
`--executable` selects a Chromium binary, and `MAP_HOST="name address"` pins a
name with Chromium's resolver rules when the system resolver is stale. The
harness is for measurements, not for `npm test`.

## Layout

- `run-all.mjs` runs the default suite: one process per file, at two devices,
  and at three for the files that use it.
- `harness.mjs` spawns the server and browser and records each page's data
  channels, wasm sim tick, world hashes and applied inputs, so tests assert real
  transport and sim state, not a DOM proxy for it.
- `rooms.mjs` opens a room on a carrier and absorbs how its pages are reached:
  `serverRoom(ctx, { devices, tunnel })` joins by the `?room` link (or through a
  Cloudflare link), `peerRoom(ctx, { devices, tunnel })` joins by the
  `?direct` link (or through a Cloudflare link found in the room list). Both return a handle `{ code, kind, host, guests, pages,
  url, tunnelUrl, expectedPath }`. The tunnel readiness poll, the
  `localhost:1989` abort live here too.
- `steps.mjs` holds one function per checklist item; each takes a room handle,
  works in the lobby it finds, starts a match when it needs one, and throws a
  precise message on failure.
- `local-server.mjs` starts or reuses a server on port 1989 and holds a
  listener on port 38984 as a cross-process lock.
- `outage.mjs` puts a TCP proxy in front of the server and can drop every
  connection, refuse new ones, then let them back in; an optional handshake
  delay keeps a reconnecting socket in CONNECTING across several frames.
- `badnet.sh` runs a command in a private network namespace with a netem qdisc.
- `pipeline.mjs` prints per-phase client and server timings (`npm run profile`).
- `remote-measure.mjs` and `remote-run.sh` measure latency between two hosts.
- `s1`, `s2a` and `tunnel` (S4 and S8a) run the `docs/SCENARIOS.md` checklists. The
  other test files cover one behaviour each; `run-all.mjs` names the default
  suite. A step a scenario cannot support (a server-socket reconnect on a peer
  room, say) is simply not listed.

## Scenarios

- `s1` — the laptop runs the server and hosts the room; the phone opens its
  address, finds the room in the list and joins. Server carrier.
- `s2a` — the phone hosts a peer room registered on the laptop's server; the
  laptop finds it in the list and joins. Star peer.
- `tunnel` — over one Cloudflare link: a joiner's QR page shows it; S4, the
  laptop hosts a server room and the phones join through the public URL; S8a,
  the laptop shares the link so the phones find and join a peer room through it;
  a server room's lobby stays idle through it for 150 s, and keepalive pings keep
  the edge's idle timeout from closing the socket. **opt-in.**
- `outage` — every page loses the server for twelve seconds mid-match while the
  first guest holds a movement key; the clients retry across the outage,
  reattach to their seats, resend the held input, and resume in step. Default.

## Steps

- `lobbyEdits` — a bot seat, a rename, a team move, a colour, an option, a ready
  toggle, a force-start with no one ready; the sims hold the board's tanks and
  run in step.
- `twoLocalTanks` — a guest grows to two local tanks and drives both.
- `fullMatch` — a full match: every tick advances, the periodic hashes agree.
- `cheat` — the host runs `Map › Clear all dirt`; everyone sees the change and
  a non-host palette omits it.
- `pauseResume` — every sim freezes while paused and advances again after.
- `hostStop` — the host stops the match; everyone lands back in the lobby.
- `hostLiveOptions` — the host steps out, changes view and simulation options
  and the bot roster, then rejoins while the canvas keeps drawing.
- `stepOutRejoin` — a player steps out of the match and rejoins from a snapshot.
- `resync` — a joiner's terrain is cleared behind the room's back and the next
  snapshot heals it.
- `reconnectServer` — the server socket drops; the client reconnects to the same
  seat and the match runs on (server carrier).
- `reconnectSignal` — the signalling socket drops, on the host and a joiner; the
  established edges carry on (peer carrier).
- `reconnectEdge` — a peer edge drops; the host and the other joiners carry on
  (peer carrier). Terminal: the dropped joiner is not brought back.
- `discoveryList` — a device with no code finds the room, joins, leaves,
  rejoins from the list; the room releases the seat each time.
- `discoveryLinkQr` — every drawn QR code decodes to the link the panel prints,
  names the room, and opening it lands in the room.
- `hostReload` — reloading the host page keeps the room and the host's seat;
  the match runs on in step with the other devices (server carrier).
- `panel` — the connection panel marks exactly the expected path in use, it
  claims the game, and the ICE pair matches it.
