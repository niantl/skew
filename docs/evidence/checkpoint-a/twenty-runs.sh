#!/usr/bin/env bash
# Checkpoint A, item A7 and A8: complete `skew check` runs of the faulty and the corrected fixture.
# 20 of each, in two blocks and then alternating. Continues where it stopped, for example after a restart:
# a run counts only once its line is in results.txt. A run that was cut off is noted there and repeated.
# Usage: twenty-runs.sh <skew program>
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../../.." && pwd)
skew=$(realpath "$1")
work=$root/.skew/checkpoint-a
mkdir -p "$work" "$here/runs"
cd "$work"
touch "$here/results.txt"
schedule='!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1'

order=()
for _ in $(seq 10); do order+=(faulty); done
for _ in $(seq 10); do order+=(corrected); done
for _ in $(seq 10); do order+=(corrected faulty); done

for n in "${!order[@]}"; do
  case=${order[$n]}
  id=$(printf '%02d' $((n + 1)))
  grep -q "^$id " "$here/results.txt" && continue
  if [ -e "$here/runs/$id.started" ]; then
    echo "note: run $id was cut off and is repeated, $(date -Is)" >>"$here/results.txt"
    "$skew" clean --apply >>"$here/results.txt" 2>&1
  fi
  : >"$here/runs/$id.started"
  started=$SECONDS
  code=0
  "$skew" check "$root/fixtures/dev/address/$case.yaml" --schedule "$schedule" >"$here/runs/$id.txt" 2>&1 || code=$?
  signature=$(grep -A1 -E '^BEHAVIORAL_DIVERGENCE$' "$here/runs/$id.txt" | tail -n 1 | sed 's/^ *//' || true)
  echo "$id $case exit=$code seconds=$((SECONDS - started)) finding=${signature:-none}" >>"$here/results.txt"
  rm "$here/runs/$id.started"
  # This computer loses power without warning.
  sync
done
echo "all runs done"
