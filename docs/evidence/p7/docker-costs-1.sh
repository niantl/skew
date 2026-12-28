#!/usr/bin/env bash
# shellcheck disable=SC2046,SC2086,SC2155
# Times ways to start one short-lived process. All containers carry this probe's own label.
L="--label dev.skew.owner=skew-profile"; I=$(docker images -q --filter label=dev.skew.owner=skew | head -1); I=python:3.13-slim-bookworm@sha256:e7eb637a371cde6969075753238611dfda78dc9eeea4b5790708ebf4f1addee7
t() { local n=$1; shift; local out=""; for i in 1 2 3 4 5; do s=$(date +%s%N); "$@" >/dev/null 2>&1 || out+="!"; e=$(date +%s%N); out+="$(( (e-s)/1000000 )) "; done; echo "$n: $out"; }
docker network create --internal $L skewprof >/dev/null
docker run -d $L --name skewprof-pause --network skewprof $I sleep 3600 >/dev/null
docker run -d $L --name skewprof-help --network skewprof $I sleep 3600 >/dev/null
t "docker version (CLI+API)" docker version
t "API ping by curl" curl -s --unix-socket /var/run/docker.sock http://d/_ping
t "exec true" docker exec skewprof-help true
t "exec python -c pass" docker exec skewprof-help python -c pass
t "diff" docker diff skewprof-help
t "run --rm network" docker run --rm $L --network skewprof $I true
t "run (keep) network" docker run $L --network skewprof $I true
t "run (keep) shared netns" docker run $L --network container:skewprof-pause $I true
t "run (keep) network none" docker run $L --network none $I true
for i in 1 2 3 4 5; do docker create $L --name skewprof-c$i --network skewprof $I sleep 100 >/dev/null; docker create $L --name skewprof-d$i --network container:skewprof-pause $I sleep 100 >/dev/null; done
st() { n=0; for i in 1 2 3 4 5; do s=$(date +%s%N); docker start skewprof-$1$i >/dev/null; e=$(date +%s%N); printf '%s ' $(( (e-s)/1000000 )); done; echo; }
printf 'start pre-created, network: '; st c; printf 'start pre-created, shared netns: '; st d
s=$(date +%s%N); for i in 1 2 3 4 5; do docker kill skewprof-c$i >/dev/null; done; e=$(date +%s%N); echo "kill, each: $(( (e-s)/5000000 ))"
s=$(date +%s%N); docker rm -f $(docker ps -aq --filter label=dev.skew.owner=skew-profile) >/dev/null; e=$(date +%s%N); echo "rm all: $(( (e-s)/1000000 ))"
docker network rm skewprof >/dev/null
