#!/bin/sh
# Load test with 10, 100 and 1,000 visitors against N servers (default 1).
# Builds everything, runs, prints a table, then removes it all again.
#   sh loadtest/run.sh [servers]
#   LOAD_REDIS_URL= sh loadtest/run.sh     (the same without the cache)
#   LEVELS="10 100" sh loadtest/run.sh
set -eu
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
n="${1:-1}"
dc() { docker compose -f compose.load.yml "$@"; }
trap 'dc --profile tools down -v --remove-orphans >/dev/null 2>&1 || true' EXIT
dc build migrate >/dev/null
dc up -d --scale server="$n" lb >/dev/null 2>&1
sleep 5
echo "servers=$n cache=$([ -n "${LOAD_REDIS_URL-on}" ] && echo on || echo off)"
for v in ${LEVELS:-10 100 1000}; do
  echo "--- $v visitors"
  dc run --rm -T -e VUS="$v" -e DURATION="${DURATION:-45s}" -e RAMP="${RAMP:-10s}" k6 run /scripts/load.js 2>&1 \
    | grep -E "http_reqs|http_req_duration\.|http_req_duration\.\.|http_req_failed|from_cache|checks_succeeded|thresholds.*crossed" \
    | sed 's/^ */  /' || true
done
