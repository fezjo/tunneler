# Networking

How multiplayer connects, and where it stands.

## The model

The **simulation state is replicated on every client**. The server — or a host
peer — only produces the **stream of inputs**; each client replays them and
reconstructs the world. Nobody ships the world each tick; snapshots are only for
joining late or healing a diverge. So "transport" means **the path the input
stream takes**, and the only role that lives in one place is **ordering those
inputs**.

**Discovery and transport are orthogonal.** How a player found the game (a URL,
a LAN scan, a shared page, a Cloudflare link) is a hint about where to look; it
does not decide how the game is played.

## Discovery

A client finds a server/game by, in order of preference:

- a `?server=` parameter (a join link that names a server the page does not
  serve, such as a tunnel reached through a public page),
- the page's own origin, when it serves a Tunneler server,
- a localhost server when the page is statically hosted (probed at startup),
- a **LAN scan** — the lobby probes the local `/24:1989` (best effort) and lists
  rooms a machine on the same public network published for its local server
  (`POST /lan/rooms`; the page's server keys both the publisher and the scanner
  by the address each arrived from, an IPv6 address by its /64),
- a **server address added by hand** in the online screen (the fallback when the
  page cannot scan, such as an HTTPS page reaching an HTTP LAN server),
- the **room list** on any reachable server, including peer rooms registered
  with `POST /rooms/peer` and removed with `DELETE /rooms/peer` when their host
  leaves (they also expire unless refreshed).

Two players reach each other only if: the host's address is reachable, they are
on the same LAN, or they share a server (which may be far — it is only a
**rendezvous**, so it costs join time, not match latency).

A room link opens the server that hosts the room: the page itself when it serves
the room, else that server's own page — its LAN address for a server on this
machine. A peer room's link opens the page when other devices can reach it, else
the tunnel that serves both the client and the signalling. `COPY LINK` and the QR
codes show that link. The address bar keeps the room (`?room=`) and its carrier
(`?direct=1`) and adds `?server=` only when the tab's page is not the room's
server, so reopening a server room rejoins it and reloading the tab that hosts
a direct room opens a fresh host room there. Leaving a room clears the room and
carrier parameters; `?server=` stays. The host's tab remembers its direct room
separately; the URL itself is a join link for others.

## Carriers (who carries the match)

- **Server** (`web/src/net/net.ts`) — the authoritative server orders inputs and
  broadcasts them; clients replay. Used for server-hosted rooms.
- **Star peer** (`web/src/net/p2p.ts`) — the host's browser runs the room
  (`RoomHost`) and fans messages to one WebRTC edge per joiner. Selected by a
  `?direct=1` link. One orderer: the host.

A link's `?direct=1` seeds the host's first choice.

A room offers goodboy seats only when the program running it was built with the
`ai` feature: the server says so in `Welcome.ai`, and a star-peer host's own
wasm build reports it through `has_ai()`.

**Room moves.** While no match runs, the host can move the lobby to the other
carrier from the lobby's room control; a star-peer room cannot take external
bots. The host's client opens a new room on the other carrier and gives it the
lobby's options, team count and bots with the ordinary host commands. Only then
does it send the old room one `RoomMoved` message with the new room's code and
carrier; the old room passes it to every connected client and keeps no other
state. The host leaves the old room ten seconds later, so a browser-hosted room
lives long enough to pass the message on. Each client opens the new room the way a room link does, then sends its
names, local tank count, tank teams and colours, and ready flag. A ready host
readies again only once as many players are back as the old lobby had, so the
first arrivals cannot start the match alone. If the new room cannot be opened,
nothing is sent and everyone stays. A client that misses the message stays in
the old room.

**Predict local tank** is an ADVANCED room option, on by default and set by the
host for every client. Without it a tank answers its player only after the round
trip to the room. With it, each client also runs a copy of the match a few ticks
ahead of the confirmed one and draws that copy, so the local tank answers at
once. The lead is about the measured round trip: at least two ticks and at most
sixty. The confirmed sim still steps, hashes, compares and plays sound, and it
is drawn instead while the match is paused or a round screen is up.

Only the local tank is predicted. Each frame the copy is rebuilt from the
confirmed state and stepped ahead with the local input applied. Other tanks
stand still in it and are drawn from the confirmed stream. Bullets, mines and
fragments are stepped ahead like everything else, so a local shot or dig shows
up at once, and an input that reaches the room late keeps its place in the copy.
A clock keeps the lead steady: it follows real time, so a stall does not freeze
the local tank, and it never goes back. A copy that gets far behind is reset.

The client setting is **follow the room**, **on**, or **off**. The lobby's
`predict local tank` toggle and the command menu's `Net > Prediction > Room` set
the room option. The host of a star-peer room runs the authoritative room
itself, so it does not predict its own inputs.

**Interpolate remote tanks** is its own room option. Interpolation draws other
players' tanks between buffered confirmed ticks, a fixed two ticks behind, while
the local tank, camera, map, HUD, bullets and mines stay current. A burst of
late ticks is caught up quickly and a bigger gap resets the buffer. A pane that
follows a remote tank keeps that tank on its confirmed tile as the camera
anchor, so the view does not drift. Interpolation also applies to spectators and
to the host of a star-peer room, works on both carriers, and does nothing in
local play, where every tank is local.

Map paint and clear-dirt edits carry the authoritative tick. The confirmed sim
applies the edit when it reaches that tick, and the predicted copy takes the
changed cells in its next rebuild. A full snapshot is still what heals a client
that has fallen too far behind.

The confirmed sim steps only the tick after its own. A repeated or older tick is
dropped. A gap means a tick was lost: the client stops stepping, asks for one
resync and ignores ticks until a snapshot arrives; while it waits, any snapshot
is adopted, so a lost resync heals at the next routine one. With prediction on, a
routine snapshot is adopted only once the confirmed stream has fallen well
behind the prediction lead, so the normal one-way delay does not reset the copy. A star host that
reopens a joiner's dropped edge sends that joiner a snapshot.

Hit checks use lag compensation. The server keeps 16 ticks of tank poses. A
shot checks its targets at the pose the shooter saw, which is the shooter's
reported one-way latency tail plus the interpolation delay it reports: two ticks
while it interpolates, zero when it does not. The result is capped at those 16
ticks. The per-slot rewind rides with each tick broadcast, so every client
replays the same hits and the hashes stay equal. A snapshot carries the pose
history, so a client that adopts one keeps resolving hits the way the room does.

`View → Player latency` labels each pane with the player's round trip, then a
second line with `J` jitter in milliseconds, `I` interpolation delay in ticks,
and `L` hit rewind in ticks. The host of a server room sees every slot. The
host's own slot uses its local measurement.

## Paths between two players

- **direct peer** — a WebRTC link (`host` candidate = same network/LAN;
  `srflx`/`prflx` = across the internet),
- **server relay** — the authoritative server (a WebRTC link is measured beside
  it even in a server room, to show what a direct link would cost),
- **Cloudflare tunnel** — a way to reach a server without a public address; a
  property of the server path, not a separate path.

## Signalling

`/signal` on the tunneler server is a relay between peers in a room. It is
unauthenticated: any client that opens it with a room code joins that room's
relay, is told its own id and the ids already connected, and the others are told
it arrived. A frame with a `to` id is delivered only to that peer with the
sender's id attached, so N peers can each hold a distinct handshake. A frame
without `to` is broadcast to every other peer in the room. The relay accepts any
room code and creates the room on the first connection; it does not check that
the sender holds a seat in a match.

## The lobby connection panel

A collapsible panel with one tab per other player. Each tab lists the **paths**
to that player — the probe's direct attempt —
plus the server relay, with:

- **p50 / p95** round-trip time over the last minute; the server path also
  reports **p99**, measured by ping/pong on the game socket (steady, not
  flickering),
- the **winning pair** and **every candidate each side offered** (address, port,
  type, protocol),
- the **ICE / gathering / connection state**,
- a **tooltip** explaining the path and naming each hop,
- which path is **in use** (the edge that carries the match, in a peer room; the
  server relay in a server room).

Rows are updated in place so a hovered tooltip is not destroyed on the next tick.

## Measuring a link

`?measure=1` turns on a measurement overlay in the client (`?measure=0` keeps it
off); the `View › Measurement overlay` cheat toggles it during a match. It draws the last minute
of latency as p50, p95 and the latest sample, marks spikes, and under it shows
each half second's longest frame gap. It also keeps:

- **rtt** — p50 / p95 / p99 and the latest sample of the game socket's
  ping/pong, how many spikes it saw, and, on the server carrier, a NO PING
  warning when the newest sample is over two seconds old (a peer room has no
  server ping to age),
- **input** — key press to the frame that shows the move, over the last ten
  seconds,
- **tick** — ticks the simulation missed in a frame (negative means it ran
  ahead; a frame's positive lag is capped at 50 ticks), over the last ten
  seconds, and how many frames missed more than 2 and more than 5. It follows
  the sim speed, so a 4× match is not mistaken for lag,
- **frames** — frame interval, fps, and how many frames took over 25, 50 and
  100 ms, over the last ten seconds.

Pong replies bypass the tick queue, so **rtt** measures the path itself; **input**
is the number that also contains the server tick and the render frame.

`?log=1` opens the event log (`?log=0` keeps it off); the `View › Event log`
cheat toggles it during a match. It keeps the last 40 special events with
timestamps: snapshots received, skipped and applied with their inflate and
restore times; tick gaps and batches; slow frames split into work, sim and draw
time; long tasks over 50 ms; high pong round trips with their queue delay; input
queue delays; and connection changes.

`e2e/README.md` describes the scripts that measure and shape a link.

## Known limits

- A browser cannot enumerate the LAN; Chrome hides the local address behind mDNS;
  an `https://` page cannot reach `http://` LAN servers. A published local room
  is still found through the page's server, and opening it navigates the tab to
  the local page. The publisher must learn its own LAN address from the local
  server's `/addresses`, and the page's server must see the client address: a
  loopback reverse proxy supplies `X-Forwarded-For`, and the server trusts its
  last entry. Every client that shares the public address sees the published LAN
  addresses.
- Starting or stopping the tunnel needs a loopback peer with no forwarding
  headers (`X-Forwarded-For`, `Forwarded`, `X-Real-IP`, `CF-Connecting-IP`), so
  a request through a reverse proxy or the tunnel itself is refused.
- Per-joiner transport is not possible without switching the carrier — the
  data's path follows the orderer (the server or the star host).
- WebRTC host candidates work in headless Chromium, so a peer room is testable on
  one machine (`e2e/`), and the tunnel path is exercised with a real
  Cloudflare edge. `srflx`/`prflx` between machines on different
  networks still needs separate hosts.
- A browser-hosted peer room does not survive a host reload: the authoritative
  room lives in that browser. On the server carrier a reloading host reattaches
  to the same seat and the match carries on.
- A browser host in a background tab is throttled by the browser, so a match it
  runs slows down until the tab is visible again. The host's clock does not
  replay the lost time.
- A dropped socket retries with backoff for 60 seconds and restores its seat
  if it gets back; a seat dropped in the lobby (or held across the match end)
  is kept for 60 seconds, then released. `/ws` and `/signal` ping every 20 seconds, each client's queue holds
  1024 messages before a client that stops draining is disconnected, and an empty
  room lives 90 seconds.
- The sixteen-tank ceiling is not exercised with more than four tanks.
