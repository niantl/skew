#!/usr/bin/env bash
# P0-T4: PostgreSQL lifecycle facts and 20 clone/drop timings, in one labelled throwaway container.
# Usage: database-experiment.sh <journal file> <timings csv> [image, default PostgreSQL 16.4]. Raw output goes to stdout.
# There is no way to give it a database address: it only talks to the container it creates.
set -uo pipefail
journal=${1:?journal file}; csv=${2:?csv file}; : >"$journal"
run=$(od -An -N4 -tx4 /dev/urandom | tr -d ' '); token=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
name="skew-$run-pg"; tpl="skew_${run}_0"; clone="skew_${run}_1"; other="skew_${run}_2"
image=${3:-postgres:16.4-bookworm}
export POSTGRES_PASSWORD; POSTGRES_PASSWORD=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
failed=0
log() { printf '%s %s\n' "$(date -u +%FT%TZ)" "$*" >>"$journal"; }
d() { timeout 60 docker "$@"; }
psql_as() { local u=$1 db=$2; shift 2; d exec "$name" psql -X -U "$u" -d "$db" -v ON_ERROR_STOP=1 -At "$@"; }
su() { psql_as postgres "$@"; }
cleanup() {
  local got
  got=$(d inspect -f '{{index .Config.Labels "dev.skew.owner"}}/{{index .Config.Labels "dev.skew.run"}}' "$name" 2>/dev/null)
  if [ "$got" = "skew/$run" ]; then d rm -f -v "$name" >/dev/null && log "removed container $name (with its anonymous volume)"
  elif [ -n "$got" ]; then echo "REFUSED to remove $name: labels are '$got'"; fi
  echo "leftover containers: $(d ps -aq --filter "label=dev.skew.run=$run" | wc -l)"
  [ -n "${vol:-}" ] && echo "leftover volume: $(d volume ls -q | grep -c "^$vol\$")"
  echo "checks failed: $failed"; echo "finished=$(date -u +%FT%TZ)"
  [ "$failed" -eq 0 ] || exit 1
}
trap cleanup EXIT
check() { # title, expected substring, command...
  local title=$1 want=$2 out; shift 2
  out=$("$@" 2>&1)
  if [[ $out == *"$want"* ]]; then echo "PASS  $title"; else echo "FAIL  $title"; failed=$((failed + 1)); fi
  printf '%s\n' "$out" | sed -e "s/$token/<token>/g" -e 's/^/        /'
}

echo "run=$run started=$(date -u +%FT%TZ) image=$image $(docker image inspect -f '{{index .RepoDigests 0}}' "$image")"
log "intent container $name"
d run -d --pull never --name "$name" --label dev.skew.owner=skew --label "dev.skew.run=$run" --network none \
  --memory 512m --cpus 2 -e POSTGRES_PASSWORD "$image" >/dev/null && log "created container $name" || exit 1
vol=$(d inspect -f '{{range .Mounts}}{{.Name}}{{end}}' "$name")
ready=0; for _ in $(seq 60); do d exec "$name" pg_isready -q -h 127.0.0.1 -U postgres 2>/dev/null && { ready=1; break; }; sleep 0.5; done
[ $ready = 1 ] || { echo "PostgreSQL not ready"; exit 1; }
echo "server: $(su postgres -c 'show server_version'), data_directory: $(su postgres -c 'show data_directory'), checksums: $(su postgres -c 'show data_checksums'), volume at: $(d inspect -f '{{range .Mounts}}{{.Destination}}{{end}}' "$name")"

d exec -i "$name" psql -X -U postgres -d postgres -v ON_ERROR_STOP=1 -q <<SQL || exit 1
create role app login; create role other_owner login;
create database $tpl owner app;
create database $other owner other_owner;
comment on database $tpl is 'skew-token $token';
SQL
psql_as app "$tpl" -q -c "create table customer(id bigserial primary key, name text, address text);
 insert into customer(name,address) select 'n'||g,'street '||g from generate_series(1,10000) g" || exit 1
psql_as other_owner "$other" -q -c "create table secret(v text); insert into secret values ('hidden')" || exit 1

echo "=== Template cloning"
check "clone from template works" "CREATE DATABASE" su postgres -c "create database $clone template $tpl owner app"
check "clone holds the template rows" "10000" su "$clone" -c "select count(*) from customer"
check "clone keeps object ownership" "customer|app" su "$clone" -c "select tablename, tableowner from pg_tables where schemaname='public'"
check "database owner must be given: without OWNER it is the creator" "postgres" su postgres -c "create database ${clone}b template $tpl" -c "select pg_get_userbyid(datdba) from pg_database where datname='${clone}b'"
check "a write to the clone leaves the template alone" "10000" su postgres -c "\\c $clone" -c "delete from customer where id<=5" -c "\\c $tpl" -c "select count(*) from customer"

# PostgreSQL waits about 5 s for other sessions to leave before it refuses, so the session must last longer.
echo "=== Session connected to the template"
d exec "$name" psql -X -U app -d "$tpl" -c "select pg_sleep(12)" >/dev/null 2>&1 & holder=$!
for _ in $(seq 20); do [ "$(su postgres -c "select count(*) from pg_stat_activity where datname='$tpl'")" = 1 ] && break; sleep 0.2; done
t0=$(date +%s%N)
check "clone fails while a session is connected" "is being accessed by other users" su postgres -c "create database ${clone}x template $tpl"
echo "        refused after $((($(date +%s%N) - t0) / 1000000)) ms"
wait "$holder"
check "clone works again once the session ends" "CREATE DATABASE" su postgres -c "create database ${clone}x template $tpl"

echo "=== Database comment"
check "template carries the token" "skew-token $token" su postgres -c "select shobj_description(oid,'pg_database') from pg_database where datname='$tpl'"
check "comment is NOT copied to the clone" "<none>" su postgres -c "select coalesce(shobj_description(oid,'pg_database'),'<none>') from pg_database where datname='$clone'"

echo "=== Effective CONNECT privilege"
eff="select 'app connect='||has_database_privilege('app','$other','connect')||' acl='||coalesce(datacl::text,'<default>') from pg_database where datname='$other'"
check "by default app may connect through PUBLIC" "app connect=true" su postgres -c "$eff"
check "by default app really opens another database" "$other" psql_as app "$other" -c "select current_database()"
check "table permission still blocks the read" "permission denied for table secret" psql_as app "$other" -c "select * from secret"
su postgres -q -c "revoke connect on database $other from app"
check "REVOKE FROM app alone changes nothing" "app connect=true" su postgres -c "$eff"
su postgres -q -c "revoke connect on database $other from public"
check "after REVOKE FROM PUBLIC app has no privilege" "app connect=false" su postgres -c "$eff"
check "after REVOKE FROM PUBLIC the connection is refused" "permission denied for database" psql_as app "$other" -c "select 1"
check "the owner can still connect" "hidden" psql_as other_owner "$other" -c "select v from secret"
su postgres -q -c "revoke connect on database $tpl from public"
check "a clone does NOT inherit the REVOKE" "other_owner connect=true" su postgres -c "create database ${clone}r template $tpl" -c "select 'other_owner connect='||has_database_privilege('other_owner','${clone}r','connect')"
check "app can also reach the postgres maintenance database by default" "app connect=true" su postgres -c "select 'app connect='||has_database_privilege('app','postgres','connect')"

echo "=== Application role"
check "app has no elevated attributes" "f|f|f|f|f" su postgres -c "select rolsuper,rolcreaterole,rolcreatedb,rolreplication,rolbypassrls from pg_roles where rolname='app'"
check "app belongs to no role" "0" su postgres -c "select count(*) from pg_auth_members where member='app'::regrole"
check "app has no server file or program roles" "f|f|f" su postgres -c "select pg_has_role('app','pg_execute_server_program','member'),pg_has_role('app','pg_read_server_files','member'),pg_has_role('app','pg_write_server_files','member')"
check "COPY TO PROGRAM is refused" "permission denied to COPY to or from an external program" psql_as app "$tpl" -c "copy (select 1) to program 'true'"
check "COPY FROM PROGRAM is refused" "permission denied to COPY to or from an external program" psql_as app "$tpl" -c "copy customer(name) from program 'echo x'"
check "COPY FROM a server file is refused" "permission denied to COPY from a file" psql_as app "$tpl" -c "copy customer(name) from '/etc/passwd'"
check "a C function is refused" "permission denied for language c" psql_as app "$tpl" -c "create function f() returns int language c as 'libc.so.6','getpid'"
check "control: the superuser CAN run COPY PROGRAM" "COPY 1" su postgres -c "copy (select 1) to program 'cat >/dev/null'"

echo "=== Safe drop: token checked first"
drop_owned() { # drops only when the name has the run prefix and the comment holds the token
  local got; [[ $1 == "skew_${run}_"* ]] || { echo "refused: name"; return 1; }
  got=$(su postgres -c "select shobj_description(oid,'pg_database') from pg_database where datname='$1'")
  [ "$got" = "skew-token $token" ] || { echo "refused: token"; return 1; }
  su postgres -c "drop database $1"
}
check "database without the token is not dropped" "refused: token" drop_owned "$clone"
su postgres -q -c "comment on database $clone is 'skew-token $token'"
check "database with the token is dropped" "DROP DATABASE" drop_owned "$clone"

echo "=== Timing: 20 clone and drop cycles, 10,000 rows"
# One psql session; \timing reports the time psql waits for each statement, so there is no docker exec or connection cost.
su postgres -c checkpoint >/dev/null
{ echo '\timing on'; for i in $(seq 20); do echo "create database skew_${run}_t$i template $tpl owner app;"; echo "drop database skew_${run}_t$i;"; done; } |
  timeout 150 docker exec -i "$name" psql -X -U postgres -d postgres -v ON_ERROR_STOP=1 -At |
  awk 'BEGIN{print "cycle,clone_ms,drop_ms"} /^Time:/{n++; if(n%2) c=$2; else print n/2","c","$2}' >"$csv"
stats() { tail -n +2 "$csv" | cut -d, -f"$2" | sort -n | awk -v n="$1" '{v[NR]=$1} END{printf "%s: n=%d min=%.1f median=%.1f max=%.1f ms\n",n,NR,v[1],(v[int((NR+1)/2)]+v[int(NR/2)+1])/2,v[NR]}'; }
stats clone 2; stats drop 3
[ "$(tail -n +2 "$csv" | wc -l)" -eq 20 ] || { echo "FAIL  expected 20 cycles"; failed=$((failed + 1)); }
echo "template size: $(su postgres -c "select pg_size_pretty(pg_database_size('$tpl'))"); fsync=$(su postgres -c 'show fsync'); strategy=wal_log (server default)"
echo "host: $(nproc) CPUs, $(awk '/^MemTotal/{print int($2/1024)}' /proc/meminfo) MiB, load $(cut -d' ' -f1-3 /proc/loadavg)"
