#!/usr/bin/env bash
# P1 acceptance: starts an app on a cloned database and stops it with Ctrl+C, many times in a row.
# Compares every container, network, volume and image on the computer before and after.
# Usage: sessions-in-a-row.sh <skew program> [count]. Writes its evidence next to itself.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
skew=$(realpath "$1")
count=${2:-20}
# Not in /tmp: a restart empties that, and the journals with it.
work=$root/.skew/sessions-in-a-row
mkdir -p "$work"

listing() {
  docker ps -a --format 'container {{.Names}}'
  docker network ls --format 'network {{.Name}}'
  docker volume ls --format 'volume {{.Name}}'
  docker image ls --format 'image {{.Repository}}:{{.Tag}}'
}

cd "$work"
listing | sort >"$here/resources-before.txt"
{
  echo "commit $(git -C "$root" rev-parse --short HEAD), $(date -Is), $count sessions"
  failed=0
  for n in $(seq "$count"); do
    started=$SECONDS
    "$skew" up "$root/fixtures/apps/stable/scenario.yaml" >out 2>err &
    pid=$!
    until grep -q '^ready at' out || ! kill -0 "$pid" 2>/dev/null; do sleep 0.2; done
    ready=$((SECONDS - started))
    url=$(sed -n 's/^ready at \([^ ]*\).*/\1/p' out)
    status=none
    [ -z "$url" ] || status=$(curl -s -o /dev/null -w '%{http_code}' --noproxy '*' "$url/health" || true)
    kill -INT "$pid" 2>/dev/null || true
    code=0
    wait "$pid" || code=$?
    id=$(sed -n 's/^run //p' out)
    left=$(docker ps -aq --filter "label=dev.skew.run=$id" | wc -l)
    echo "session $n run ${id:-none}: /health $status, exit code $code, containers left $left, ready after $ready s, total $((SECONDS - started)) s"
    if [ "$status" != 200 ] || [ "$code" != 0 ] || [ "$left" != 0 ]; then failed=$((failed + 1)); cat err; fi
  done
  echo "failed sessions: $failed"
  "$skew" clean
} 2>&1 | tee "$here/sessions-in-a-row.txt"
listing | sort >"$here/resources-after.txt"
if diff "$here/resources-before.txt" "$here/resources-after.txt"; then
  echo "resources before and after are the same" | tee -a "$here/sessions-in-a-row.txt"
else
  echo "RESOURCES DIFFER" | tee -a "$here/sessions-in-a-row.txt"
fi
