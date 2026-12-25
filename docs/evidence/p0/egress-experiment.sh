#!/usr/bin/env bash
# P0-T3 follow-up: can an isolated app reach outside indirectly, through PostgreSQL or the forwarder?
# Usage: egress-experiment.sh <masq|nomasq|pgfwd> <journal file>. Raw output goes to stdout.
# masq   = the second ("edge") network is an ordinary bridge
# nomasq = the edge network has enable_ip_masquerade=false, so its containers get no return path from outside
# pgfwd  = like masq, but PostgreSQL is only on the internal network, behind its own forwarder
# The internal network always uses --internal and isolated gateway mode. Uses PostgreSQL 18.
set -uo pipefail
mode=${1:?masq, nomasq or pgfwd}; journal=${2:?journal file}; : >"$journal"
case $mode in masq|pgfwd) edgeopts=() ;; nomasq) edgeopts=(-o com.docker.network.bridge.enable_ip_masquerade=false) ;; *) exit 2 ;; esac
run=$(od -An -N4 -tx4 /dev/urandom | tr -d ' '); p="skew-$run"
labels=(--label dev.skew.owner=skew --label "dev.skew.run=$run")
limits=(--pull never --memory 256m --pids-limit 100 --cpus 1)
nginx=nginx:1.27.0-alpine
pg=postgres@sha256:d010eedf02d9fddccef1645e12d6ea4154b2b412606e130bc2149740613fcbc0
socat=alpine/socat@sha256:9377a8c05fe81402d2f68885eb417d485c02c1456b9ca6b8b60ce09064252908
export POSTGRES_PASSWORD APP_PASSWORD PGPASSWORD
POSTGRES_PASSWORD=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n'); APP_PASSWORD=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n'); PGPASSWORD=$APP_PASSWORD

d() { timeout 40 docker "$@"; }
log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" >>"$journal"; }
mknet() { log "intent network $1"; d network create "${labels[@]}" "${@:2}" "$1" >/dev/null && log "created network $1"; }
mk() { log "intent container $1"; d create "${labels[@]}" "${limits[@]}" --name "$1" "${@:2}" >/dev/null && log "created container $1"; }
remove() { # kind name: only if both labels match this run
  local got f='{{index .Labels "dev.skew.owner"}}/{{index .Labels "dev.skew.run"}}'
  [ "$1" = container ] && f='{{index .Config.Labels "dev.skew.owner"}}/{{index .Config.Labels "dev.skew.run"}}'
  got=$(d "$1" inspect -f "$f" "$2" 2>/dev/null) || return 0
  [ "$got" = "skew/$run" ] || { echo "REFUSED to remove $1 $2: labels are '$got'"; return 1; }
  if [ "$1" = container ]; then d rm -f -v "$2" >/dev/null; else d network rm "$2" >/dev/null; fi && log "removed $1 $2"
}
cleanup() {
  local kind n
  for kind in container network; do
    while read -r n; do remove "$kind" "$n" & done < <(awk -v k="$kind" '$2=="intent"&&$3==k{print $4}' "$journal")
    wait
  done
  echo "leftover containers: $(d ps -aq --filter "label=dev.skew.run=$run" | wc -l), networks: $(d network ls -q --filter "label=dev.skew.run=$run" | wc -l)"
  echo "finished=$(date -u +%FT%TZ)"
}
trap cleanup EXIT
t() { local out code; echo "--- $1"; shift; out=$(timeout 20 "$@" 2>&1); code=$?; printf '%s\n' "$out" | grep . | tail -n 4 | cut -c1-220 | sed 's/^/    /'; echo "    exit=$code$([ "$code" = 127 ] && echo ' PROBE DID NOT RUN')"; }
until_ok() { local _; for _ in $(seq 60); do timeout 5 "$@" >/dev/null 2>&1 && return 0; sleep 0.5; done; echo "TIMEOUT waiting for: $*"; return 1; }
# SQL as the app role, sent from the isolated app container; and as the superuser, inside the PostgreSQL container.
app_sql() { t "app role: $1" docker exec "$p-app" psql -X -h db -U app -d appdb -v ON_ERROR_STOP=1 -Atc "$2"; }
su_sql() { t "superuser: $1" docker exec "$p-pg" psql -X -U postgres -d appdb -v ON_ERROR_STOP=1 -Atc "$2"; }

echo "mode=$mode run=$run started=$(date -u +%FT%TZ) engine=$(d version -f '{{.Server.Version}}')"
mknet "$p-internal" --internal -o com.docker.network.bridge.gateway_mode_ipv4=isolated || exit 1
mknet "$p-edge" "${edgeopts[@]}" || exit 1
mknet "$p-ctl" || exit 1
if [ "$mode" = pgfwd ]; then
  mk "$p-pg" --network "$p-internal" --network-alias db -e POSTGRES_PASSWORD "$pg" || exit 1
  mk "$p-dbfwd" --network "$p-edge" -p 127.0.0.1::5432 "$socat" TCP-LISTEN:5432,fork,reuseaddr TCP:db:5432,connect-timeout=3 &&
    d network connect "$p-internal" "$p-dbfwd" || exit 1
  dbport=$p-dbfwd
else
  mk "$p-pg" --network "$p-edge" -p 127.0.0.1::5432 -e POSTGRES_PASSWORD "$pg" && d network connect --alias db "$p-internal" "$p-pg" || exit 1
  dbport=$p-pg
fi
mk "$p-app" --network "$p-internal" --network-alias app -e PGPASSWORD --entrypoint sleep "$pg" 600 || exit 1
mk "$p-web" --network "$p-internal" --network-alias web "$nginx" || exit 1
mk "$p-fwd" --network "$p-edge" -p 127.0.0.1::8080 "$socat" TCP-LISTEN:8080,fork,reuseaddr TCP:web:80,connect-timeout=3 && d network connect --alias fwd "$p-internal" "$p-fwd" || exit 1
mk "$p-outside" --network "$p-ctl" "$pg" bash -c 'sleep 600' || exit 1   # ordinary network: positive control
[ "$mode" != pgfwd ] || d start "$p-dbfwd" >/dev/null || exit 1
d start "$p-pg" "$p-app" "$p-web" "$p-fwd" "$p-outside" >/dev/null || exit 1
until_ok docker exec "$p-pg" pg_isready -h 127.0.0.1 -U postgres || exit 1
d exec -i "$p-pg" psql -X -U postgres -v ON_ERROR_STOP=1 -q <<SQL || exit 1
create role app login password '$APP_PASSWORD';
create database appdb owner app;
SQL

echo "=== A. What each container can reach"
t "control: ordinary network connects to 1.1.1.1:443 (expect 0)" docker exec "$p-outside" timeout 6 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443 && echo connected\'
t "app connects to 1.1.1.1:443 (expect non-zero)" docker exec "$p-app" timeout 6 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443 && echo connected\'
t "PostgreSQL container connects to 1.1.1.1:443" docker exec "$p-pg" timeout 6 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443 && echo connected\'
t "PostgreSQL container connects to host.docker.internal:443 by address 192.168.65.254 (refused also means reachable)" docker exec "$p-pg" timeout 6 bash -c 'exec 3<>/dev/tcp/192.168.65.254/443 && echo connected\'
t "forwarder container connects to 1.1.1.1:443" docker exec "$p-fwd" socat -u OPEN:/dev/null TCP:1.1.1.1:443,connect-timeout=5
t "control: forwarder still serves WSL2 on 127.0.0.1 (expect 0)" bash -c "curl -fsS --retry 5 --retry-all-errors --retry-delay 1 -m 10 http://$(d port "$p-fwd" 8080 | head -1) | grep -o '<title>.*</title>'"
t "control: PostgreSQL still answers WSL2 on 127.0.0.1 (expect 1)" psql "postgresql://app@$(d port "$dbport" 5432 | head -1)/appdb?connect_timeout=5" -Atc 'select 1'

echo "=== B. Can the app make PostgreSQL connect out?"
app_sql "control: ordinary SQL works" "select current_user, current_setting('server_version')"
app_sql "extensions it may create itself (trusted)" "select string_agg(distinct name, ' ' order by name) from pg_available_extension_versions where trusted"
app_sql "extensions already installed" "select string_agg(extname, ' ') from pg_extension"
app_sql "create dblink" "create extension dblink"
app_sql "create postgres_fdw" "create extension postgres_fdw"
app_sql "create a subscription" "create subscription s connection 'host=1.1.1.1 port=443 connect_timeout=3' publication p"
app_sql "COPY TO PROGRAM" "copy (select 1) to program 'true'"
app_sql "C function" "create function f() returns int language c as 'libc.so.6','getpid'"
app_sql "ALTER SYSTEM" "alter system set archive_command = 'true'"
app_sql "SET ROLE to the superuser" "set role postgres"
app_sql "memberships" "select count(*) from pg_auth_members where member = 'app'::regrole"

echo "=== C. The same routes when a superuser has opened them (why Skew must not)"
su_sql "installs dblink" "create extension dblink"
su_sql "dblink to 1.1.1.1:443 (a protocol error means it connected; a timeout means it did not)" "select dblink_connect('host=1.1.1.1 port=443 sslmode=disable connect_timeout=5')"
app_sql "dblink to 1.1.1.1:443, now that it is installed" "select dblink_connect('host=1.1.1.1 port=443 sslmode=disable connect_timeout=5 user=u password=p')"

echo "=== D. The forwarder"
t "app uses the forwarder: it only returns the app's own page (expect nginx title)" docker exec "$p-app" bash -c 'exec 3<>/dev/tcp/fwd/8080; printf "GET http://example.com/ HTTP/1.0\r\nHost: example.com\r\n\r\n" >&3; grep -o "<title>.*</title>" <&3'
t "listening sockets in the forwarder (expect 8080 only)" docker exec "$p-fwd" sh -c "netstat -tln 2>/dev/null | awk '/LISTEN/{print \$4}'"

echo "=== E. IPv6"
for n in internal edge; do echo "    $n network EnableIPv6: $(d network inspect -f '{{.EnableIPv6}}' "$p-$n")"; done
for c in app pg fwd; do echo "    $c non-loopback IPv6 addresses: $(docker exec "$p-$c" sh -c 'grep -v " lo$" /proc/net/if_inet6 2>/dev/null | wc -l')"; done
t "control: ordinary network connects over IPv6 (if this fails, IPv6 blocking has no positive control)" docker exec "$p-outside" timeout 6 bash -c 'exec 3<>/dev/tcp/2606:4700:4700::1111/443 && echo connected\'
t "app connects over IPv6" docker exec "$p-app" timeout 6 bash -c 'exec 3<>/dev/tcp/2606:4700:4700::1111/443 && echo connected\'
