# Release tooling

Two binary packages are built from the working tree:

| product | contents |
| --- | --- |
| `tunneler-play-<version>-<platform>` | `tunneler-net` and the web client, with the goodboy AI; license, notice, README |
| `tunneler-proboj-<version>-<platform>` | `tunneler-net` and the web client without the goodboy AI, `tunneler-proboj`, `tunneler-scrim`, starter kit, route wheel and C library, docs, `update.py` |

The source is the public repository.

Output goes to `release/build/` (directories and web clients), `release/dist/`
(`.tar.gz`, `SHA256SUMS`, `latest.json`) and `release/site/` (the files an update
site serves). `TUNNELER_UPDATE_URL` is the public URL of that `latest.json`; the
Proboj package needs it for `update.py`.

## Commands

```sh
./release/package.sh play-binary
./release/package.sh proboj-binary
./release/package.sh checksums
./release/package.sh site
./release/package.sh web play
./release/package.sh web proboj
```

`web <product>` builds only the client, into `release/build/web-<product>`.
Pass `--web-dist DIR` to a binary command to reuse it; without it the binary
command builds its own client. `--target TRIPLE` cross-builds the Rust binaries.

## Editions

The goodboy AI is the `tunneler-goodboy` crate. `tunneler-net`, `tunneler-wasm`
and `tunneler-agent` include it through their `ai` feature, on by default. The
Proboj package builds them with `--no-default-features`: its server seats no AI
(`Welcome.ai` is false), its client's `has_ai()` is false, scrim lists no
`goodboy` entrant, and `tunneler-proboj-goodboy` is not built.

## Docs

Docs have three outputs: `internal`, `play` and `proboj`. A marker selects a
subset, e.g. `<!-- doc:play,proboj -->` or `<!-- doc:internal,play -->`.
Unmarked text is in all three. `release/filter_docs.py` produces one output: the
web client's rules page per product, and the Proboj package's `docs/` and
`route/spec/README.md`.

The Proboj package is scanned against `release/proboj-banned.txt`. Add a word
there when it must never ship.

## Cross builds

The local path uses `cargo-zigbuild`:

```sh
./release/cross.sh x86_64-pc-windows-gnu
./release/cross.sh aarch64-apple-darwin   # needs MACOSX_SDK/SDKROOT
```

Darwin also needs a macOS SDK. The local Windows path is tested with zig 0.17.1
and cargo-zigbuild 0.24.1 for `x86_64-pc-windows-gnu`. The GitHub Actions
workflow builds Windows and macOS on native runners instead.

## GitHub Actions

`.github/workflows/release.yml` is manual. It builds the two web clients once
and one binary package per product and platform in parallel. With `publish`
enabled it attaches the archives to a draft GitHub Release.
