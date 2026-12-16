#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)"
build="$root/release/build"
dist="$root/release/dist"
products="$root/release/products"

usage() {
  cat >&2 <<EOF
usage: $0 <command> [options]

commands:
  web <play|proboj>  build the product's web client into release/build/web-<product>
  play-binary        package tunneler-net and the play client
  proboj-binary      package the Proboj server, tools, starter kit and docs
  checksums          write SHA256SUMS and latest.json
  site               stage the archives in release/site

options:
  --target TRIPLE    Rust target triple (default: host)
  --web-dist DIR     reuse a client built by the web command
EOF
  exit 2
}

platform() {
  if [[ -n "$target" ]]; then
    case "$target" in
      x86_64-unknown-linux-gnu) echo linux-x86_64 ;;
      aarch64-unknown-linux-gnu) echo linux-aarch64 ;;
      x86_64-pc-windows-gnu | x86_64-pc-windows-msvc) echo windows-x86_64 ;;
      aarch64-pc-windows-msvc) echo windows-aarch64 ;;
      x86_64-apple-darwin) echo macos-x86_64 ;;
      aarch64-apple-darwin) echo macos-aarch64 ;;
      *) echo "${target//-/_}" ;;
    esac
    return
  fi
  local arch
  arch="$(uname -m)"
  [[ "$arch" == arm64 ]] && arch=aarch64
  case "$(uname -s)" in
    Linux) echo "linux-$arch" ;;
    Darwin) echo "macos-$arch" ;;
    MINGW* | MSYS* | CYGWIN*) echo "windows-$arch" ;;
    *) echo "$(uname -s | tr '[:upper:]' '[:lower:]')-$arch" ;;
  esac
}

cargo_build() {
  local cargo=(cargo build)
  if [[ -n "$target" ]]; then
    [[ "$target" == "$(rustc -vV | sed -n 's/^host: //p')" ]] || cargo=(cargo zigbuild)
    cargo+=(--target "$target")
  fi
  (cd "$root" && "${cargo[@]}" --release "$@")
}

binary() {
  local dir="$root/target${target:+/$target}/release"
  if [[ -f "$dir/$1.exe" ]]; then echo "$dir/$1.exe"; else echo "$dir/$1"; fi
}

web() {
  local product="$1"
  local wasm_args=() proboj_ui=0
  case "$product" in
    play) ;;
    proboj) wasm_args=(-- --no-default-features) proboj_ui=1 ;;
    *) usage ;;
  esac
  local stage="$build/web-src-$product"
  rm -rf "$stage"
  mkdir -p "$stage/crates/tunneler-proto" "$stage/docs"
  cp "$root/Cargo.toml" "$stage/"
  cp -a "$root/crates/tunneler-proto/proto" "$stage/crates/tunneler-proto/"
  cp -a "$root/docs/rules" "$stage/docs/"
  python3 "$root/release/filter_docs.py" "$product" "$stage"/docs/rules/*.md
  tar -C "$root" --exclude=web/node_modules --exclude=web/dist --exclude=web/src/wasm/pkg \
    -cf - web | tar -C "$stage" -xf -
  wasm-pack build "$root/crates/tunneler-wasm" --target web \
    --out-dir "$stage/web/src/wasm/pkg" --out-name tunneler_wasm "${wasm_args[@]}"
  (cd "$stage/web" && npm ci --no-audit --no-fund &&
    VITE_PROBOJ_UI="$proboj_ui" TUNNELER_UPDATE_URL="${TUNNELER_UPDATE_URL:-}" npm run build)
  rm -rf "$build/web-$product"
  mv "$stage/web/dist" "$build/web-$product"
}

client() {
  if [[ -z "$web_dist" ]]; then
    web "$1"
    web_dist="$build/web-$1"
  fi
}

copy_product() {
  local dir="$products/$1"
  local dest="$2"
  cp "$dir/README.md" "$dir/NOTICE" "$dir/.gitignore" "$root/LICENSE" "$dest/"
  if [[ "$(platform)" == linux* ]]; then cp "$dir/tunneler.service" "$dest/"; fi
}

pack() {
  tar -C "$build" -czf "$dist/$1.tar.gz" "$1"
}

play_binary() {
  cargo_build -p tunneler-net
  client play
  local name="tunneler-play-$version-$(platform)"
  local dest="$build/$name"
  rm -rf "$dest"
  mkdir -p "$dest/web/dist" "$dest/recordings"
  cp "$(binary tunneler-net)" "$dest/"
  cp -a "$web_dist/." "$dest/web/dist/"
  copy_product play "$dest"
  pack "$name"
}

proboj_binary() {
  : "${TUNNELER_UPDATE_URL:?set TUNNELER_UPDATE_URL to the latest.json URL}"
  cargo_build --no-default-features -p tunneler-net -p tunneler-agent
  client proboj
  local name="tunneler-proboj-$version-$(platform)"
  local dest="$build/$name"
  rm -rf "$dest"
  mkdir -p "$dest/web/dist" "$dest/proboj/bots" "$dest/proboj/matches" "$dest/docs" \
    "$dest/route/dist" "$dest/route/spec" "$dest/route/capi"
  cp "$(binary tunneler-net)" "$(binary tunneler-proboj)" "$(binary tunneler-scrim)" "$dest/"
  cp -a "$web_dist/." "$dest/web/dist/"
  cp -a "$root/proboj/bots/pynimal.py" "$root/proboj/bots/cinimal.cpp" "$root/proboj/bots/lib" \
    "$dest/proboj/bots/"
  find "$dest/proboj/bots" -name __pycache__ -prune -exec rm -rf {} +
  cp "$products/proboj/bots-README.md" "$dest/proboj/bots/README.md"
  cp "$root/proboj/package_bot.py" "$dest/proboj/"
  cp -a "$root/docs/rules" "$root/docs/PROBOJ.md" "$root/docs/OBSERVER.md" "$dest/docs/"
  cp "$products/proboj/route-README.md" "$dest/route/README.md"
  cp "$root/route/spec/README.md" "$dest/route/spec/README.md"
  python3 "$root/release/filter_docs.py" proboj "$dest"/docs/rules/*.md "$dest/docs/PROBOJ.md" \
    "$dest/docs/OBSERVER.md" "$dest/route/spec/README.md"
  cp "$products/proboj/config.example.json" "$products/proboj/games.example.json" "$dest/"
  if [[ -z "$target" ]]; then
    (cd "$root" && uv run --with maturin maturin build --release \
      --manifest-path route/python/Cargo.toml --out "$dest/route/dist")
    python3 -c '
import sys, zipfile
with zipfile.ZipFile(sys.argv[1]) as archive:
    archive.extractall(sys.argv[2], [n for n in archive.namelist() if n.startswith("tunneler_route/")])
' "$dest"/route/dist/tunneler_route-*.whl "$dest/route/python"
    compgen -G "$dest/route/python/tunneler_route/*.so" > /dev/null ||
      compgen -G "$dest/route/python/tunneler_route/*.pyd" > /dev/null || {
      echo "wheel did not unpack a route extension" >&2
      exit 1
    }
    (cd "$root/route" && cargo build --release -p tunneler-route-capi)
    find "$root/route/target/release" -maxdepth 1 \( -name 'libtunneler_route_capi.so' \
      -o -name 'libtunneler_route_capi.dylib' -o -name 'tunneler_route_capi.dll' \) \
      -exec cp {} "$dest/route/capi/" \;
  else
    echo "Cross build: build the wheel with maturin on the target platform." \
      > "$dest/route/dist/README.txt"
    echo "Cross build: build tunneler-route-capi on the target platform." \
      > "$dest/route/capi/README.txt"
  fi
  copy_product proboj "$dest"
  echo "$version" > "$dest/VERSION"
  sed "s#@UPDATE_URL@#$TUNNELER_UPDATE_URL#" "$products/proboj/update.py" > "$dest/update.py"
  chmod +x "$dest/update.py"
  python3 "$root/release/check_words.py" "$dest" "$root/release/proboj-banned.txt"
  pack "$name"
}

checksums() {
  (
    cd "$dist"
    if command -v sha256sum >/dev/null; then
      sha256sum ./*.tar.gz > SHA256SUMS
    else
      shasum -a 256 ./*.tar.gz > SHA256SUMS
    fi
    python3 -c '
import json, re, sys
sums = dict(line.split()[::-1] for line in open("SHA256SUMS"))
json.dump({"version": sys.argv[1], "sha256": {k.removeprefix("./"): v for k, v in sums.items() if re.fullmatch(r"\./tunneler-proboj-[\d.]+-(linux|macos|windows)-.*", k)}}, open("latest.json", "w"))
' "$version"
  )
}

site() {
  local dest="$root/release/site"
  rm -rf "$dest"
  mkdir -p "$dest"
  cp "$dist"/*.tar.gz "$dist/latest.json" "$dist/SHA256SUMS" "$dest/"
}

command="${1:-}"
[[ -n "$command" ]] || usage
shift
product=""
if [[ "$command" == web ]]; then
  product="${1:-}"
  shift || true
fi
target=""
web_dist=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --target) target="$2"; shift 2 ;;
    --web-dist) web_dist="$2"; shift 2 ;;
    *) usage ;;
  esac
done

mkdir -p "$build" "$dist"
case "$command" in
  web) web "$product" ;;
  play-binary) play_binary ;;
  proboj-binary) proboj_binary ;;
  checksums) checksums ;;
  site) site ;;
  *) usage ;;
esac
