#!/usr/bin/env bash
# Checks two effects of the ackify 1.3.12 migration by hand, without Skew: 1.3.11 keeps running on the migrated database.
# Usage: bench/reproduce_ackify.sh > docs/evidence/p9/ackify-by-hand.txt
set -euo pipefail
cd "$(dirname "$0")/.."
label=dev.skew.owner=skew-by-hand
name=skew-by-hand-$$
clean() {
  docker container rm --force --volumes "$name-db" "$name-v1" "$name-v2" >/dev/null 2>&1 || true
  docker network rm "$name" >/dev/null 2>&1 || true
}
trap clean EXIT
common=(--label "$label" --network "$name" --memory 192m --env "DATABASE_URL=postgresql://app@$name-db:5432/app")
ask() { # version, method, path, [json]
  printf '   %s %-4s ' "$1" "$2"
  docker exec --interactive "$name-$1" python - "$2" "$3" "${4:-}" <<'PY'
import json, sys, time, urllib.request, urllib.error
method, path, body = sys.argv[1:]
r = urllib.request.Request("http://127.0.0.1:8080/api/v1" + path, body.encode() or None, {"X-Test-User": "owner@example.test"}, method=method)
for _ in range(100):
    try:
        a = urllib.request.urlopen(r); code, text = a.status, a.read(); break
    except urllib.error.HTTPError as e:
        code, text = e.code, e.read(); break
    except OSError:
        time.sleep(0.1)
else:
    sys.exit("no answer")
data = json.loads(text)
data = data.get("data", data)
if "expectedSigners" in data:
    data = [s["email"] for s in data["expectedSigners"]]
print(path, body, "->", code, json.dumps(data)[:200])
PY
}
echo "commit $(git rev-parse --short HEAD), $(date --iso-8601=seconds)"
image() { grep -o "kolapsis/ackify:$1@sha256:[0-9a-f]*" fixtures/pilot/ackify/compose.yaml; }
docker build --quiet --tag skew-by-hand-ackify-1 --label "$label" --build-arg "RELEASE=$(image 1.3.11)" fixtures/pilot/ackify/app >/dev/null
docker build --quiet --tag skew-by-hand-ackify-2 --label "$label" --build-arg "RELEASE=$(image 1.3.12)" fixtures/pilot/ackify/app >/dev/null
docker network create --internal --label "$label" "$name" >/dev/null
docker run --detach --name "$name-db" --label "$label" --network "$name" --memory 256m --env POSTGRES_HOST_AUTH_METHOD=trust "$(sed -n '/const POSTGRES/,/;/p' src/run/session.rs | grep -o '"[^"]*"' | tr -d '"')" >/dev/null
until docker exec "$name-db" pg_isready --quiet --host 127.0.0.1 --username postgres; do sleep 0.5; done
docker exec "$name-db" psql --username postgres --quiet --command "CREATE ROLE app LOGIN" --command "CREATE DATABASE app OWNER app"
emails() { docker exec "$name-db" psql --username postgres --dbname app --tuples-only --no-align --command "SELECT string_agg(email, ', ' ORDER BY id) FROM expected_signers" | sed 's/^/   table: /'; }

docker run --rm "${common[@]}" skew-by-hand-ackify-1 python /wrapper.py migrate 2>&1 | tail -1
docker run --detach --name "$name-v1" "${common[@]}" skew-by-hand-ackify-1 python /wrapper.py serve >/dev/null
echo "1.3.11 alone: the same person twice, with other capitals"
ask v1 GET "/documents/find-or-create?doc=alone"
ask v1 POST /users/me/documents/alone/signers '{"email": "Dana.Reed@example.test", "name": "Dana"}'
ask v1 POST /users/me/documents/alone/signers '{"email": "dana.reed@example.test", "name": "Dana"}'
echo "before the migration, for the rollout"
ask v1 GET "/documents/find-or-create?doc=mixed"
ask v1 POST /users/me/documents/mixed/signers '{"email": "Dana.Reed@example.test", "name": "Dana"}'
emails
echo "migration of 1.3.12; 1.3.11 still runs"
docker run --rm "${common[@]}" skew-by-hand-ackify-2 python /wrapper.py migrate 2>&1 | tail -1
docker run --detach --name "$name-v2" "${common[@]}" skew-by-hand-ackify-2 python /wrapper.py serve >/dev/null
emails
echo "effect 1: 1.3.11 adds somebody new with capitals"
ask v1 POST /users/me/documents/mixed/signers '{"email": "Sam.Hill@example.test", "name": "Sam"}'
ask v2 GET /users/me/documents/mixed/status
echo "effect 2: 1.3.11 adds somebody who is already on the list, typed as before"
ask v1 POST /users/me/documents/mixed/signers '{"email": "Dana.Reed@example.test", "name": "Dana"}'
echo "the same request to 1.3.12"
ask v2 POST /users/me/documents/mixed/signers '{"email": "Dana.Reed@example.test", "name": "Dana"}'
emails
docker logs "$name-v1" 2>&1 | grep -iE 'duplicate|unique' | tail -2 | cut -c1-300 || true
