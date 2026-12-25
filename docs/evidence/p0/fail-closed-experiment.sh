#!/usr/bin/env bash
# P0-T3 follow-up: is an isolation setup that did not take effect detected and refused?
# Usage: fail-closed-experiment.sh <journal file>. Creates labelled networks only, plus short-lived containers.
# require_isolated is the check P1 must build into Skew. It trusts what is in effect, not what was asked for.
set -uo pipefail
journal=${1:?journal file}; : >"$journal"
run=$(od -An -N4 -tx4 /dev/urandom | tr -d ' '); p="skew-$run"; failed=0
labels=(--label dev.skew.owner=skew --label "dev.skew.run=$run")
key=com.docker.network.bridge.gateway_mode_ipv4
d() { timeout 40 docker "$@"; }
log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" >>"$journal"; }
cleanup() {
  local n
  while read -r n; do
    [ "$(d network inspect -f '{{index .Labels "dev.skew.run"}}' "$n" 2>/dev/null)" = "$run" ] && d network rm "$n" >/dev/null && log "removed network $n"
  done < <(awk '$2=="intent"{print $4}' "$journal")
  echo "leftover networks: $(d network ls -q --filter "label=dev.skew.run=$run" | wc -l)"
  echo "unexpected results: $failed"; echo "finished=$(date -u +%FT%TZ)"
}
trap cleanup EXIT

bridge_address() { # network: prints the Docker VM's addresses on its bridge; fails if the bridge can't be inspected
  local id; id=$(d network inspect -f '{{.Id}}' "$1") || return 1
  d run --rm --pull never "${labels[@]}" --network host alpine:latest sh -c "ip link show br-${id:0:12} >/dev/null && ip -o addr show br-${id:0:12} | grep -v fe80 | awk '{print \$4}'"
}
require_isolated() { # network: exit 0 only if isolation is really in effect
  local got address
  got=$(d network inspect -f "{{.Internal}} {{.EnableIPv6}} {{index .Options \"$key\"}}" "$1") || { echo "refused: can't inspect"; return 1; }
  [ "$got" = "true false isolated" ] || { echo "refused: internal/ipv6/mode are '$got'"; return 1; }
  address=$(bridge_address "$1") || { echo "refused: can't inspect the bridge"; return 1; }
  [ -z "$address" ] || { echo "refused: the Docker VM has an address on it"; return 1; }
  echo "accepted"
}
try() { # name, expected word, network options...
  local name=$1 want=$2 got net="$p-$1"; shift 2
  log "intent network $net"
  if got=$(d network create "${labels[@]}" "$@" "$net" 2>&1); then log "created network $net"; got=$(require_isolated "$net" 2>&1); else got="docker refused to create it: ${got##*: }"; fi
  if [[ $got == *"$want"* ]]; then printf 'PASS'; else printf 'FAIL'; failed=$((failed + 1)); fi
  printf '  %-22s %s\n' "$name" "$got"
}
echo "run=$run started=$(date -u +%FT%TZ) engine=$(d version -f '{{.Server.Version}}')"
try approved accepted --internal -o $key=isolated
try internal-only refused --internal
try not-internal refused -o $key=isolated
try misspelled-option refused --internal -o ${key}x=isolated
try invalid-mode refused --internal -o $key=isolatedd
try ipv6-enabled refused --internal -o $key=isolated --ipv6
# The address check alone, so that it is known to work even if Docker reported an option it had ignored.
for n in approved internal-only; do
  got=$(bridge_address "$p-$n") || got="could not inspect"
  if { [ "$n" = approved ] && [ -z "$got" ]; } || { [ "$n" = internal-only ] && [[ $got =~ ^[0-9.]+/[0-9]+$ ]]; }; then printf 'PASS'; else printf 'FAIL'; failed=$((failed + 1)); fi
  printf '  address check, %-14s %s\n' "$n" "${got:-no address}"
done
echo "    missing network: $(require_isolated "$p-none" 2>/dev/null)"
[ "$failed" -eq 0 ]
