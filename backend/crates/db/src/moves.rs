//! Players leaving or moving teams (design §13i). Every read and write goes
//! through the `lba_*_move*` database functions, which check who is asking;
//! the table itself is closed to the app login.
use domain::ids::{MoveId, RosterEntryId};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

/// The player asks to leave (`to` empty) or move to another team. Raises
/// insufficient_privilege when they aren't on a team, unique_violation when
/// they already have an open request.
pub async fn request(
    conn: &mut PgConnection,
    account: Uuid,
    to: Option<Uuid>,
    note: Option<&str>,
) -> Result<MoveId, sqlx::Error> {
    let id = MoveId::new();
    sqlx::query_scalar!(
        "SELECT lba_request_move($1, $2, $3, $4)",
        account,
        id.uuid(),
        to,
        note
    )
    .fetch_one(conn)
    .await?;
    Ok(id)
}

pub async fn cancel(conn: &mut PgConnection, account: Uuid, id: MoveId) -> Result<(), sqlx::Error> {
    sqlx::query_scalar!("SELECT lba_cancel_move($1, $2)", account, id.uuid())
        .fetch_one(conn)
        .await?;
    Ok(())
}

/// A manager answers for one side, inside an admin-scope transaction.
/// Returns "approved", "waiting" or "declined".
pub async fn manager_answer(
    conn: &mut PgConnection,
    id: MoveId,
    team: Uuid,
    approve: bool,
) -> Result<String, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT lba_manager_answer_move($1, $2, $3, $4) AS "result!""#,
        id.uuid(),
        team,
        approve,
        RosterEntryId::new().uuid()
    )
    .fetch_one(conn)
    .await
}

pub async fn guardian_answer(
    conn: &mut PgConnection,
    account: Uuid,
    id: MoveId,
    approve: bool,
) -> Result<String, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT lba_guardian_answer_move($1, $2, $3, $4) AS "result!""#,
        account,
        id.uuid(),
        approve,
        RosterEntryId::new().uuid()
    )
    .fetch_one(conn)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MyMove {
    pub id: Uuid,
    pub from_team: String,
    pub from_slug: String,
    pub to_team: Option<String>,
    pub to_slug: Option<String>,
    pub program_name: String,
    pub note: Option<String>,
    pub status: String,
    pub needs_guardian: bool,
    pub from_ok: bool,
    pub to_ok: bool,
    pub guardian_ok: bool,
    pub declined_by: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn mine(exec: impl PgExecutor<'_>, account: Uuid) -> Result<Vec<MyMove>, sqlx::Error> {
    sqlx::query_as!(
        MyMove,
        r#"SELECT id AS "id!", from_team AS "from_team!", from_slug AS "from_slug!", to_team, to_slug,
                program_name AS "program_name!", note, status AS "status!", needs_guardian AS "needs_guardian!",
                from_ok AS "from_ok!", to_ok AS "to_ok!", guardian_ok AS "guardian_ok!", declined_by,
                created_at AS "created_at!"
         FROM lba_my_moves($1)"#,
        account
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TeamMove {
    pub id: Uuid,
    pub player_name: String,
    pub from_team: String,
    pub to_team: Option<String>,
    pub note: Option<String>,
    pub status: String,
    /// The player is leaving this team (else joining it).
    pub leaving: bool,
    pub needs_guardian: bool,
    pub from_ok: bool,
    pub to_ok: bool,
    pub guardian_ok: bool,
    pub declined_by: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Inside an admin-scope transaction: requests leaving or joining the team.
pub async fn for_team(conn: &mut PgConnection, team: Uuid) -> Result<Vec<TeamMove>, sqlx::Error> {
    sqlx::query_as!(
        TeamMove,
        r#"SELECT id AS "id!", player_name AS "player_name!", from_team AS "from_team!", to_team, note,
                status AS "status!", leaving AS "leaving!", needs_guardian AS "needs_guardian!",
                from_ok AS "from_ok!", to_ok AS "to_ok!", guardian_ok AS "guardian_ok!", declined_by,
                created_at AS "created_at!"
         FROM lba_team_moves($1)"#,
        team
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GuardianMove {
    pub id: Uuid,
    pub player_name: String,
    pub from_team: String,
    pub to_team: Option<String>,
    pub note: Option<String>,
    pub status: String,
    pub guardian_ok: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn for_guardian(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Vec<GuardianMove>, sqlx::Error> {
    sqlx::query_as!(
        GuardianMove,
        r#"SELECT id AS "id!", player_name AS "player_name!", from_team AS "from_team!", to_team, note,
                status AS "status!", guardian_ok AS "guardian_ok!", created_at AS "created_at!"
         FROM lba_guardian_moves($1)"#,
        account
    )
    .fetch_all(exec)
    .await
}

pub struct MovePerson {
    pub email: String,
    /// player, from_team, to_team, league or guardian.
    pub who: String,
    pub player_name: String,
    pub from_team: String,
    pub to_team: Option<String>,
}

/// Everyone to email about a request.
pub async fn people(exec: impl PgExecutor<'_>, id: Uuid) -> Result<Vec<MovePerson>, sqlx::Error> {
    sqlx::query_as!(
        MovePerson,
        r#"SELECT email AS "email!", who AS "who!", player_name AS "player_name!",
                from_team AS "from_team!", to_team
         FROM lba_move_people($1)"#,
        id
    )
    .fetch_all(exec)
    .await
}
