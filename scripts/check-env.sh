#!/usr/bin/env bash
# Read-only environment check for Skew. Installs and changes nothing.
# Exit codes: 0 = no required check failed, 1 = at least one required check failed.
# FAIL = mandatory prerequisite missing. WARN = recommended resource or optional tool.
# Each external command is limited to CHECK_TIMEOUT seconds (default 5). After a timeout it is tried once more,
# because the first start of a program that is not in the disk cache can take longer. The retry is reported.
set -uo pipefail

limit=${CHECK_TIMEOUT:-5}
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
failed=0 warned=0

row() { # status name detail
  printf '%-4s  %-22s  %s\n' "$1" "$2" "$3"
  case $1 in FAIL) failed=$((failed + 1)) ;; WARN) warned=$((warned + 1)) ;; esac
}

bounded() {
  local code
  timeout --kill-after=1 "$limit" "$@" 2>/dev/null </dev/null; code=$?
  if [ "$code" -ne 124 ] && [ "$code" -ne 137 ]; then return "$code"; fi
  echo "note: '$1' gave no answer within ${limit}s; trying once more" >&2
  timeout --kill-after=1 "$limit" "$@" 2>/dev/null </dev/null
}

tool() { # missing-status name command...
  local missing=$1 name=$2 out code
  shift 2
  if ! command -v "$1" >/dev/null; then row "$missing" "$name" "not found on PATH"; return; fi
  out=$(bounded "$@"); code=$?
  out=${out%%$'\n'*}
  if [ "$code" -eq 0 ] && [ -n "$out" ]; then row PASS "$name" "$out"
  elif [ "$code" -eq 124 ] || [ "$code" -eq 137 ]; then row "$missing" "$name" "no answer within ${limit}s, twice"
  else row "$missing" "$name" "command failed (exit $code)"; fi
}

at_least() { # name value minimum unit
  if [ "$2" -ge "$3" ]; then row PASS "$1" "$2 $4"; else row WARN "$1" "$2 $4; at least $3 $4 recommended"; fi
}

if grep -qi 'microsoft.*wsl2' /proc/sys/kernel/osrelease; then row PASS "WSL2" "$(uname -r)"
else row FAIL "WSL2" "not a WSL2 kernel: $(uname -r)"; fi

fs=$(stat -f -c %T "$root")
case "$root:$fs" in
  /mnt/*|*:v9fs|*:9p) row FAIL "Linux filesystem" "repository is on a Windows mount ($fs)" ;;
  *) row PASS "Linux filesystem" "$fs" ;;
esac

at_least "CPUs" "$(nproc)" 4 cores
at_least "Memory total" "$(awk '/^MemTotal/{print int($2/1024)}' /proc/meminfo)" 7900 MiB
at_least "Memory available" "$(awk '/^MemAvailable/{print int($2/1024)}' /proc/meminfo)" 2048 MiB
at_least "Disk free" "$(df -Pk "$root" | awk 'NR==2{print int($4/1048576)}')" 20 GiB
# The WSL disk is a sparse file, so the Windows drive holding it is the real limit.
[ -d /mnt/c ] && at_least "Disk free (Windows C:)" "$(bounded df -Pk /mnt/c | awk 'NR==2{print int($4/1048576)}')" 20 GiB

tool FAIL "git" git --version
tool FAIL "docker CLI" docker --version
tool FAIL "docker compose" docker compose version
tool WARN "docker context" docker context show

# Not "docker info": it also runs every CLI plugin and can hang while the daemon is healthy.
server=$(bounded docker version --format '{{.Server.Version}}|{{.Server.Platform.Name}}'); code=$?
IFS='|' read -r version os <<<"$server"
if [ "$code" -eq 124 ] || [ "$code" -eq 137 ]; then row FAIL "docker daemon" "no answer within ${limit}s, twice; is Docker Desktop running?"
elif [ "$code" -ne 0 ] || [ -z "$version" ]; then row FAIL "docker daemon" "unreachable; is Docker Desktop running?"
else row PASS "docker daemon" "$version ($os)"; fi

if [[ ${os:-} == "Docker Desktop"* ]]; then row PASS "Desktop WSL link" "this distribution reaches Docker Desktop"
else row WARN "Desktop WSL link" "not confirmed; the engine did not report Docker Desktop"; fi

tool FAIL "rustup" rustup --version
tool FAIL "rustc" rustc --version
tool FAIL "cargo" cargo --version
tool FAIL "rustfmt" rustfmt --version
tool FAIL "clippy" cargo-clippy --version
# rustc calls cc to link every binary, including build scripts.
tool FAIL "C linker (cc)" cc --version
tool FAIL "python3" python3 --version
tool WARN "node" node --version
tool FAIL "claude" claude --version

printf '\n%d required check(s) failed, %d warning(s)\n' "$failed" "$warned"
[ "$failed" -eq 0 ]
