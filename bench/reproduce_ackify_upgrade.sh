#!/usr/bin/env bash
# Updates ackify 1.3.11 to 1.3.12 while a client keeps adding signers:
#   documented  as its documentation says, `docker compose up -d` with the new image
#   rolling     migration first, while 1.3.11 still runs; then the new app. The documentation doesn't describe this order.
# The images, the migrations and the service order are upstream's own. Only the app runs behind the wrapper of fixtures/pilot/ackify, which signs in.
# Usage: bench/reproduce_ackify_upgrade.sh documented|rolling > docs/evidence/ackify/upgrade-<mode>.txt
set -euo pipefail
cd "$(dirname "$0")/.."
mode=${1:?documented or rolling}
name=skew-by-hand-$$
work=$(mktemp -d)
export NAME=$name
compose() { docker compose --project-name "$name" --file "$work/compose.yaml" "$@"; }
trap 'compose down --volumes >/dev/null 2>&1 || true; rm -r "$work"' EXIT
image() { grep -o "kolapsis/ackify:$1@sha256:[0-9a-f]*" fixtures/pilot/ackify/compose.yaml; }
for v in 1.3.11 1.3.12; do
  docker build --quiet --tag "skew-by-hand-ackify-${v##*.}" --label dev.skew.owner=skew-by-hand --build-arg "RELEASE=$(image $v)" fixtures/pilot/ackify/app >/dev/null
done
# Reduced from upstream's compose.yml: the same three services, order and database roles.
cat > "$work/compose.yaml" <<'YAML'
x-label: &label { dev.skew.owner: skew-by-hand }
services:
  ackify-migrate:
    image: ${RELEASE}
    labels: *label
    environment:
      ACKIFY_DB_DSN: "postgres://postgres:test@ackify-db:5432/ackify?sslmode=disable"
      ACKIFY_APP_PASSWORD: ackify
    depends_on: { ackify-db: { condition: service_healthy } }
    command: ["/app/migrate", "up"]
    entrypoint: []
    restart: "no"
  ackify-ce:
    image: ${WRAPPED}
    labels: *label
    command: ["python", "/wrapper.py", "serve"]
    environment: { DATABASE_URL: "postgres://ackify_app:ackify@ackify-db:5432/ackify" }
    depends_on:
      ackify-migrate: { condition: service_completed_successfully }
      ackify-db: { condition: service_healthy }
  ackify-db:
    image: postgres:18@${POSTGRES}
    labels: *label
    environment: { POSTGRES_PASSWORD: test, POSTGRES_DB: ackify }
    healthcheck: { test: ["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "postgres"], interval: 1s, retries: 60 }
networks: { default: { internal: true, labels: *label } }
YAML
POSTGRES=$(sed -n '/const POSTGRES/,/;/p' src/run/session.rs | grep -o 'sha256:[0-9a-f]*'); export POSTGRES
version() { RELEASE=$(image "$1"); WRAPPED=skew-by-hand-ackify-${1##*.}; export RELEASE WRAPPED; }
client() { # mode: one request per line, or `loop` to keep adding signers until the container stops
  compose exec -T ackify-ce python - "$@" <<'PY'
import json, sys, time, urllib.request, urllib.error
def add(email, method="POST", path="/users/me/documents/plan/signers"):
    body = json.dumps({"email": email, "name": "N"}).encode() if email else None
    r = urllib.request.Request("http://127.0.0.1:8080/api/v1" + path, body, {"X-Test-User": "owner@example.test"}, method=method)
    try:
        with urllib.request.urlopen(r, timeout=5) as a: return a.status, json.loads(a.read())
    except urllib.error.HTTPError as e: return e.code, json.loads(e.read())
for _ in range(200):
    try: add(None, "GET", "/documents/find-or-create?doc=plan"); break
    except OSError: time.sleep(0.1)
if sys.argv[1] == "loop":
    n = 0
    while True:
        n += 1
        again = add("Dana.Reed@Example.test")[0]
        new = add(f"Signer.{n}@Example.test")[0]
        print(f"{time.time():.2f} again {again} new {new} Signer.{n}@Example.test", flush=True)
for email in sys.argv[1:]:
    print("  ", email, "->", *add(email))
PY
}
emails() { compose exec -T ackify-db psql -U postgres -d ackify -tAc "SELECT count(*) FILTER (WHERE email = lower(email)) || ' in lower case, ' || count(*) FILTER (WHERE email <> lower(email)) || ' with capitals' FROM expected_signers"; }

echo "commit $(git rev-parse --short HEAD), $(date --iso-8601=seconds)"
version 1.3.11; compose up --detach --wait ackify-ce >/dev/null 2>&1 || compose up --detach >/dev/null 2>&1
echo "1.3.11 is running"; client Dana.Reed@Example.test
client loop > "$work/loop.txt" 2>/dev/null &
loop=$!
sleep 3 # some rounds before the update
version 1.3.12
if [ "$mode" = rolling ]; then
  echo "migration of 1.3.12, while 1.3.11 still runs"
  compose run --rm --no-deps ackify-migrate >/dev/null 2>&1
  sleep 2
fi
echo "docker compose up -d, with the image of 1.3.12"
compose up --detach >/dev/null 2>&1
wait "$loop" || true
old=$(docker events --since 5m --until 1s --filter "label=com.docker.compose.project=$name" --format '{{.Time}} {{.TimeNano}} {{.Action}} {{index .Actor.Attributes "com.docker.compose.service"}}' | grep -E ' (die|start) ' | tail -4)
echo "$old" | awk '{printf "   %.2f %s %s\n", $2/1e9, $3, $4}'
first=$(grep -m1 'again 500' "$work/loop.txt" || true)
echo "the client, before the first error: $(grep -c 'again 201' "$work/loop.txt" || true) rounds; after it: $(grep -c 'again 500' "$work/loop.txt" || true) rounds"
echo "   first error: ${first:-none}"
echo "   last round:  $(tail -1 "$work/loop.txt")"
grep 'again 500' "$work/loop.txt" | grep -c 'new 201' | sed 's/^/   new signers accepted after the first error: /' || true
echo "expected_signers after the update: $(emails)"
left=$(compose exec -T ackify-db psql -U postgres -d ackify -tAc "SELECT email FROM expected_signers WHERE email <> lower(email) ORDER BY id LIMIT 1")
if [ -z "$left" ]; then echo "no address with capitals was left behind"; exit; fi
echo "only 1.3.12 is running now. Adding the same person, as left behind, in lower case, and in a control:"
client "$left" "${left,,}" "Signer.1@Example.test" "Somebody.New@Example.test"
compose logs ackify-db 2>&1 | grep 'duplicate key' | tail -1 | cut -c1-220
echo "running lower-case normalisation again by hand:"
compose exec -T ackify-db psql -U postgres -d ackify -c "UPDATE expected_signers SET email = lower(email) WHERE email <> lower(email)"
client "$left"
