#!/usr/bin/env bash
# Two server containers behind a load balancer, one database (design §15).
# Starts everything, runs the check, then removes it all again.
set -euo pipefail
cd "$(dirname "$0")/.."
f=compose.two-servers.yml
cleanup() { docker compose -f "$f" down -v --remove-orphans >/dev/null 2>&1 || true; }
trap cleanup EXIT
docker compose -f "$f" up -d --build --wait lb
docker compose -f "$f" run --rm --no-deps tester
