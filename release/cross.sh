#!/usr/bin/env bash
set -euo pipefail

target="${1:-}"
[[ -n "$target" ]] || {
  echo "usage: $0 <rust-target-triple>" >&2
  echo "example: $0 x86_64-pc-windows-gnu" >&2
  exit 2
}

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

command -v cargo-zigbuild >/dev/null || {
  echo "cargo-zigbuild is missing; install it with: cargo install cargo-zigbuild" >&2
  exit 1
}
command -v zig >/dev/null || {
  echo "zig is missing; install it with: mise use -g zig" >&2
  exit 1
}
case "$target" in
  *-apple-darwin)
    [[ -n "${MACOSX_SDK:-}${SDKROOT:-}" ]] || {
      echo "set MACOSX_SDK or SDKROOT to a macOS SDK before cross-building Darwin targets" >&2
      exit 1
    }
    ;;
esac
rustup target add "$target"

./release/package.sh play-binary --target "$target"
./release/package.sh proboj-binary --target "$target"
./release/package.sh checksums
echo "cross build for $target finished; see release/dist/"
