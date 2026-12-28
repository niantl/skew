#!/usr/bin/env bash
# shellcheck disable=SC2034,SC2046,SC2086,SC2155
# Does Docker get faster in parallel, and what would a read-only, reusable container cost?
L="--label dev.skew.owner=skew-profile"; I=python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7
ms() { local s=$(date +%s%N); "$@" >/dev/null 2>&1; echo $(( ($(date +%s%N)-s)/1000000 )); }
par() { local n=$1; shift; for i in $(seq $n); do "$@" >/dev/null 2>&1 & done; wait; }
docker network create --internal $L skewprof >/dev/null
for n in 1 4 8; do echo "run+keep x$n at once: $(ms par $n docker run $L --network skewprof $I true) ms"; done
docker run -d $L --name skewprof-r --network skewprof --read-only --ipc none --user 65534 --memory 128m --security-opt no-new-privileges $I sleep 3600 >/dev/null
for n in 1 2 4 8; do echo "exec python x$n at once: $(ms par $n docker exec skewprof-r python -c pass) ms"; done
docker exec -d skewprof-r sleep 500; docker exec -d skewprof-r sleep 500
W='kill -9 -1; for p in /proc/[0-9]*; do echo "$p $(cat $p/comm 2>/dev/null)"; done; ls -AR /dev; cat /proc/sysvipc/*'
for i in 1 2 3 4; do echo "wipe: $(ms docker exec --user 0 skewprof-r sh -c "$W") ms"; done
docker exec --user 0 skewprof-r sh -c "$W" | tr '\n' ' '; echo
for d in / /tmp /dev /dev/shm /dev/mqueue /run; do docker exec skewprof-r sh -c "touch $d/x" 2>&1 | tail -1 | cut -c1-90; done; echo "as root:"; for d in / /dev /dev/mqueue; do docker exec --user 0 skewprof-r sh -c "touch $d/x && echo writable $d" 2>&1 | tail -1 | cut -c1-90; done
docker rm -f $(docker ps -aq --filter label=dev.skew.owner=skew-profile) >/dev/null; docker network rm skewprof >/dev/null
