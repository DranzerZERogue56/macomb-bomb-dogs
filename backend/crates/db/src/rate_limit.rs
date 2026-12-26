//! Rate limits shared by every server, counted in Postgres (design §10).
//! Subjects (emails, IP addresses) arrive already fingerprinted.
use sqlx::PgPool;
use time::OffsetDateTime;

/// Counts one hit in the current window and says whether it's still allowed.
/// One statement, so many servers counting at once never lose a hit.
pub async fn hit(
    pool: &PgPool,
    bucket: &str,
    subject_sha256: &[u8],
    window_secs: i64,
    limit: i32,
) -> Result<bool, sqlx::Error> {
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let start = now
        .checked_sub(now.rem_euclid(window_secs.max(1)))
        .unwrap_or(now);
    let window_start =
        OffsetDateTime::from_unix_timestamp(start).unwrap_or(OffsetDateTime::UNIX_EPOCH);
    let hits = sqlx::query_scalar!(
        "INSERT INTO rate_limit_hits (bucket, subject_hash, window_start, hits) VALUES ($1, $2, $3, 1)
         ON CONFLICT (bucket, subject_hash, window_start)
         DO UPDATE SET hits = rate_limit_hits.hits + 1
         RETURNING hits",
        bucket,
        subject_sha256,
        window_start,
    )
    .fetch_one(pool)
    .await?;
    Ok(hits <= limit)
}

pub async fn delete_old(pool: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(
        sqlx::query!("DELETE FROM rate_limit_hits WHERE window_start < now() - interval '1 day'")
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
