//! Coaches' requests to the league (design §13m): new games they propose, and
//! exact score fixes they ask for. Reads run inside an admin transaction, so
//! the database only shows each coach their own teams' requests.
use domain::ids::{FixRequestId, ProposalId};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

// ---------- game proposals ----------

pub struct NewProposal<'a> {
    pub program: Uuid,
    pub team: Uuid,
    pub opponent: Uuid,
    pub proposer_home: bool,
    pub starts_at: OffsetDateTime,
    pub venue: &'a str,
    pub note: Option<&'a str>,
    pub by: Uuid,
}

pub async fn add_proposal(
    conn: &mut PgConnection,
    p: &NewProposal<'_>,
) -> Result<ProposalId, sqlx::Error> {
    let id = ProposalId::new();
    sqlx::query!(
        "INSERT INTO game_proposals
           (id, program_id, team_id, opponent_team_id, proposer_home, starts_at, venue, note, requested_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        id.uuid(),
        p.program,
        p.team,
        p.opponent,
        p.proposer_home,
        p.starts_at,
        p.venue,
        p.note,
        p.by,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ProposalRow {
    pub id: Uuid,
    pub program: String,
    pub team_id: Uuid,
    pub team: String,
    pub opponent_team_id: Uuid,
    pub opponent: String,
    pub proposer_home: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub note: Option<String>,
    pub status: String,
    pub answer: Option<String>,
    pub game_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Waiting ones first, then the newest answered.
pub async fn proposals(conn: &mut PgConnection) -> Result<Vec<ProposalRow>, sqlx::Error> {
    sqlx::query_as!(
        ProposalRow,
        r#"SELECT p.id, pr.name AS program, p.team_id, t.name AS team, p.opponent_team_id,
                  o.name AS opponent, p.proposer_home, p.starts_at, p.venue, p.note,
                  p.status::text AS "status!", p.answer, p.game_id, p.created_at
           FROM game_proposals p
           JOIN programs pr ON pr.id = p.program_id
           JOIN teams t ON t.id = p.team_id
           JOIN teams o ON o.id = p.opponent_team_id
           ORDER BY (p.status = 'pending') DESC, p.created_at DESC
           LIMIT 200"#
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct OpenProposal {
    pub program_id: Uuid,
    pub team_id: Uuid,
    pub opponent_team_id: Uuid,
    pub proposer_home: bool,
    pub starts_at: OffsetDateTime,
    pub venue: String,
}

/// A waiting proposal, locked so two admins can't answer it at once.
pub async fn lock_open_proposal(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<OpenProposal>, sqlx::Error> {
    sqlx::query_as!(
        OpenProposal,
        "SELECT program_id, team_id, opponent_team_id, proposer_home, starts_at, venue
         FROM game_proposals WHERE id = $1 AND status = 'pending' FOR UPDATE",
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn answer_proposal(
    conn: &mut PgConnection,
    id: Uuid,
    game: Option<Uuid>,
    by: Uuid,
    answer: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let status = if game.is_some() {
        "approved"
    } else {
        "declined"
    };
    let n = sqlx::query!(
        "UPDATE game_proposals
         SET status = ($2::text)::request_status, game_id = $3, decided_by = $4, decided_at = now(), answer = $5
         WHERE id = $1 AND status = 'pending'",
        id,
        status,
        game,
        by,
        answer,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

// ---------- score fix requests ----------

pub struct NewFixRequest<'a> {
    pub game: Uuid,
    pub team: Uuid,
    pub by: Uuid,
    pub old: Option<Uuid>,
    pub remove: bool,
    pub new_team: Option<Uuid>,
    pub new_person: Option<Uuid>,
    pub new_points: Option<i16>,
    pub new_period: Option<i16>,
    pub reason: &'a str,
}

pub async fn add_fix_request(
    conn: &mut PgConnection,
    r: &NewFixRequest<'_>,
) -> Result<FixRequestId, sqlx::Error> {
    let id = FixRequestId::new();
    sqlx::query!(
        "INSERT INTO score_fix_requests
           (id, game_id, team_id, requested_by, old_event, remove, new_team_id, new_person_id,
            new_points, new_period, reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
        id.uuid(),
        r.game,
        r.team,
        r.by,
        r.old,
        r.remove,
        r.new_team,
        r.new_person,
        r.new_points,
        r.new_period,
        r.reason,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FixRequestRow {
    pub id: Uuid,
    pub game_id: Uuid,
    pub team: String,
    pub home_team: String,
    pub away_team: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub old_event: Option<Uuid>,
    /// The basket as it is now: points, quarter, team and player.
    pub old_points: Option<i16>,
    pub old_period: Option<i16>,
    pub old_team: Option<String>,
    pub old_player: Option<String>,
    pub remove: bool,
    pub new_points: Option<i16>,
    pub new_period: Option<i16>,
    pub new_team: Option<String>,
    pub new_player: Option<String>,
    pub reason: String,
    pub status: String,
    pub answer: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn fix_requests(conn: &mut PgConnection) -> Result<Vec<FixRequestRow>, sqlx::Error> {
    sqlx::query_as!(
        FixRequestRow,
        r#"SELECT r.id, r.game_id, t.name AS team, h.name AS home_team, a.name AS "away_team?",
                  g.starts_at, r.old_event, e.points AS "old_points?", e.period AS "old_period?",
                  et.name AS "old_team?", ep.full_name AS "old_player?",
                  r.remove, r.new_points, r.new_period, nt.name AS "new_team?", np.full_name AS "new_player?",
                  r.reason, r.status::text AS "status!", r.answer, r.created_at
           FROM score_fix_requests r
           JOIN teams t ON t.id = r.team_id
           JOIN games g ON g.id = r.game_id
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LEFT JOIN score_events e ON e.id = r.old_event
           LEFT JOIN teams et ON et.id = e.team_id
           LEFT JOIN people ep ON ep.id = e.person_id
           LEFT JOIN teams nt ON nt.id = r.new_team_id
           LEFT JOIN people np ON np.id = r.new_person_id
           ORDER BY (r.status = 'pending') DESC, r.created_at DESC
           LIMIT 200"#
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct OpenFixRequest {
    pub game_id: Uuid,
    pub team_id: Uuid,
    pub old_event: Option<Uuid>,
    pub new_team_id: Option<Uuid>,
    pub new_person_id: Option<Uuid>,
    pub new_points: Option<i16>,
    pub new_period: Option<i16>,
    pub reason: String,
}

pub async fn lock_open_fix_request(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<OpenFixRequest>, sqlx::Error> {
    sqlx::query_as!(
        OpenFixRequest,
        "SELECT game_id, team_id, old_event, new_team_id, new_person_id, new_points, new_period, reason
         FROM score_fix_requests WHERE id = $1 AND status = 'pending' FOR UPDATE",
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn answer_fix_request(
    conn: &mut PgConnection,
    id: Uuid,
    correction: Option<Uuid>,
    by: Uuid,
    answer: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let status = if correction.is_some() {
        "approved"
    } else {
        "declined"
    };
    let n = sqlx::query!(
        "UPDATE score_fix_requests
         SET status = ($2::text)::request_status, correction_id = $3, decided_by = $4,
             decided_at = now(), answer = $5
         WHERE id = $1 AND status = 'pending'",
        id,
        status,
        correction,
        by,
        answer,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

// ---------- who to tell ----------

/// The coaches of these teams, for the worker's emails.
pub async fn manager_emails(
    exec: impl PgExecutor<'_>,
    teams: &[Uuid],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT email AS "email!" FROM lba_team_manager_emails($1)"#,
        teams
    )
    .fetch_all(exec)
    .await
}
