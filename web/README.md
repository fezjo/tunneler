# Web client

Vite + TypeScript + Canvas2D front-end. The simulation comes from
`../crates/tunneler-wasm`, built with `wasm-pack`.

## Run

```sh
cd web
npm ci
npm run dev
```

`npm run dev` starts `tunneler-net`, rebuilds the wasm on Rust changes, runs a
watching Vite build and serves the client. It needs `wasm-pack` on `PATH`.

From the repository root, `mise run dev` is the same command.

Other commands:

| command | purpose |
| --- | --- |
| `npm run build` | regenerate protobuf TypeScript, type-check, build `dist/` |
| `npm test` | run `test/` with `node --test` |
| `npm run preview` | serve an existing `dist/` build |

`npm run build`, `npm test` and `npm run dev` generate `src/proto/` from the
`.proto` file, so they need `protoc` and `node_modules`.

Useful client query parameters: `?seed=7` reproduces a match, `?touch=1` forces
touch controls, `?face=N` selects a face-to-face layout, `?orientation=0|1|2`
forces auto, portrait or landscape, `?integer_scale=1` forces integer scaling, `?predict=follow|on|off` overrides
prediction, and `?debug=1` shows the debug overlay.
`?open=options|replays|classic|play|rules` opens that menu at boot. A link
may carry `?room=CODE`, `?spectate=1`, `?direct=1` or
`?server=host[:port]`; `?overview=1` shows a recording's overview.
`?measure`, `?log` and `?profile` turn on the profiling aids (`0` disables); the
rules page takes `?lang=sk|en`.

## Layout

- `scripts/dev.mjs` — the `npm run dev` supervisor.
- `fonts/` — the bundled UI fonts and `fonts.css`.
- `src/` — client source, including `render/`, `net/`, `replay/` and `ui/`.
- `test/` — Node unit tests.
