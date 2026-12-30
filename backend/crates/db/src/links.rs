//! Single-use email links (design U6). Only the token's SHA-256 fingerprint is stored.
use domain::ids::{LinkId, RegistrationId};
use sqlx::{PgConnection, PgExecutor};

pub const CONFIRM_REGISTRATION: &str = "confirm_registration";
pub const GUARDIAN_CONSENT: &str = "guardian_consent";

pub async fn create(
    conn: &mut PgConnection,
    purpose: &str,
    registration: RegistrationId,
    token_sha256: &[u8],
    valid_for_secs: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO email_links (id, purpose, token_sha256, registration_id, expires_at)
         VALUES ($1, ($2::text)::link_purpose, $3, $4, now() + ($5::int * interval '1 second'))",
        LinkId::new().uuid(),
        purpose,
        token_sha256,
        registration.uuid(),
        valid_for_secs,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Uses a link up: works once, only before it expires. One statement, so two
/// clicks at the same moment can't both succeed.
pub async fn consume(
    conn: &mut PgConnection,
    purpose: &str,
    token_sha256: &[u8],
) -> Result<Option<RegistrationId>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "UPDATE email_links SET used_at = now()
         WHERE token_sha256 = $1 AND purpose = ($2::text)::link_purpose
           AND used_at IS NULL AND expires_at > now()
         RETURNING registration_id",
        token_sha256,
        purpose,
    )
    .fetch_optional(conn)
    .await?;
    Ok(id.map(RegistrationId::from_uuid))
}

/// Looks at a link without using it up (for showing the guardian page).
pub async fn peek(
    exec: impl PgExecutor<'_>,
    purpose: &str,
    token_sha256: &[u8],
) -> Result<Option<RegistrationId>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "SELECT registration_id FROM email_links
         WHERE token_sha256 = $1 AND purpose = ($2::text)::link_purpose
           AND used_at IS NULL AND expires_at > now()",
        token_sha256,
        purpose,
    )
    .fetch_optional(exec)
    .await?;
    Ok(id.map(RegistrationId::from_uuid))
}
