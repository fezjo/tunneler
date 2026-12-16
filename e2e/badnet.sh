#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
usage: badnet.sh --netem "ARGS" -- command [args...]

Runs the command in a private network namespace whose loopback carries netem.
The test server, its browser and their sockets then share one shaped link,
while the host network (and other agents' servers) stay untouched. No root.

      --netem ARGS   netem parameters for the root qdisc on lo
  -h, --help

netem:
  delay 100ms                      round trip 200ms
  delay 100ms 20ms distribution normal
                                   latency with jitter
  loss 2%                          random loss, or
  loss gemodel 5% 10% 70% 0.1%     bursty loss
  duplicate 1%  corrupt 0.1%
  delay 10ms reorder 25% 50%       reordering needs a delay
  rate 1mbit                       shared bandwidth cap on loopback
  delay 50ms rate 2mbit loss 1%    combine them

examples:
  ./badnet.sh --netem "delay 80ms 20ms distribution normal loss 1%" -- \
    node s1.test.mjs
  ./badnet.sh --netem "delay 150ms rate 1mbit" -- node ./run-all.mjs s2a.test.mjs
  ./badnet.sh --netem "delay 100ms loss 2%" -- bash
EOF
}

netem=
while [[ $# -gt 0 ]]; do
  case $1 in
    --netem)
      [[ $# -ge 2 ]] || { usage >&2; exit 2; }
      netem=$2
      shift 2
      ;;
    -h|--help) usage; exit 0 ;;
    --) shift; break ;;
    *) usage >&2; exit 2 ;;
  esac
done
[[ $netem =~ [^[:space:]] && $# -gt 0 ]] || { usage >&2; exit 2; }

# The initial user namespace maps every id; the one unshare -r makes maps one.
read -r _ _ ids < /proc/self/uid_map
if [[ $ids -eq 4294967295 ]]; then
  exec unshare -rn bash "$(readlink -f "${BASH_SOURCE[0]}")" \
    --netem "$netem" -- "$@"
fi

# The dummy interface makes Chrome consider itself online; the default route
# makes it gather ICE candidates and lets the server report a LAN address.
ip link set lo up
ip link add dummy0 type dummy
ip addr add 10.0.0.1/24 dev dummy0
ip link set dummy0 up
ip route add default dev dummy0
export E2E_BIND=${E2E_BIND:-0.0.0.0}
read -ra args <<<"$netem"
tc qdisc add dev lo root netem "${args[@]}"
exec "$@"
