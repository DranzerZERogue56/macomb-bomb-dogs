//! Background jobs (design C11). Workers on any number of servers claim jobs
//! with FOR UPDATE SKIP LOCKED, so no job is ever taken twice at once.
use domain::ids::JobId;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub const SEND_CONFIRM_LINK: &str = "send_confirm_link";
pub const SEND_GUARDIAN_LINK: &str = "send_guardian_link";
pub const NOTIFY_CONTACT: &str = "notify_contact";
pub const SEND_ACCOUNT_LINK: &str = "send_account_link";
pub const SEND_RECEIPT: &str = "send_receipt";
pub const NOTIFY_LEAGUE: &str = "notify_league";
pub const REFUND_ORDER: &str = "refund_order";
pub const NOTIFY_GAME_CHANGE: &str = "notify_game_change";
pub const REFUND_GAME_TICKETS: &str = "refund_game_tickets";
pub const NOTIFY_OFFER: &str = "notify_offer";
pub const NOTIFY_OFFER_GUARDIAN: &str = "notify_offer_guardian";
pub const NOTIFY_MOVE: &str = "notify_move";
pub const NOTIFY_ADDED: &str = "notify_added";
pub const NOTIFY_ADMINS: &str = "notify_admins";
pub const SEND_GAME_REMINDER: &str = "send_game_reminder";
pub const SEND_ANNOUNCEMENT: &str = "send_announcement";
pub const PROCESS_UPLOAD: &str = "process_upload";

/// Adds a job inside the caller's transaction, so the job exists only if the
/// work that needs it was saved.
pub async fn enqueue(
    conn: &mut PgConnection,
    kind: &str,
    payload: &serde_json::Value,
) -> Result<JobId, sqlx::Error> {
    let id = JobId::new();
    sqlx::query!(
        "INSERT INTO jobs (id, kind, payload) VALUES ($1, $2, $3)",
        id.uuid(),
        kind,
        payload,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone)]
pub struct ClaimedJob {
    pub id: Uuid,
    pub kind: String,
    pub payload: serde_json::Value,
    pub attempts: i32,
}

pub async fn claim(pool: &PgPool, max: i64) -> Result<Vec<ClaimedJob>, sqlx::Error> {
    sqlx::query_as!(
        ClaimedJob,
        "UPDATE jobs SET status = 'running', locked_at = now(), attempts = attempts + 1
         WHERE id IN (
           SELECT id FROM jobs
           WHERE status = 'queued' AND run_after <= now()
           ORDER BY run_after
           FOR UPDATE SKIP LOCKED
           LIMIT $1)
         RETURNING id, kind, payload, attempts",
        max,
    )
    .fetch_all(pool)
    .await
}

pub async fn complete(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE jobs SET status = 'done', locked_at = NULL WHERE id = $1 AND status = 'running'",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Puts a failed job back with a delay, or marks it failed after its last attempt.
pub async fn fail(
    pool: &PgPool,
    id: Uuid,
    error: &str,
    retry_in_secs: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE jobs SET
           status = CASE WHEN attempts >= max_attempts THEN 'failed'::job_status ELSE 'queued'::job_status END,
           run_after = now() + ($3::int * interval '1 second'),
           locked_at = NULL,
           last_error = left($2, 500)
         WHERE id = $1 AND status = 'running'",
        id,
        error,
        retry_in_secs,
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Jobs whose server died mid-way go back in the queue after 5 minutes.
pub async fn requeue_stale(pool: &PgPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query!(
        "UPDATE jobs SET
           status = CASE WHEN attempts >= max_attempts THEN 'failed'::job_status ELSE 'queued'::job_status END,
           locked_at = NULL
         WHERE status = 'running' AND locked_at < now() - interval '5 minutes'"
    )
    .execute(pool)
    .await?
    .rows_affected())
}
