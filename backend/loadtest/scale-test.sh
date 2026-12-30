#!/bin/sh
# Proves three servers behind the load balancer behave as one site (design §21):
# all of them take requests, one can be stopped mid-rush without a failure,
# an upload handled by any of them is served by all, and visitors can't fake
# their address. Builds everything, checks, then removes it all again.
set -eu
cd "$(dirname "$0")/.."
export MSYS_NO_PATHCONV=1
dc() { docker compose -f compose.load.yml "$@"; }
sql() { dc exec -T db psql -U postgres -d lba -qtA -v ON_ERROR_STOP=1 -c "$1"; }
k6() { dc run --rm -T "$@" 2>&1; }
out="$(mktemp)"
trap 'dc --profile tools down -v --remove-orphans >/dev/null 2>&1 || true; rm -f "$out"' EXIT
fail=0
check() { if [ "$2" = yes ]; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

dc build migrate >/dev/null
dc up -d --scale server=3 lb >/dev/null 2>&1
sleep 5

k6 k6 run /scripts/scale.js >"$out"
line="$(grep -o 'RESULT servers [0-9 ]*' "$out" || true)"
check "all three servers answer (${line#RESULT servers })" "$(echo "$line" | grep -q '^RESULT servers 3 ' && echo yes || echo no)"
sent="$(grep -o 'RESULT sent [0-9]*' "$out" || true)"
addresses="$(sql "SELECT count(DISTINCT subject_hash) FROM rate_limit_hits WHERE bucket = 'contact-ip'")"
check "faked visitor addresses ignored (5 messages, $addresses address)" "$([ "$sent" = 'RESULT sent 5' ] && [ "$addresses" = 1 ] && echo yes || echo no)"

# One document, queued as the site would queue it; whichever server's worker
# takes it, every server must be able to hand it out.
sql "INSERT INTO uploads (id, kind, data, content_type, label, uploaded_by)
     VALUES ('01999999-0000-7000-8000-0000000000bb', 'pdf', convert_to('%PDF-1.4 scale test %%EOF', 'UTF8'),
             'application/pdf', 'Scale test', '01999999-0000-7000-8000-0000000000aa');
     INSERT INTO jobs (id, kind, payload)
     VALUES (gen_random_uuid(), 'process_upload', '{\"upload_id\":\"01999999-0000-7000-8000-0000000000bb\"}')"
key=""
for _ in 1 2 3 4 5 6 7 8 9 10 11 12; do
  key="$(sql "SELECT storage_key FROM team_files LIMIT 1")"
  [ -n "$key" ] && break
  sleep 1
done
good=0
for s in $(dc ps -q server); do
  ip="$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$s")"
  dc exec -T lb wget -q -O /dev/null "http://$ip:8080/media/$key" && good=$((good + 1))
done
check "an upload is served by every server ($good of 3)" "$([ "$good" = 3 ] && echo yes || echo no)"

# 1,000 visitors; stop one server in the middle, then bring it back.
k6 -e VUS=1000 -e DURATION=45s k6 run /scripts/load.js >"$out" &
load=$!
sleep 25
victim="$(dc ps -q server | head -1)"
docker stop "$victim" >/dev/null
sleep 12
docker start "$victim" >/dev/null
rc=0; wait "$load" || rc=$?
failed="$(grep -E 'http_req_failed\.' "$out" | sed 's/^ *http_req_failed[.]*: *//')"
check "almost no failures while a server stopped and came back ($failed)" "$([ "$rc" = 0 ] && echo "$failed" | grep -q '^0\.00%' && echo yes || echo no)"
exit $fail
