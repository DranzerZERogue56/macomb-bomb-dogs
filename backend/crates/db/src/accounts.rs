//! Accounts, sessions, two-step login and recovery codes (design §9).
//! Secrets are never stored as-is: session IDs, links and recovery codes are
//! stored as SHA-256 fingerprints, passwords as Argon2id hashes, and
//! authenticator secrets encrypted.
use domain::ids::{AccountId, AccountLinkId, RecoveryCodeId};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

pub const VERIFY_ACCOUNT: &str = "verify_account";
pub const RESET_PASSWORD: &str = "reset_password";

/// Days a session can last at most, and days it may sit unused.
pub const SESSION_MAX_DAYS: i32 = 30;
pub const SESSION_IDLE_DAYS: i32 = 7;

// ---------- accounts ----------

/// Adds an account. `None` means the email already has one (the caller must
/// not reveal that to the person signing up).
pub async fn insert(
    conn: &mut PgConnection,
    email: &str,
    password_hash: &str,
) -> Result<Option<AccountId>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "INSERT INTO accounts (id, email, password_hash) VALUES ($1, $2, $3)
         ON CONFLICT (email) DO NOTHING
         RETURNING id",
        AccountId::new().uuid(),
        email,
        password_hash,
    )
    .fetch_optional(conn)
    .await?;
    Ok(id.map(AccountId::from_uuid))
}

pub struct LoginRow {
    pub id: AccountId,
    pub password_hash: String,
    pub verified: bool,
}

pub async fn for_login(
    exec: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<LoginRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT id, password_hash, (email_verified_at IS NOT NULL) AS "verified!"
           FROM accounts WHERE email = $1"#,
        email,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| LoginRow {
        id: AccountId::from_uuid(r.id),
        password_hash: r.password_hash,
        verified: r.verified,
    }))
}

pub async fn id_for_email(
    exec: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<AccountId>, sqlx::Error> {
    let id = sqlx::query_scalar!("SELECT id FROM accounts WHERE email = $1", email)
        .fetch_optional(exec)
        .await?;
    Ok(id.map(AccountId::from_uuid))
}

pub async fn email_of(
    exec: impl PgExecutor<'_>,
    id: AccountId,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT email FROM accounts WHERE id = $1", id.uuid())
        .fetch_optional(exec)
        .await
}

/// Marks the email as confirmed and links the account to a player record
/// with the same email, if one exists.
pub async fn mark_verified(conn: &mut PgConnection, id: AccountId) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE accounts a
         SET email_verified_at = coalesce(a.email_verified_at, now()),
             person_id = coalesce(a.person_id, (SELECT p.id FROM people p WHERE p.email = a.email))
         WHERE a.id = $1",
        id.uuid(),
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn set_password(
    conn: &mut PgConnection,
    id: AccountId,
    hash: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE accounts SET password_hash = $2 WHERE id = $1",
        id.uuid(),
        hash
    )
    .execute(conn)
    .await?;
    Ok(())
}

// ---------- account links (confirm email, reset password) ----------

pub async fn create_link(
    conn: &mut PgConnection,
    purpose: &str,
    account: AccountId,
    token_sha256: &[u8],
    valid_for_secs: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO account_links (id, purpose, token_sha256, account_id, expires_at)
         VALUES ($1, ($2::text)::account_link_purpose, $3, $4, now() + ($5::int * interval '1 second'))",
        AccountLinkId::new().uuid(),
        purpose,
        token_sha256,
        account.uuid(),
        valid_for_secs,
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// Uses a link up: once, before it expires, in one statement.
pub async fn consume_link(
    conn: &mut PgConnection,
    purpose: &str,
    token_sha256: &[u8],
) -> Result<Option<AccountId>, sqlx::Error> {
    let id = sqlx::query_scalar!(
        "UPDATE account_links SET used_at = now()
         WHERE token_sha256 = $1 AND purpose = ($2::text)::account_link_purpose
           AND used_at IS NULL AND expires_at > now()
         RETURNING account_id",
        token_sha256,
        purpose,
    )
    .fetch_optional(conn)
    .await?;
    Ok(id.map(AccountId::from_uuid))
}

/// Retires every unused link of one kind, so only the newest one works.
pub async fn retire_links(
    conn: &mut PgConnection,
    account: AccountId,
    purpose: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE account_links SET used_at = now()
         WHERE account_id = $1 AND purpose = ($2::text)::account_link_purpose AND used_at IS NULL",
        account.uuid(),
        purpose,
    )
    .execute(conn)
    .await?;
    Ok(())
}

// ---------- sessions ----------

pub async fn create_session(
    conn: &mut PgConnection,
    id_sha256: &[u8],
    account: AccountId,
    csrf_token: &str,
    ip: &str,
    user_agent: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO sessions (id_sha256, account_id, csrf_token, expires_at, ip, user_agent)
         VALUES ($1, $2, $3, now() + ($4::int * interval '1 day'), ($5::text)::inet, $6)",
        id_sha256,
        account.uuid(),
        csrf_token,
        SESSION_MAX_DAYS,
        ip,
        user_agent,
    )
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct SessionRow {
    pub account_id: AccountId,
    pub email: String,
    pub verified: bool,
    pub csrf_token: String,
    pub mfa_verified_at: Option<OffsetDateTime>,
    pub mfa_enabled: bool,
    pub last_seen_at: OffsetDateTime,
}

/// Finds a live session: not past its 30 days and used in the last 7.
pub async fn session(
    exec: impl PgExecutor<'_>,
    id_sha256: &[u8],
) -> Result<Option<SessionRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT s.account_id, a.email, (a.email_verified_at IS NOT NULL) AS "verified!",
                  s.csrf_token, s.mfa_verified_at, s.last_seen_at,
                  EXISTS (SELECT 1 FROM mfa_totp m WHERE m.account_id = s.account_id AND m.enabled_at IS NOT NULL) AS "mfa_enabled!"
           FROM sessions s JOIN accounts a ON a.id = s.account_id
           WHERE s.id_sha256 = $1 AND s.expires_at > now()
             AND s.last_seen_at > now() - ($2::int * interval '1 day')"#,
        id_sha256,
        SESSION_IDLE_DAYS,
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| SessionRow {
        account_id: AccountId::from_uuid(r.account_id),
        email: r.email,
        verified: r.verified,
        csrf_token: r.csrf_token,
        mfa_verified_at: r.mfa_verified_at,
        mfa_enabled: r.mfa_enabled,
        last_seen_at: r.last_seen_at,
    }))
}

pub async fn touch_session(exec: impl PgExecutor<'_>, id_sha256: &[u8]) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE sessions SET last_seen_at = now() WHERE id_sha256 = $1",
        id_sha256
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Gives the session a new ID and a new form token, and records that the
/// two-step check was passed (so an ID seen before the check is useless after it).
pub async fn rotate_after_mfa(
    conn: &mut PgConnection,
    old_sha256: &[u8],
    new_sha256: &[u8],
    new_csrf: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE sessions SET id_sha256 = $2, csrf_token = $3, mfa_verified_at = now(), last_seen_at = now()
         WHERE id_sha256 = $1 AND expires_at > now()",
        old_sha256,
        new_sha256,
        new_csrf,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn delete_session(
    exec: impl PgExecutor<'_>,
    id_sha256: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM sessions WHERE id_sha256 = $1", id_sha256)
        .execute(exec)
        .await?;
    Ok(())
}

pub async fn delete_all_sessions(
    conn: &mut PgConnection,
    account: AccountId,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!("DELETE FROM sessions WHERE account_id = $1", account.uuid())
        .execute(conn)
        .await?;
    Ok(done.rows_affected())
}

pub async fn delete_expired_sessions(exec: impl PgExecutor<'_>) -> Result<u64, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM sessions WHERE expires_at < now() OR last_seen_at < now() - ($1::int * interval '1 day')",
        SESSION_IDLE_DAYS,
    )
    .execute(exec)
    .await?;
    Ok(done.rows_affected())
}

// ---------- two-step login (authenticator app) ----------

/// Saves a new, not-yet-confirmed authenticator secret. Refuses to replace
/// one that is already switched on.
pub async fn save_pending_totp(
    conn: &mut PgConnection,
    account: AccountId,
    ciphertext: &[u8],
    nonce: &[u8],
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO mfa_totp (account_id, secret_ciphertext, secret_nonce) VALUES ($1, $2, $3)
         ON CONFLICT (account_id) DO UPDATE
           SET secret_ciphertext = EXCLUDED.secret_ciphertext, secret_nonce = EXCLUDED.secret_nonce, last_used_step = 0
           WHERE mfa_totp.enabled_at IS NULL",
        account.uuid(),
        ciphertext,
        nonce,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub struct TotpRow {
    pub ciphertext: Vec<u8>,
    pub nonce: Vec<u8>,
    pub enabled: bool,
}

pub async fn totp(
    exec: impl PgExecutor<'_>,
    account: AccountId,
) -> Result<Option<TotpRow>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT secret_ciphertext, secret_nonce, (enabled_at IS NOT NULL) AS "enabled!"
           FROM mfa_totp WHERE account_id = $1"#,
        account.uuid(),
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| TotpRow {
        ciphertext: r.secret_ciphertext,
        nonce: r.secret_nonce,
        enabled: r.enabled,
    }))
}

/// Accepts a code's time step only if it is newer than the last one used, in
/// one statement: the same code can never work twice, even at the same moment.
/// `enable` also switches two-step login on.
pub async fn use_totp_step(
    conn: &mut PgConnection,
    account: AccountId,
    step: i64,
    enable: bool,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE mfa_totp SET last_used_step = $2,
                enabled_at = CASE WHEN $3 THEN coalesce(enabled_at, now()) ELSE enabled_at END
         WHERE account_id = $1 AND last_used_step < $2 AND (enabled_at IS NOT NULL OR $3)",
        account.uuid(),
        step,
        enable,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Replaces the recovery codes: old unused ones stop working.
pub async fn replace_recovery_codes(
    conn: &mut PgConnection,
    account: AccountId,
    code_hashes: &[Vec<u8>],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE recovery_codes SET used_at = now() WHERE account_id = $1 AND used_at IS NULL",
        account.uuid(),
    )
    .execute(&mut *conn)
    .await?;
    for hash in code_hashes {
        sqlx::query!(
            "INSERT INTO recovery_codes (id, account_id, code_sha256) VALUES ($1, $2, $3)",
            RecoveryCodeId::new().uuid(),
            account.uuid(),
            hash.as_slice(),
        )
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Uses a recovery code up, once.
pub async fn use_recovery_code(
    conn: &mut PgConnection,
    account: AccountId,
    code_sha256: &[u8],
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE recovery_codes SET used_at = now()
         WHERE account_id = $1 AND code_sha256 = $2 AND used_at IS NULL",
        account.uuid(),
        code_sha256,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub async fn recovery_codes_left(
    exec: impl PgExecutor<'_>,
    account: AccountId,
) -> Result<i64, sqlx::Error> {
    let n = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM recovery_codes WHERE account_id = $1 AND used_at IS NULL"#,
        account.uuid(),
    )
    .fetch_one(exec)
    .await?;
    Ok(n)
}

// ---------- admin roles ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct RoleRow {
    pub id: Uuid,
    pub role: String,
    pub team_id: Option<Uuid>,
    pub team_slug: Option<String>,
    pub team_name: Option<String>,
    /// The account is an IT admin (design §13o); the same on every row.
    pub it_admin: bool,
}

pub async fn roles(
    exec: impl PgExecutor<'_>,
    account: AccountId,
) -> Result<Vec<RoleRow>, sqlx::Error> {
    sqlx::query_as!(
        RoleRow,
        r#"SELECT r.id, r.role::text AS "role!", r.team_id, t.slug AS "team_slug?", t.name AS "team_name?",
                  EXISTS (SELECT 1 FROM it_admins i WHERE i.account_id = r.account_id) AS "it_admin!"
           FROM account_roles r LEFT JOIN teams t ON t.id = r.team_id
           WHERE r.account_id = $1
           ORDER BY r.role DESC, t.name
           LIMIT 100"#,
        account.uuid(),
    )
    .fetch_all(exec)
    .await
}

pub async fn password_hash(
    exec: impl sqlx::PgExecutor<'_>,
    id: AccountId,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT password_hash FROM accounts WHERE id = $1",
        id.uuid()
    )
    .fetch_optional(exec)
    .await
}
