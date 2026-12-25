#!/usr/bin/env bash
# Runs the view-counter controls through the command line. Expected: fixtures/controls/view-counter/expected.md
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 1
echo "commit $(git rev-parse --short HEAD), $(date -Is)"
for name in undeclared acknowledged invariants; do
  echo "== $name"
  target/debug/skew check "fixtures/controls/view-counter/$name.yaml" --order systematic --max-schedules 1 --no-attribution 2>&1 | grep -v '^time [a-z]*:'
  echo "exit code ${PIPESTATUS[0]}"
done
