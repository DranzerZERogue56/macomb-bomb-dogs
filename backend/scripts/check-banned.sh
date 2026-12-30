#!/usr/bin/env bash
# Patterns banned by the design (R1, R4, §2). Fails CI if any appear outside tests.
set -euo pipefail
cd "$(dirname "$0")/.."
fail=0
check() { # description, pattern, paths...
  local desc="$1" pat="$2"; shift 2
  if grep -rnE --include='*.rs' "$pat" "$@" | grep -v '/tests/' | grep -v '#\[cfg(test)\]'; then
    echo "::error::banned: $desc"; fail=1
  fi
}
check "SQL built from a non-literal string (R1)" 'sqlx::query(_as|_scalar)?\(\s*&|sqlx::query(_as|_scalar)?\(\s*format!|raw_sql\(' crates/domain crates/db crates/api crates/server/src
check "format! used to build SQL (R1)" 'format!\(\s*"\s*(SELECT|INSERT|UPDATE|DELETE)' crates
check "SELECT * (R4)" 'SELECT\s+\*' crates/db crates/api crates/server/src migrations
check "network or database code in the domain crate (§2)" 'use (sqlx|axum|tokio|reqwest)' crates/domain
if grep -nE '^(sqlx|axum|tokio|reqwest|tower)' crates/domain/Cargo.toml; then
  echo "::error::banned: the domain crate may not depend on network or database crates (§2)"; fail=1
fi
if grep -nE 'distroless/[a-z]+-debian(11|12)' Dockerfile; then
  echo "::error::banned: that base image no longer gets security fixes"; fail=1
fi
if grep -hE '^\s*(- )?uses: ' ../.github/workflows/*.yml | grep -vE '@[0-9a-f]{40}( |$)'; then
  echo "::error::banned: actions must be pinned to a commit, not a tag"; fail=1
fi
exit $fail
