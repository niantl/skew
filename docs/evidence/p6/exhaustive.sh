#!/usr/bin/env bash
# Checks every schedule of the faulty and the corrected address rollout, one after the other.
# A finished part is kept, so after a power cut running this again does only the rest.
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 1
cargo build --offline || exit 1
for name in faulty corrected; do
  out=docs/evidence/p6/$name
  grep -qs '^exit code' "$out.txt" && continue
  { echo "commit $(git rev-parse --short HEAD), $(date -Is)"
    target/debug/skew check "fixtures/dev/address/$name.yaml" --require-complete
    echo "exit code $?"; } >"$out.txt" 2>&1
  report=$(sed -n 's/^full report: //p' "$out.txt")
  [ -z "$report" ] || cp "$report" "$out.json"
  sync
done
echo "left: $(docker ps -aq --filter label=dev.skew.owner=skew | wc -l)"
