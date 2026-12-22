//! The free agent pool and team offers (design §13f). Nobody joins a team
//! until they accept an offer; only `lba_answer_offer` puts them on a roster.
//! Team admins see and change only their own team's offers (row security);
//! players see and answer only their own.
use domain::ids::{OfferId, RosterEntryId, TeamId};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize)]
pub struct FreeAgent {
    pub registration_id: Uuid,
    pub full_name: String,
    pub is_minor: bool,
    pub height_in: Option<i16>,
    pub weight_lb: Option<i16>,
    /// This team already has an offer waiting with them.
    pub offered: bool,
}

/// Everyone with a confirmed sign-up for the program who isn't on a team.
/// Names and size only: contact details appear once they join the team.
pub async fn free_agents(
    exec: impl PgExecutor<'_>,
    team: TeamId,
    program: Uuid,
) -> Result<Vec<FreeAgent>, sqlx::Error> {
    sqlx::query_as!(
        FreeAgent,
        r#"SELECT r.id AS registration_id, r.full_name, r.is_minor, p.height_in, p.weight_lb,
                EXISTS (SELECT 1 FROM team_offers o
                        WHERE o.team_id = $1 AND o.program_id = r.program_id
                          AND o.person_id = r.person_id AND o.status = 'pending') AS "offered!"
         FROM registrations r JOIN people p ON p.id = r.person_id
         WHERE r.program_id = $2 AND r.status = 'confirmed'
           AND NOT EXISTS (SELECT 1 FROM roster_entries e WHERE e.program_id = r.program_id AND e.person_id = r.person_id)
         ORDER BY r.full_name, r.id
         LIMIT 500"#,
        team.uuid(),
        program,
    )
    .fetch_all(exec)
    .await
}

/// Who to email about a new offer.
#[derive(Debug, Clone)]
pub struct NewOffer {
    pub id: OfferId,
    pub email: String,
    pub full_name: String,
    pub program_name: String,
}

/// Sends an offer to a free agent. `None` if the sign-up isn't confirmed.
/// The database refuses players already on a team (check_violation) and a
/// second open offer from the same team (unique_violation).
pub async fn add(
    conn: &mut PgConnection,
    team: TeamId,
    registration: Uuid,
    jersey: Option<i16>,
    position: Option<&str>,
    note: Option<&str>,
    by: Uuid,
) -> Result<Option<NewOffer>, sqlx::Error> {
    let id = OfferId::new();
    let row = sqlx::query!(
        "WITH r AS (SELECT program_id, person_id FROM registrations
                    WHERE id = $3 AND status = 'confirmed' AND person_id IS NOT NULL),
              o AS (INSERT INTO team_offers (id, program_id, team_id, person_id, jersey_number, position, note, offered_by)
                    SELECT $1, r.program_id, $2, r.person_id, $4, ($5::text)::player_position, $6, $7 FROM r
                    RETURNING program_id, person_id)
         SELECT p.email, p.full_name, pr.name AS program_name
         FROM o JOIN people p ON p.id = o.person_id JOIN programs pr ON pr.id = o.program_id",
        id.uuid(),
        team.uuid(),
        registration,
        jersey,
        position,
        note,
        by,
    )
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|r| NewOffer {
        id,
        email: r.email,
        full_name: r.full_name,
        program_name: r.program_name,
    }))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TeamOffer {
    pub id: Uuid,
    pub full_name: String,
    pub jersey_number: Option<i16>,
    pub position: Option<String>,
    pub note: Option<String>,
    pub status: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A team's offers for one program, open ones first.
pub async fn for_team(
    exec: impl PgExecutor<'_>,
    team: TeamId,
    program: Uuid,
) -> Result<Vec<TeamOffer>, sqlx::Error> {
    sqlx::query_as!(
        TeamOffer,
        r#"SELECT o.id, p.full_name, o.jersey_number, o.position::text AS "position?", o.note,
                o.status::text AS "status!", o.created_at
         FROM team_offers o JOIN people p ON p.id = o.person_id
         WHERE o.team_id = $1 AND o.program_id = $2
         ORDER BY (o.status = 'pending') DESC, o.created_at DESC
         LIMIT 200"#,
        team.uuid(),
        program,
    )
    .fetch_all(exec)
    .await
}

/// Takes back an open offer. Returns the team, or `None` if the offer isn't
/// open or isn't the admin's (row security hides other teams' offers).
pub async fn withdraw(
    conn: &mut PgConnection,
    offer: OfferId,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE team_offers SET status = 'withdrawn', answered_at = now()
         WHERE id = $1 AND status = 'pending' RETURNING team_id",
        offer.uuid()
    )
    .fetch_optional(conn)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MyOffer {
    pub id: Uuid,
    pub team_id: Uuid,
    pub team_name: String,
    pub team_slug: String,
    pub program_name: String,
    pub jersey_number: Option<i16>,
    pub position: Option<String>,
    pub note: Option<String>,
    pub status: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// A player's own offers.
pub async fn mine(exec: impl PgExecutor<'_>, account: Uuid) -> Result<Vec<MyOffer>, sqlx::Error> {
    sqlx::query_as!(
        MyOffer,
        r#"SELECT id AS "id!", team_id AS "team_id!", team_name AS "team_name!", team_slug AS "team_slug!",
                program_name AS "program_name!", jersey_number, "position", note, status AS "status!",
                created_at AS "created_at!"
         FROM lba_my_offers($1)"#,
        account
    )
    .fetch_all(exec)
    .await
}

/// The player answers. `Some(entry)` when they joined the team. Raises
/// insufficient_privilege if it isn't their offer and check_violation if it
/// was already answered.
pub async fn answer(
    conn: &mut PgConnection,
    offer: OfferId,
    account: Uuid,
    accept: bool,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT lba_answer_offer($1, $2, $3, $4)",
        offer.uuid(),
        account,
        accept,
        RosterEntryId::new().uuid(),
    )
    .fetch_one(conn)
    .await
}

// ---------- height and weight ----------

/// Sets height and/or weight for the player behind a roster entry. `None`
/// leaves a value alone; `Some(None)` clears it.
pub async fn set_body_for_entry(
    conn: &mut PgConnection,
    entry: Uuid,
    height: Option<Option<i16>>,
    weight: Option<Option<i16>>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE people p SET
           height_in = CASE WHEN $2 THEN $3 ELSE p.height_in END,
           weight_lb = CASE WHEN $4 THEN $5 ELSE p.weight_lb END
         FROM roster_entries e WHERE e.id = $1 AND p.id = e.person_id",
        entry,
        height.is_some(),
        height.flatten(),
        weight.is_some(),
        weight.flatten(),
    )
    .execute(conn)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Body {
    pub height_in: Option<i16>,
    pub weight_lb: Option<i16>,
}

/// The logged-in player's own height and weight. `None` if the account has
/// no player record yet (they haven't signed up for a season).
pub async fn my_body(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Option<Body>, sqlx::Error> {
    sqlx::query_as!(
        Body,
        "SELECT height_in, weight_lb FROM people WHERE id = lba_person_for($1)",
        account
    )
    .fetch_optional(exec)
    .await
}

/// Saves the logged-in player's own height and weight. `false` if the account
/// has no player record.
pub async fn set_my_body(
    conn: &mut PgConnection,
    account: Uuid,
    height: Option<i16>,
    weight: Option<i16>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE people SET height_in = $2, weight_lb = $3 WHERE id = lba_person_for($1)",
        account,
        height,
        weight,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// A team's name, for the offer email.
pub async fn team_name(
    exec: impl PgExecutor<'_>,
    team: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT name FROM teams WHERE id = $1", team)
        .fetch_optional(exec)
        .await
}
