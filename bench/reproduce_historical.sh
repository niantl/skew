#!/usr/bin/env bash
# Reproduces the three historical incidents with plain requests and SQL, without Skew: two versions of the app on one database.
# Usage: bench/reproduce_historical.sh > docs/evidence/p9/historical-by-hand.txt
set -euo pipefail
cd "$(dirname "$0")/.."
label=dev.skew.owner=skew-by-hand
name=skew-by-hand-$$
image=skew-by-hand-historical
clean() {
  docker container rm --force --volumes "$name-db" "$name-v1" "$name-v2" >/dev/null 2>&1 || true
  docker network rm "$name" >/dev/null 2>&1 || true
}
trap clean EXIT
run() { # name, command...
  local n=$1; shift
  docker run --detach --name "$name-$n" --label "$label" --network "$name" --memory 128m --env "DATABASE_URL=postgresql://postgres@$name-db:5432/$db" "$image" "$@" >/dev/null
}
migrate() {
  docker run --rm --label "$label" --network "$name" --memory 128m --env "DATABASE_URL=postgresql://postgres@$name-db:5432/$db" "$image" python app.py "$fixture" migrate "$1"
  echo "   migration: $1"
}
ask() { # version, method, path, [json]
  printf '   %s %-4s %-24s %-32s -> ' "$1" "$2" "$3" "${4:-}"
  docker exec --interactive "$name-$1" python - "$2" "$3" "${4:-}" <<'PY'
import sys, time, urllib.request, urllib.error
method, path, body = sys.argv[1:]
r = urllib.request.Request("http://127.0.0.1:8080" + path, body.encode() or None, {"Content-Type": "application/json"}, method=method)
for _ in range(100):
    try:
        print(urllib.request.urlopen(r).read().decode()); break
    except urllib.error.HTTPError as e:
        print(e.code, e.read().decode()); break
    except OSError:
        time.sleep(0.1)
else:
    sys.exit("no answer")
PY
}
begin() { # fixture, case, steps for the first schema
  fixture=$1; db="db$((++count))"
  docker rm --force "$name-v1" "$name-v2" >/dev/null 2>&1 || true
  docker exec "$name-db" createdb --username postgres "$db"
  echo; echo "$fixture: $2"
  migrate "$3"
  run v1 python app.py "$fixture" serve v1
  run v2 python app.py "$fixture" serve v2
}
count=0
echo "commit $(git rev-parse --short HEAD), $(date --iso-8601=seconds)"
docker build --quiet --tag "$image" --label "$label" fixtures/historical/app >/dev/null
docker network create --internal --label "$label" "$name" >/dev/null
docker run --detach --name "$name-db" --label "$label" --network "$name" --memory 256m --env POSTGRES_HOST_AUTH_METHOD=trust "$(sed -n '/const POSTGRES/,/;/p' src/run/session.rs | grep -o '"[^"]*"' | tr -d '"')" >/dev/null
until docker exec "$name-db" pg_isready --quiet --host 127.0.0.1 --username postgres; do sleep 0.5; done

begin service-templates "V2 creates the first project while both columns exist" fresh-v1
ask v1 POST /admin/templates '{"type": "slack"}'
migrate rename
ask v2 POST /projects '{"name": "first"}'
ask v1 POST /projects '{"name": "second"}'
ask v2 GET /projects/2/services
begin service-templates "control: V1 creates both" fresh-v1
ask v1 POST /admin/templates '{"type": "slack"}'
migrate rename
ask v1 POST /projects '{"name": "first"}'
ask v1 POST /projects '{"name": "second"}'
ask v1 GET /projects/2/services

begin parallel-builds "V2 stores the job, V1 answers the runner" fresh
ask v2 POST /builds '{"name": "rspec", "parallel": 9}'
ask v1 GET /builds/1/variables
ask v2 GET /builds/1/variables
begin parallel-builds "control: V1 stores the job" fresh
ask v1 POST /builds '{"name": "rspec", "parallel": 9}'
ask v1 GET /builds/1/variables
ask v2 GET /builds/1/variables

begin markdown-cache "V1 renders, V2 saves the edit" fresh
ask v1 POST /issues '{"description": "first text"}'
ask v2 PUT /issues/1 '{"description": "second text"}'
ask v2 GET /issues/1
begin markdown-cache "control: V1 does both" fresh
ask v1 POST /issues '{"description": "first text"}'
ask v1 PUT /issues/1 '{"description": "second text"}'
ask v1 GET /issues/1
