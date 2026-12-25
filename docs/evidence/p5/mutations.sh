#!/usr/bin/env bash
# Breaks the comparison in one place at a time, in a copy, and checks that a test notices.
# Usage: docs/evidence/p5/mutations.sh > docs/evidence/p5/mutations.txt
set -uo pipefail
cd "$(dirname "$0")/../../.." || exit 1
copy=$PWD/.skew/mutants
mkdir -p "$copy"
missed=0
try() { # file, old text, new text
  rm -rf "$copy/src"; cp -r src tests fixtures Cargo.toml Cargo.lock "$copy/"
  python3 - "$copy/$1" "$2" "$3" <<'PY' || { echo "NOT APPLIED  $1: $2"; missed=1; return; }
import sys
path, old, new = sys.argv[1:]
text = open(path).read()
if text.count(old) < 1: sys.exit(1)
open(path, "w").write(text.replace(old, new, 1))
PY
  if (cd "$copy" && cargo test --offline --lib) >"$copy/log" 2>&1; then echo "SURVIVED  $1: $2 -> $3"; missed=1
  elif grep -q '^test result: FAILED' "$copy/log"; then echo "caught by $(grep -c '\.\.\. FAILED' "$copy/log")  $1: $2 -> $3"
  else echo "NOT BUILT  $1: $2 -> $3"; missed=1; fi
}
try src/compare/judge.rs 'false => (Class::ExpectedDifference' 'false => (Class::VersionDifference'
try src/compare/judge.rs '} else if !from_other {' '} else if from_other {'
try src/compare/judge.rs 'Relation::V1 => from_v1' 'Relation::V1 => from_v2'
try src/compare/judge.rs 'if !touched(self.between, &d.path)' 'if touched(self.between, &d.path)'
try src/compare/judge.rs 'diverged |= diverges' 'diverged = false'
try src/compare/identity.rs 'space.left_of.insert(right.clone(), left.clone());' ''
try src/compare/identity.rs 'if *r == right => Ok(())' '=> { let _ = r; Ok(()) }'
try src/compare/rules.rs 'time.as_millisecond() + TOLERANCE_MS < earliest as i64' 'false && earliest > 0'
try src/compare/rules.rs 'same_type && decimal(a)' 'decimal(a)'
try src/compare/diff.rs 'return self.result.ambiguous.push(path.clone())' 'return'
try src/explore.rs 'if times == REPEATS' 'if times > 0'
try src/invariant.rs 'Class::Inconclusive' 'Class::ExpectedDifference'
[ "$missed" = 0 ] && echo "every change was caught"
exit "$missed"
