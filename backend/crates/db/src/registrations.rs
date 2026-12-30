//! Sign-ups (design §6, §6a, §6b).
use domain::ids::{PersonId, ProgramId, RegistrationId, SignatureId};
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

pub struct NewRegistration<'a> {
    pub id: RegistrationId,
    pub program_id: ProgramId,
    pub email: &'a str,
    pub full_name: &'a str,
    pub phone: &'a str,
    pub date_of_birth: Date,
    pub is_minor: bool,
    pub emergency_name: &'a str,
    pub emergency_phone: &'a str,
    pub fee_cents: i64,
}

/// One active registration per email per program (design C7b). Returns false
/// when one already exists; nothing about it is revealed or changed.
pub async fn insert(conn: &mut PgConnection, r: &NewRegistration<'_>) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO registrations (id, program_id, status, email, full_name, phone, date_of_birth,
                                    is_minor, emergency_name, emergency_phone, fee_cents, expires_at)
         VALUES ($1, $2, 'unconfirmed', $3, $4, $5, $6, $7, $8, $9, $10, now() + interval '24 hours')
         ON CONFLICT (program_id, email)
           WHERE status IN ('unconfirmed', 'awaiting_guardian', 'pending_payment', 'confirmed')
         DO NOTHING",
        r.id.uuid(),
        r.program_id.uuid(),
        r.email,
        r.full_name,
        r.phone,
        r.date_of_birth,
        r.is_minor,
        r.emergency_name,
        r.emergency_phone,
        r.fee_cents,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(done == 1)
}

pub async fn mark_took_spot(
    conn: &mut PgConnection,
    id: RegistrationId,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE registrations SET took_spot = true WHERE id = $1",
        id.uuid()
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn insert_guardian(
    conn: &mut PgConnection,
    registration: RegistrationId,
    full_name: &str,
    email: &str,
    phone: &str,
    relationship: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO registration_guardians (registration_id, full_name, email, phone, relationship)
         VALUES ($1, $2, $3, $4, ($5::text)::guardian_relationship)",
        registration.uuid(),
        full_name,
        email,
        phone,
        relationship,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub struct NewSignature<'a> {
    pub registration_id: RegistrationId,
    pub document_id: Uuid,
    pub document_sha256: &'a [u8],
    pub signer_role: &'a str,
    pub typed_name: &'a str,
    pub signer_email: &'a str,
    pub ip: &'a str,
    pub user_agent: &'a str,
}

/// Saves the proof of one signature (design F2). Add-only.
pub async fn insert_signature(
    conn: &mut PgConnection,
    s: &NewSignature<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO signatures (id, registration_id, document_id, document_sha256, signer_role,
                                 typed_name, signer_email, consent_to_esign, ip, user_agent)
         VALUES ($1, $2, $3, $4, ($5::text)::signer_role, $6, $7, true, ($8::text)::inet, $9)",
        SignatureId::new().uuid(),
        s.registration_id.uuid(),
        s.document_id,
        s.document_sha256,
        s.signer_role,
        s.typed_name,
        s.signer_email,
        s.ip,
        s.user_agent,
    )
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone)]
pub struct Registration {
    pub id: Uuid,
    pub program_id: Uuid,
    pub program_name: String,
    pub status: String,
    pub email: String,
    pub full_name: String,
    pub phone: String,
    pub date_of_birth: Date,
    pub is_minor: bool,
    pub fee_cents: i64,
}

/// Loads and locks a registration for the rest of the transaction.
pub async fn lock(
    conn: &mut PgConnection,
    id: RegistrationId,
) -> Result<Option<Registration>, sqlx::Error> {
    sqlx::query_as!(
        Registration,
        r#"SELECT r.id, r.program_id, p.name AS program_name, r.status::text AS "status!", r.email,
                  r.full_name, r.phone, r.date_of_birth, r.is_minor, r.fee_cents
           FROM registrations r JOIN programs p ON p.id = r.program_id
           WHERE r.id = $1
           FOR UPDATE OF r"#,
        id.uuid(),
    )
    .fetch_optional(conn)
    .await
}

/// Moves status only if it's still `from` (design C9). `expires_in_secs` sets
/// a new deadline for waiting statuses; None clears it.
pub async fn move_status(
    conn: &mut PgConnection,
    id: RegistrationId,
    from: &str,
    to: &str,
    expires_in_secs: Option<i32>,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE registrations
         SET status = ($3::text)::registration_status,
             expires_at = CASE WHEN $4::int IS NULL THEN NULL ELSE now() + ($4::int * interval '1 second') END
         WHERE id = $1 AND status = ($2::text)::registration_status",
        id.uuid(),
        from,
        to,
        expires_in_secs,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Creates or refreshes a person once their email is proven theirs (they
/// clicked our link), then links the registration to them.
pub async fn confirm_person(
    conn: &mut PgConnection,
    r: &Registration,
) -> Result<Option<PersonId>, sqlx::Error> {
    // A different birth date for a known player is refused, not saved: it
    // decides who needs a parent's permission.
    let known = sqlx::query_scalar!(
        r#"SELECT date_of_birth AS "date_of_birth!" FROM people WHERE email = $1 FOR UPDATE"#,
        r.email
    )
    .fetch_optional(&mut *conn)
    .await?;
    if known.is_some_and(|d| d != r.date_of_birth) {
        return Ok(None);
    }
    let person = sqlx::query_scalar!(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, $3, $4, $5, now())
         ON CONFLICT (email) DO UPDATE SET
           full_name = EXCLUDED.full_name, phone = EXCLUDED.phone,
           date_of_birth = EXCLUDED.date_of_birth, email_verified_at = now()
         RETURNING id",
        PersonId::new().uuid(),
        r.email,
        r.full_name,
        r.phone,
        r.date_of_birth,
    )
    .fetch_one(&mut *conn)
    .await?;
    sqlx::query!(
        "UPDATE registrations SET person_id = $2 WHERE id = $1",
        r.id,
        person
    )
    .execute(conn)
    .await?;
    Ok(Some(PersonId::from_uuid(person)))
}

#[derive(Debug, Clone)]
pub struct Guardian {
    pub full_name: String,
    pub email: String,
    pub consented: bool,
}

pub async fn guardian(
    conn: &mut PgConnection,
    id: RegistrationId,
) -> Result<Option<Guardian>, sqlx::Error> {
    sqlx::query_as!(
        Guardian,
        r#"SELECT full_name, email, (consented_at IS NOT NULL) AS "consented!"
           FROM registration_guardians WHERE registration_id = $1"#,
        id.uuid(),
    )
    .fetch_optional(conn)
    .await
}

pub async fn mark_guardian_consented(
    conn: &mut PgConnection,
    id: RegistrationId,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE registration_guardians SET consented_at = now()
         WHERE registration_id = $1 AND consented_at IS NULL",
        id.uuid(),
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

#[derive(Debug, Clone)]
pub struct Expired {
    pub id: Uuid,
    pub program_id: Uuid,
    pub took_spot: bool,
}

/// Expires waiting registrations past their deadline. Each moves exactly once,
/// so its spot comes back exactly once (design C8).
pub async fn expire_due(conn: &mut PgConnection, max: i64) -> Result<Vec<Expired>, sqlx::Error> {
    sqlx::query_as!(
        Expired,
        "UPDATE registrations SET status = 'expired', expires_at = NULL
         WHERE id IN (
           SELECT id FROM registrations
           WHERE status IN ('unconfirmed', 'awaiting_guardian') AND expires_at < now()
           ORDER BY expires_at
           FOR UPDATE SKIP LOCKED
           LIMIT $1)
         RETURNING id, program_id, took_spot",
        max,
    )
    .fetch_all(conn)
    .await
}

/// Blanks the personal details of sign-ups left unfinished this many days.
pub async fn erase_unfinished(pool: &sqlx::PgPool, days: i32) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT lba_erase_unfinished($1) AS "n!""#, days)
        .fetch_one(pool)
        .await
}
