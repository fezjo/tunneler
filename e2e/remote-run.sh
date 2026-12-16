#!/usr/bin/env bash
set -euo pipefail

usage='usage: remote-run.sh <ssh-host> <remote-script> <url> [room] [seconds]'
host=${1:?$usage}
remote=${2:?$usage}
url=${3:?$usage}
room=${4:-HMMM}
seconds=${5:-60}
remote_node=${REMOTE_NODE:-node}
remote_exec=${REMOTE_EXEC:-}
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
mkdir -p /tmp/tunneler
host_log=/tmp/tunneler/latency-host.log
join_log=/tmp/tunneler/latency-join.log

node "$here/remote-measure.mjs" --role host --room "$room" --seconds "$seconds" --url "$url" --user tunneler >"$host_log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT

extra=""
if [[ -n "$remote_exec" ]]; then extra="--executable '$remote_exec'"; fi
ssh "$host" "$remote_node '$remote' --role join --room '$room' --seconds '$seconds' --url '$url' --user tunneler $extra" | tee "$join_log"

wait "$pid"
trap - EXIT
grep '^REPORT' "$host_log" "$join_log"
