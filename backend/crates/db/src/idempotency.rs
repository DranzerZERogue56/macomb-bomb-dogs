//! Double-click and retry protection (design C10).
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug)]
pub enum Claim {
    /// First time: do the work, then call `finish` (or `release` on a retryable failure).
    New,
    /// Already done: send back the stored reply.
    Replay {
        status: u16,
        body: serde_json::Value,
    },
    /// Another copy of this request is running right now.
    InProgress,
    /// Same key, different request body.
    Mismatch,
}

/// Saves "in progress" in its own short step, BEFORE the real work, so a
/// repeat sees it straight away. A key stuck for over 60 s may be taken over.
pub async fn claim(
    pool: &PgPool,
    owner: &str,
    route: &str,
    key: Uuid,
    request_sha256: &[u8],
) -> Result<Claim, sqlx::Error> {
    let inserted = sqlx::query!(
        "INSERT INTO idempotency_keys (owner, route, key, request_sha256, status)
         VALUES ($1, $2, $3, $4, 'in_progress')
         ON CONFLICT (owner, route, key) DO NOTHING",
        owner,
        route,
        key,
        request_sha256,
    )
    .execute(pool)
    .await?
    .rows_affected();
    if inserted == 1 {
        return Ok(Claim::New);
    }
    let taken_over = sqlx::query!(
        "UPDATE idempotency_keys SET updated_at = now()
         WHERE owner = $1 AND route = $2 AND key = $3 AND request_sha256 = $4
           AND status = 'in_progress' AND updated_at < now() - interval '60 seconds'",
        owner,
        route,
        key,
        request_sha256,
    )
    .execute(pool)
    .await?
    .rows_affected();
    if taken_over == 1 {
        return Ok(Claim::New);
    }
    let row = sqlx::query!(
        "SELECT request_sha256, status, response_status, response_body
         FROM idempotency_keys WHERE owner = $1 AND route = $2 AND key = $3",
        owner,
        route,
        key,
    )
    .fetch_optional(pool)
    .await?;
    let Some(row) = row else {
        // Released between our two steps: treat as busy; the client retries.
        return Ok(Claim::InProgress);
    };
    if row.request_sha256 != request_sha256 {
        return Ok(Claim::Mismatch);
    }
    match (row.status.as_str(), row.response_status, row.response_body) {
        ("done", Some(status), Some(body)) => Ok(Claim::Replay {
            status: u16::try_from(status).unwrap_or(500),
            body,
        }),
        _ => Ok(Claim::InProgress),
    }
}

/// Stores the final reply so repeats get the same answer.
pub async fn finish(
    pool: &PgPool,
    owner: &str,
    route: &str,
    key: Uuid,
    status: u16,
    body: &serde_json::Value,
) -> Result<(), sqlx::Error> {
    let status = i16::try_from(status).unwrap_or(500);
    sqlx::query!(
        "UPDATE idempotency_keys SET status = 'done', response_status = $4, response_body = $5
         WHERE owner = $1 AND route = $2 AND key = $3",
        owner,
        route,
        key,
        status,
        body,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Forgets the key after a failure worth retrying (busy, server error).
pub async fn release(
    pool: &PgPool,
    owner: &str,
    route: &str,
    key: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM idempotency_keys WHERE owner = $1 AND route = $2 AND key = $3 AND status = 'in_progress'",
        owner,
        route,
        key,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Keys expire after 24 hours.
pub async fn delete_old(pool: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query!("DELETE FROM idempotency_keys WHERE created_at < now() - interval '24 hours'")
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
