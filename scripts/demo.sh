#!/usr/bin/env bash
# Shows one rolling deployment going wrong, and the corrected deployment going right, in the same order of steps. Takes a few minutes.
# Usage: scripts/demo.sh
# Exit code 0 only if Skew reports a divergence for the first and none for the second.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1
skew=${SKEW:-target/release/skew}
[ -x "$skew" ] || { echo "build Skew first: cargo build --release" >&2; exit 1; }
order='!expand !start_v2 change-note@v2 !backfill !stop_v1 read-order@v2 change-item@v2'

run() { # variant, expected exit code
  "$skew" check "fixtures/dev/planted/late-backfill.$1.yaml" --schedule "$order" --no-attribution
  local code=$?
  [ "$code" = "$2" ] || { echo; echo "DEMO FAILED: exit code $code instead of $2 for the $1 rollout" >&2; exit 1; }
}

cat <<'TEXT'
An order has a note. The rollout moves notes from the column `note` to the column `comment`:
start the new version, copy the old notes ("backfill"), stop the old version.
A customer changes their note after the new version starts and before the backfill runs.

1. The faulty backfill copies every old note, also over the new one.

TEXT
run faulty 1
printf '\nThe customer wrote "call before" and got their old note back. That is the divergence above (exit code 1).\n\n'
printf '2. The corrected backfill copies a note only where the new column is still empty.\n\n'
run corrected 0
printf '\nSame order of steps, no divergence (exit code 0).\n'
