use domain::ids::ProgramId;
use sqlx::PgConnection;
use time::Date;

#[derive(Debug, Clone)]
pub struct SignupProgram {
    pub id: ProgramId,
    pub name: String,
    pub starts_on: Date,
    pub fee_cents: i64,
}

/// The program, but only if sign-ups are open right now.
pub async fn open_for_signup(
    conn: &mut PgConnection,
    id: ProgramId,
) -> Result<Option<SignupProgram>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT id, name, starts_on, fee_cents FROM programs
         WHERE id = $1 AND status = 'open'
           AND now() >= registration_opens_at AND now() < registration_closes_at",
        id.uuid(),
    )
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|r| SignupProgram {
        id: ProgramId::from_uuid(r.id),
        name: r.name,
        starts_on: r.starts_on,
        fee_cents: r.fee_cents,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    /// A spot was taken. `counted` is false for programs without a cap.
    Taken {
        counted: bool,
    },
    Full,
}

/// Takes one spot in a single statement (design C7a): never below zero.
pub async fn take_spot(conn: &mut PgConnection, id: ProgramId) -> Result<Spot, sqlx::Error> {
    let counted = sqlx::query_scalar!(
        r#"UPDATE programs SET spots_left = spots_left - 1
           WHERE id = $1 AND (spots_left IS NULL OR spots_left >= 1)
           RETURNING (capacity IS NOT NULL) AS "counted!""#,
        id.uuid(),
    )
    .fetch_optional(conn)
    .await?;
    Ok(match counted {
        Some(counted) => Spot::Taken { counted },
        None => Spot::Full,
    })
}

/// Gives one spot back. Callers only do this after a status change that can
/// happen once, so each spot comes back exactly once (design C8).
pub async fn return_spot(conn: &mut PgConnection, id: ProgramId) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE programs SET spots_left = spots_left + 1
         WHERE id = $1 AND spots_left IS NOT NULL AND spots_left < capacity",
        id.uuid(),
    )
    .execute(conn)
    .await?;
    Ok(())
}
