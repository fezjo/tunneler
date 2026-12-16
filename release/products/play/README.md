# Tunneler

A remake of Tunneler (Geoffrey Silverton, DOS, 1989–1992): tanks dig tunnels
through destructible ground, hunt each other down, and battle from protected
home bases while managing energy and shield.

This package contains the game server and the browser client. The client is a
static build; the server serves it and runs online rooms.

## Run

```sh
./tunneler-net
```

Open `http://localhost:1989/`.

Defaults:

| setting | value |
| --- | --- |
| address | `0.0.0.0:1989` |
| web build | `web/dist` |
| recordings | `recordings` |

Environment variables:

- `TUNNELER_ADDR` — listen address.
- `TUNNELER_WEB` — directory holding the built client.
- `TUNNELER_RECORDINGS` — directory for `.tun` match recordings.
- `TUNNELER_PUBLIC` — public origin allowed to call the server.
- `TUNNELER_STUN` — WebRTC discovery.
- `TUNNELER_CONTENDERS` — directory of `.py`/`.cpp` bots that online rooms may
  seat.
- `TUNNELER_PROFILE` — enable the server's tick profiler.

## Online play

The lobby's ONLINE mode hosts a room or joins one by code or link. The server
runs the authoritative simulation. A room holds two to sixteen tanks, one per
team; a client may join with several local tanks for splitscreen.

Two players can also play with no server carrying the match: `DIRECT` swaps a
WebRTC handshake through the server's signalling socket, then the host's
browser runs the room. `/ice` serves the STUN server.

## LAN

Others open `http://<host address>:1989` and pick a room. Allow the ports:

```sh
sudo ufw allow 1989/tcp
sudo ufw allow 38983/udp   # optional LAN discovery
```

The lobby's `CREATE LINK` opens a Cloudflare quick tunnel when `cloudflared` is
installed.

## Replays

The server writes every match it hosts to `recordings/` as a `.tun` file, keeping
the newest 1000. Players never see them: to watch one, import it in the replay
viewer. The viewer also lists the games the browser itself took part in.

The same seed reproduces the same match. Add `?seed=7` to the page URL.

## Service

On Linux, `tunneler.service` is an example user unit. Adjust `WorkingDirectory`
and `ExecStart` for your install:

```sh
mkdir -p ~/.config/systemd/user
cp tunneler.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now tunneler.service
```

## License

AGPL-3.0-or-later. See `LICENSE` and `NOTICE`.
