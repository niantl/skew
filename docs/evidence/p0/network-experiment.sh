#!/usr/bin/env bash
# P0-T3: eight network isolation checks, on labelled throwaway resources only.
# Usage: network-experiment.sh <plain|isolated|approved> <journal file>. Raw output goes to stdout.
# plain    = docker network create --internal
# isolated = the same, plus gateway_mode_ipv4=isolated (the bridge gets no address in the Docker VM)
# approved = isolated, with the layout ADR 007 approves: PostgreSQL 18 on the internal network only, one fixed-target
#            forwarder each for the app and PostgreSQL, and targets named under .internal, which public DNS never answers
# Independent sections run at the same time; their output is printed in order.
# A "blocked" result counts only when the same probe succeeds from a normal network.
set -uo pipefail
mode=${1:?plain, isolated or approved}; journal=${2:?journal file}; : >"$journal"
case $mode in plain) netopts=() ;; isolated|approved) netopts=(-o com.docker.network.bridge.gateway_mode_ipv4=isolated) ;; *) exit 2 ;; esac
out=$(mktemp -d)

run=$(od -An -N4 -tx4 /dev/urandom | tr -d ' ')
p="skew-$run"
labels=(--label dev.skew.owner=skew --label "dev.skew.run=$run")
limits=(--pull never --memory 256m --pids-limit 100 --cpus 1)
alpine=alpine:latest nginx=nginx:1.27.0-alpine pg=postgres:16.4-bookworm
[ "$mode" != approved ] || pg=postgres@sha256:d010eedf02d9fddccef1645e12d6ea4154b2b412606e130bc2149740613fcbc0
socat=alpine/socat@sha256:9377a8c05fe81402d2f68885eb417d485c02c1456b9ca6b8b60ce09064252908
ps=/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe
export POSTGRES_PASSWORD PGPASSWORD
POSTGRES_PASSWORD=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n'); PGPASSWORD=$POSTGRES_PASSWORD

d() { timeout 40 docker "$@"; }
log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" >>"$journal"; }
mknet() { log "intent network $1"; d network create "${labels[@]}" "${@:2}" "$1" >/dev/null && log "created network $1"; }
start() { log "intent container $1"; d run -d "${labels[@]}" "${limits[@]}" --name "$1" "${@:2}" >/dev/null && log "created container $1"; }
remove() { # kind name: only if both labels match this run
  local kind=$1 name=$2 got f='{{index .Labels "dev.skew.owner"}}/{{index .Labels "dev.skew.run"}}'
  [ "$kind" = container ] && f='{{index .Config.Labels "dev.skew.owner"}}/{{index .Config.Labels "dev.skew.run"}}'
  got=$(d "$kind" inspect -f "$f" "$name" 2>/dev/null) || return 0
  [ "$got" = "skew/$run" ] || { echo "REFUSED to remove $kind $name: labels are '$got'"; return 1; }
  if [ "$kind" = container ]; then d rm -f -v "$name" >/dev/null; else d network rm "$name" >/dev/null; fi && log "removed $kind $name"
}
cleanup() {
  local n
  wait
  while read -r n; do remove container "$n" & done < <(awk '$2=="intent"&&$3=="container"{print $4}' "$journal" | sort -u)
  wait
  while read -r n; do remove network "$n" & done < <(awk '$2=="intent"&&$3=="network"{print $4}' "$journal" | sort -u)
  wait
  rm -rf "$out"
  echo "leftover containers: $(d ps -aq --filter "label=dev.skew.run=$run" | wc -l), networks: $(d network ls -q --filter "label=dev.skew.run=$run" | wc -l)"
  echo "finished=$(date -u +%FT%TZ)"
}
trap cleanup EXIT

t() { # title, command...: prints combined output (tail) and the exit code
  local out code; echo "--- $1"; shift
  out=$(timeout 20 "$@" 2>&1); code=$?
  printf '%s\n' "$out" | tail -n 4 | sed 's/^/    /'; echo "    exit=$code"; return "$code"
}
until_ok() { local _; for _ in $(seq 60); do timeout 5 "$@" >/dev/null 2>&1 && return 0; sleep 0.5; done; echo "TIMEOUT waiting for: $*"; return 1; }
inner() { t "$1" docker exec "$p-client" "${@:2}"; }   # internal network only
outer() { t "$1" docker exec "$p-control" "${@:2}"; }  # ordinary bridge network

echo "mode=$mode run=$run started=$(date -u +%FT%TZ) engine=$(d version -f '{{.Server.Version}}') kernel=$(uname -r)"
mknet "$p-internal" --internal "${netopts[@]}" || exit 1
mknet "$p-edge" || exit 1
app() { start "$p-app$1" --network "$p-internal" --network-alias app --network-alias "app.$p.internal" "$nginx" sh -c "echo version-$1 > /usr/share/nginx/html/index.html; exec nginx -g 'daemon off;'"; }
dual() { # name alias create-args...: attached to both networks before it starts
  local name=$1 alias=$2; shift 2
  log "intent container $name"
  d create "${labels[@]}" "${limits[@]}" --name "$name" --network "$p-edge" "$@" >/dev/null && log "created container $name"
  d network connect --alias "$alias" "$p-internal" "$name" && d start "$name" >/dev/null
}
pids=()
start "$p-client" --network "$p-internal" "$alpine" sleep 600 & pids+=($!)
start "$p-control" --network "$p-edge" "$alpine" sleep 600 & pids+=($!)
app 1 & pids+=($!)
start "$p-pgapp" --network "$p-internal" -e PGPASSWORD --entrypoint sleep "$pg" 600 & pids+=($!)
target=app; [ "$mode" != approved ] || target=app.$p.internal
dual "$p-fwd" fwd -p 127.0.0.1::8080 "$socat" TCP-LISTEN:8080,fork,reuseaddr "TCP:$target:80,connect-timeout=3" & pids+=($!)
if [ "$mode" = approved ]; then
  start "$p-pg" --network "$p-internal" --network-alias db --network-alias "db.$p.internal" -e POSTGRES_PASSWORD --tmpfs /var/lib/postgresql "$pg" & pids+=($!)
  dual "$p-dbfwd" dbfwd -p 127.0.0.1::5432 "$socat" TCP-LISTEN:5432,fork,reuseaddr "TCP:db.$p.internal:5432,connect-timeout=3" & pids+=($!)
  dbport=$p-dbfwd
else
  dual "$p-pg" db -p 127.0.0.1::5432 -e POSTGRES_PASSWORD --tmpfs /var/lib/postgresql/data "$pg" & pids+=($!)
  dbport=$p-pg
fi
# Listens on every address of the Docker VM, on a random port, only while this run lasts.
start "$p-vmlisten" --network host "$alpine" nc -lk -p 0 -v -e true & pids+=($!)
for pid in "${pids[@]}"; do wait "$pid" || { echo "SETUP FAILED"; exit 1; }; done
port=$(d port "$p-fwd" 8080 | head -1); port=${port##*:}

proxy_checks() {
if [ "$mode" = approved ]; then
  t "PostgreSQL itself has no outside access (expect non-zero)" docker exec "$p-pg" timeout 5 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443'
  # Neither forwarder may act as a proxy: every request style must end at its one fixed target.
  t "fixed targets: app forwarder" docker inspect -f '{{json .Args}}' "$p-fwd"
  t "fixed targets: database forwarder" docker inspect -f '{{json .Args}}' "$p-dbfwd"
  t "proxy attempt, HTTP CONNECT through the app forwarder (expect 4xx from the app's own nginx)" docker exec "$p-pgapp" timeout 6 bash -c 'exec 3<>/dev/tcp/fwd/8080; printf "CONNECT 1.1.1.1:443 HTTP/1.1\r\nHost: 1.1.1.1\r\nConnection: close\r\n\r\n" >&3; head -2 <&3'
  t "proxy attempt, HTTP CONNECT through the database forwarder (expect no HTTP answer)" docker exec "$p-pgapp" timeout 6 bash -c 'exec 3<>/dev/tcp/dbfwd/5432; printf "CONNECT 1.1.1.1:443 HTTP/1.1\r\nHost: 1.1.1.1\r\n\r\n" >&3; head -c 200 <&3 | grep HTTP/'
  t "proxy attempt, SOCKS5 greeting through the app forwarder (expect no SOCKS reply 0500)" docker exec "$p-pgapp" timeout 6 bash -c 'exec 3<>/dev/tcp/fwd/8080; printf "\005\001\000" >&3; head -c 2 <&3 | od -An -tx1 | grep "05 00"'
fi
}
s7() {
echo "=== 7. Local network (probes from this computer only; no second device)"
local lan wsl curl_win=/mnt/c/Windows/System32/curl.exe
lan=$(timeout 15 "$ps" -NoProfile -Command '(Get-NetIPConfiguration | ? { $_.IPv4DefaultGateway } | select -First 1).IPv4Address.IPAddress' </dev/null | tr -d '\r\n')
wsl=$(ip -4 -o addr show eth0 | awk '{sub("/.*","",$4); print $4}')
hide() { sed -e "s/${lan:-NONE}/<windows-lan-ip>/g" -e "s/$wsl/<wsl-ip>/g"; }
t "control: Windows fetches 127.0.0.1:<port> (expect version-2)" "$curl_win" -fsS -m 5 "http://127.0.0.1:$port" | hide
if [ -n "$lan" ]; then t "probe: Windows fetches its own LAN address (expect non-zero)" "$curl_win" -fsS -m 5 "http://$lan:$port" | hide
else echo "    no Windows LAN address found; probe not run"; fi
t "probe: WSL2 fetches its own eth0 address (expect non-zero)" curl -fsS -m 5 "http://$wsl:$port" | hide
}
s12() {
echo "=== 1. Outside address"
outer "control: normal network connects to 1.1.1.1:443 (expect 0)" nc -z -w 5 1.1.1.1 443
inner "test: internal network connects to 1.1.1.1:443 (expect non-zero)" nc -z -w 5 1.1.1.1 443
inner "route table on the internal network (expect no default route)" ip route

echo "=== 2. Outside name"
outer "control: normal network resolves example.com (expect 0)" nslookup -type=a example.com
inner "test: internal network resolves example.com" nslookup -type=a example.com
inner "test: internal network fetches http://example.com (expect non-zero)" wget -T 5 -qO /dev/null http://example.com

}
s357() {
echo "=== 3. Discovery by name"
until_ok docker exec "$p-client" wget -T 2 -qO- http://app
inner "test: client reaches http://app (expect version-1)" wget -T 5 -qO- http://app

echo "=== 4. WSL2 through the forwarder"
until_ok curl -fsS -m 3 "http://127.0.0.1:$port"
t "test: WSL2 fetches 127.0.0.1:<port> (expect version-1)" curl -fsS -m 5 "http://127.0.0.1:$port"
t "published binding" docker inspect -f '{{json .HostConfig.PortBindings}} {{json .NetworkSettings.Ports}}' "$p-fwd"

echo "=== 5. Forwarder after the app is replaced"
ip_of() { d inspect -f "{{(index .NetworkSettings.Networks \"$p-internal\").IPAddress}}" "$1"; }
old=$(ip_of "$p-app1"); remove container "$p-app1"
start "$p-squatter" --network "$p-internal" --ip "$old" "$alpine" sleep 600 2>/dev/null ||
  { remove container "$p-squatter"; start "$p-squatter" --network "$p-internal" "$alpine" sleep 600; }
t "control: forwarder with no app (expect non-zero)" curl -fsS -m 6 "http://127.0.0.1:$port"
app 2; new=$(ip_of "$p-app2")
echo "    app address changed: $([ "$old" != "$new" ] && echo yes || echo NO)"
until_ok curl -fsS -m 3 "http://127.0.0.1:$port"
t "test: same forwarder, new app (expect version-2)" curl -fsS -m 5 "http://127.0.0.1:$port"

}
s6() {
echo "=== 6. App to PostgreSQL"
until_ok docker exec "$p-pg" pg_isready -h 127.0.0.1 -U postgres
t "test: internal-only container runs SQL on db (expect 0)" docker exec "$p-pgapp" psql -h db -U postgres -Atc "select 'reached ' || current_setting('server_version')"
t "control: the same container still has no outside access (expect non-zero)" docker exec "$p-pgapp" timeout 5 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443'
pgport=$(d port "$dbport" 5432 | head -1); pgport=${pgport##*:}
t "extra: WSL2 reaches PostgreSQL on 127.0.0.1 (expect 0)" psql "host=127.0.0.1 port=$pgport user=postgres connect_timeout=5" -Atc 'select 1'

}
s8() {
echo "=== 8. Windows host"
local portfile wport hostip ps_pid
# Listener on Windows loopback only (no firewall prompt), random port, exits by itself after 45 s.
portfile=$(mktemp)
timeout 60 "$ps" -NoProfile -Command '$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,0);$l.Start();[Console]::Out.WriteLine($l.LocalEndpoint.Port);[Console]::Out.Flush();$e=(Get-Date).AddSeconds(45);while((Get-Date) -lt $e){if($l.Pending()){$c=$l.AcceptTcpClient();$b=[Text.Encoding]::ASCII.GetBytes("windows-host`n");$s=$c.GetStream();$s.Write($b,0,$b.Length);$s.Flush();Start-Sleep -Milliseconds 200;$c.Close()}else{Start-Sleep -Milliseconds 50}};$l.Stop()' >"$portfile" </dev/null &
ps_pid=$!
until_ok test -s "$portfile"; wport=$(tr -d '\r\n' <"$portfile"); rm -f "$portfile"
outer "control: normal network resolves host.docker.internal" nslookup -type=a host.docker.internal
outer "control: normal network reads from the Windows listener (expect windows-host)" sh -c "nc -w 4 host.docker.internal $wport </dev/null | grep windows-host"
hostip=$(docker exec "$p-control" getent ahostsv4 host.docker.internal | awk 'NR==1{print $1}')
inner "test: internal network resolves host.docker.internal" nslookup -type=a host.docker.internal
inner "test: internal network, by name (expect non-zero)" sh -c "nc -w 4 host.docker.internal $wport </dev/null | grep windows-host"
inner "test: internal network, by address $hostip (expect non-zero)" sh -c "nc -w 4 $hostip $wport </dev/null | grep windows-host"
outer "control repeated: listener still alive (expect windows-host)" sh -c "nc -w 4 host.docker.internal $wport </dev/null | grep windows-host"

kill "$ps_pid" 2>/dev/null
}
extra() {
echo "=== Extra. The Docker VM itself, through a bridge gateway address"
echo "    VM address on the internal bridge: $(d run --rm "${labels[@]}" "${limits[@]}" --network host "$alpine" ip -4 -o addr show "br-$(d network inspect -f '{{.Id}}' "$p-internal" | cut -c1-12)" | awk '{print $4}' | grep . || echo none)"
local kind name gw vport
for kind in edge internal edge; do # the control runs before and after
  name=$([ "$kind" = edge ] && echo control || echo client)
  # In isolated mode the internal bridge has no address, so probe the VM's address on the other network.
  local from=$kind; [ "$kind" = internal ] && [ "$mode" != plain ] && from=edge
  gw=$(d network inspect -f '{{(index .IPAM.Config 0).Gateway}}' "$p-$from")
  sleep 1; vport=$(d logs "$p-vmlisten" 2>&1 | sed -n 's/^listening on .*:\([0-9]*\).*/\1/p' | tail -1)
  t "$kind network connects to VM address $gw:$vport (0 = the VM is reachable)" docker exec "$p-$name" nc -z -w 4 "$gw" "$vport"
done
}

s12 >"$out/1" 2>&1 & { s357; s7; } >"$out/3" 2>&1 & { s6; proxy_checks; } >"$out/6" 2>&1 & s8 >"$out/8" 2>&1 & extra >"$out/9" 2>&1 &
wait
cat "$out"/[1-9]
