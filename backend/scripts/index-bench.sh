#!/bin/sh
# Compares query times with and without migration 0020's indexes, in a
# throwaway database. Needs the dev database running (docker compose up -d db).
set -eu
cd "$(dirname "$0")/.."
psql() { docker compose exec -T db psql -U postgres -v ON_ERROR_STOP=1 "$@"; }
psql -d postgres -qc 'DROP DATABASE IF EXISTS lba_bench' -c 'CREATE DATABASE lba_bench OWNER lba_migrate'
trap 'psql -d postgres -qc "DROP DATABASE IF EXISTS lba_bench"' EXIT
psql -d lba_bench -qc 'GRANT CREATE, USAGE ON SCHEMA public TO lba_migrate'
for f in $(ls migrations/*.sql | grep -v '/0020_'); do
  { echo 'SET ROLE lba_migrate;'; cat "$f"; } | psql -d lba_bench -q >/dev/null
done
psql -d lba_bench -q < scripts/index-bench.sql
echo "######## BEFORE"
psql -d lba_bench < scripts/index-queries.sql
psql -d lba_bench -q < migrations/0020_indexes.sql
psql -d lba_bench -qc 'VACUUM ANALYZE'
echo "######## AFTER"
psql -d lba_bench < scripts/index-queries.sql
