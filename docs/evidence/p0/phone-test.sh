#!/usr/bin/env bash
# P0-T3 check 7: temporary, harmless pages for a test from a second device.
# Usage: phone-test.sh start | status | stop. Everything ends by itself after 2 hours even if stop is never run.
# "test"    is published on 127.0.0.1 only, exactly as ADR 007 proposes. A phone must NOT open it.
# "control" is published on all addresses on purpose. A phone MUST open it, or the test proves nothing.
set -uo pipefail
state=${XDG_STATE_HOME:-$HOME/.local/state}/skew-phone-test   # holds only the run ID
labels() { echo "--label dev.skew.owner=skew --label dev.skew.run=$run --label dev.skew.purpose=phone-test"; }
nginx=nginx:1.27.0-alpine
socat=alpine/socat@sha256:9377a8c05fe81402d2f68885eb417d485c02c1456b9ca6b8b60ce09064252908
ps=/mnt/c/Windows/System32/WindowsPowerShell/v1.0/powershell.exe

case ${1:-} in
  start)
    [ ! -e "$state" ] || { echo "already started; run stop first"; exit 1; }
    run=$(od -An -N4 -tx4 /dev/urandom | tr -d ' '); p=skew-$run; mkdir -p "$(dirname "$state")"; echo "$run" >"$state"
    # shellcheck disable=SC2046
    {
      docker network create $(labels) --internal -o com.docker.network.bridge.gateway_mode_ipv4=isolated "$p-internal" &&
      docker network create $(labels) "$p-edge" &&
      for kind in test control; do
        [ $kind = test ] && bind=127.0.0.1 text="SKEW TEST PAGE - a phone should NOT see this" || bind=0.0.0.0 text="SKEW CONTROL PAGE - a phone SHOULD see this"
        docker run -d $(labels) --pull never --memory 64m --name "$p-$kind-app" --network "$p-internal" --network-alias "$kind-app" "$nginx" \
          sh -c "echo '<h1>$text</h1><p>run $run</p>' >/usr/share/nginx/html/index.html; exec timeout 7200 nginx -g 'daemon off;'" &&
        docker create $(labels) --pull never --memory 64m --name "$p-$kind-fwd" --network "$p-edge" -p "$bind::8080" --entrypoint timeout "$socat" \
          7200 socat TCP-LISTEN:8080,fork,reuseaddr "TCP:$kind-app:80,connect-timeout=3" &&
        docker network connect "$p-internal" "$p-$kind-fwd" && docker start "$p-$kind-fwd" || exit 1
      done
    } >/dev/null || { echo "START FAILED; run stop"; exit 1; }
    exec "$0" status ;;
  status)
    run=$(cat "$state") || exit 1; p=skew-$run
    test_port=$(docker port "$p-test-fwd" 8080 | head -1); test_port=${test_port##*:}
    control_port=$(docker port "$p-control-fwd" 8080 | head -1); control_port=${control_port##*:}
    lan=$(timeout 15 "$ps" -NoProfile -Command '(Get-NetIPConfiguration | ? { $_.IPv4DefaultGateway } | select -First 1).IPv4Address.IPAddress' </dev/null | tr -d '\r\n')
    docker ps --filter "label=dev.skew.run=$run" --format '{{.Names}} {{.Status}} {{.Ports}}'
    echo "Windows:  test http://127.0.0.1:$test_port   control http://127.0.0.1:$control_port"
    echo "Phone:    control http://$lan:$control_port   test http://$lan:$test_port" ;;
  stop)
    run=$(cat "$state") || exit 1
    [[ $run =~ ^[0-9a-f]{8}$ ]] || { echo "bad run ID"; exit 1; }
    f=(--filter label=dev.skew.owner=skew --filter label=dev.skew.purpose=phone-test --filter "label=dev.skew.run=$run")
    docker ps -aq "${f[@]}" | xargs -r docker rm -f -v; docker network ls -q "${f[@]}" | xargs -r docker network rm
    left=$(( $(docker ps -aq "${f[@]}" | wc -l) + $(docker network ls -q "${f[@]}" | wc -l) ))
    echo "left: $left"; [ "$left" -eq 0 ] && rm -f "$state" ;;
  *) echo "usage: $0 start|status|stop" >&2; exit 2 ;;
esac
