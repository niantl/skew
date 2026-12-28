#!/usr/bin/env bash
# Repository checks. Usage: scripts/verify.sh [--no-docker]
# PASS = ran and succeeded. SKIP = did not run, so nothing was verified. FAIL = ran and failed, or could not run.
# Exit codes: 0 = no failures (skips are listed), 1 = at least one failure.
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1

docker=1
case ${1:-} in --no-docker) docker=0 ;; '') ;; *) echo "usage: $0 [--no-docker]" >&2; exit 2 ;; esac
passed=0 failed=0 skipped=0
logs=$(mktemp -d); trap 'rm -rf "$logs"' EXIT

skip() {
  echo "SKIP  $1: $2"; skipped=$((skipped + 1))
  [ -z "${GITHUB_ACTIONS:-}" ] || echo "::warning title=Skipped, not verified::$1: $2"
}
check() { # name command...
  local name=$1; shift
  if "$@" >"$logs/out" 2>&1; then echo "PASS  $name"; passed=$((passed + 1))
  else echo "FAIL  $name"; tail -n 50 "$logs/out" | sed 's/^/      /'; failed=$((failed + 1)); fi
}
run_tests() { # an ignored test counts as a failure
  cargo test "$@" 2>&1 | tee "$logs/tests" || return 1
  ! grep -E '^test result:.* [1-9][0-9]* ignored' "$logs/tests"
}
scoring() { python3 bench/analysis/test_score.py && python3 bench/test_rerun_sample.py && python3 bench/baselines/test_run.py; }
governance() {
  local f missing=0
  for f in CLAUDE.md README.md .gitignore .claude/settings.json .claude/skills/skew-{phase,fixture,evidence}/SKILL.md \
    .github/workflows/ci.yml docs/{SKEW_IMPLEMENTATION_PLAN,plan-corrections,progress,test-integrity,benchmark-method,limitations,defects}.md; do
    [ -s "$f" ] || { echo "missing or empty: $f"; missing=1; }
  done
  for f in 001 002 003 004 005 006 007 008 009 010 011 012 013; do
    compgen -G "docs/adr/$f-*.md" >/dev/null || { echo "missing: ADR $f"; missing=1; }
  done
  return "$missing"
}

fixture_names() { # rule 6 of CLAUDE.md: Skew must not know what it is tested with
  # apps/stable is Skew's own self-test.
  local dirs=(fixtures/{dev,controls,pilot}/*/ fixtures/apps/{customers,orders}/ fixtures/historical/) dir name found=0
  if grep -rnE 'fixtures/(dev|controls|historical|pilot|apps/(customers|orders))' src; then found=1; fi
  for dir in "${dirs[@]}"; do
    [ -d "$dir" ] || continue
    for name in "\"$(basename "$dir")\"" $(sed -n 's/^name: *//p' "$dir"*.yaml); do
      if grep -rnFw -- "$name" src; then echo "src/ names the fixture $name"; found=1; fi
    done
  done
  return "$found"
}

check "governance files" governance
check "no fixture name in src/" fixture_names
check "settings.json is valid JSON" python3 -m json.tool .claude/settings.json
check "shell scripts (shellcheck)" shellcheck -S warning scripts/*.sh bench/*.sh docs/evidence/*/*.sh
check "scoring scripts" scoring

if [ ! -f Cargo.toml ]; then
  for name in "cargo fmt" "cargo clippy" "cargo test" "docker tests"; do skip "$name" "no Rust package before P1"; done
else
  check "cargo fmt" cargo fmt --check
  check "cargo clippy" cargo clippy --all-targets --all-features -- -D warnings
  check "cargo test" run_tests
  if [ "$docker" = 1 ]; then check "docker tests" run_tests --features docker-tests -- --test-threads=1
  else skip "docker tests" "--no-docker"; fi
fi

echo
echo "$passed passed, $failed failed, $skipped skipped"
[ "$skipped" -eq 0 ] || echo "Skipped checks verified nothing."
[ "$failed" -eq 0 ]
