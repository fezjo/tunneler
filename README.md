# Tunneler

A remake of Tunneler, the 1989–1992 DOS game by Geoffrey Silverton. Two tanks
dig through the ground, hunt each other, and fight from their home bases while
managing energy and shield. It runs in the browser: local splitscreen for up to
sixteen tanks, online rooms, and AI tanks.

![Two tanks fighting in splitscreen](docs/screenshot.png)

## Run it

You need Rust, Node, `wasm-pack` and `protoc`. [mise](https://mise.jdx.dev)
installs the right versions:

```sh
mise install
mise run dev
```

`mise run dev` installs the web dependencies, starts the game server and the web
client, and prints the address to open.

## Play with others

Build the client, then start the server on the machine that hosts:

```sh
cd web && npm run build && cd ..
cargo run --release -p tunneler-net
```

The server listens on port 1989 and serves the game. Others open
`http://<host address>:1989`. In the lobby, ONLINE creates a room and prints a
link to share. If the host has no public address, CREATE LINK opens a Cloudflare
tunnel (needs `cloudflared`). DIRECT plays peer to peer, with no server running
the match.

## Controls

| Player | Move | Fire |
|--------|------|------|
| 1 (blue) | `W A S D` | `Shift` |
| 2 (green) | arrow keys | `Enter` |

More players and all keys can be changed in SETTINGS. Touch screens get an
on-screen joystick and fire button. `Escape` pauses.

## Bots

You can write a bot in Python or C++ and play it against others. The starter kit
is in `proboj/`, the protocol is in `docs/PROBOJ.md`, and `tunneler-scrim` runs
batches of matches on your machine:

```sh
cargo build --release -p tunneler-agent
target/release/tunneler-scrim --help
```

## Development

```sh
mise run check    # linters and all tests
mise tasks        # everything else
```

| Folder | What is in it |
|---|---|
| `crates/` | the game: simulation, server, lobby, bot runners, wasm bindings |
| `web/` | the browser client |
| `route/` | the route planner the AI uses |
| `proboj/` | the bot starter kit |
| `e2e/` | browser tests |
| `docs/` | design, networking and rules; `docs/dos/` is what was learned from the original game |

The original game is the reference for how everything behaves.

## License

AGPL-3.0-or-later. See `LICENSE`.
