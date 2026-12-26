//! League and team announcements (design §13s).
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Post {
    pub id: Uuid,
    pub team_id: Option<Uuid>,
    pub team_slug: Option<String>,
    pub team_name: Option<String>,
    pub title: String,
    pub body: String,
    pub email: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Saves a post. Row security checks it's the poster's to make.
pub async fn add(
    conn: &mut PgConnection,
    team: Option<Uuid>,
    title: &str,
    body: &str,
    email: bool,
    by: Uuid,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::now_v7();
    sqlx::query!(
        "INSERT INTO announcements (id, team_id, title, body, email, posted_by) VALUES ($1, $2, $3, $4, $5, $6)",
        id,
        team,
        title,
        body,
        email,
        by
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// Takes a post down. Nothing happens for posts that aren't the admin's
/// (row security hides them) or are already down.
pub async fn take_down(conn: &mut PgConnection, id: Uuid, by: Uuid) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "UPDATE announcements SET removed_at = now(), removed_by = $2 WHERE id = $1 AND removed_at IS NULL",
        id,
        by
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}

/// Live posts, newest first: league-wide ones, plus one team's when given.
/// `only_league` leaves team posts out entirely (the home page).
pub async fn list(
    exec: impl PgExecutor<'_>,
    team: Option<Uuid>,
    only_league: bool,
    limit: i64,
) -> Result<Vec<Post>, sqlx::Error> {
    sqlx::query_as!(
        Post,
        r#"SELECT a.id, a.team_id, t.slug AS "team_slug?", t.name AS "team_name?", a.title, a.body, a.email, a.created_at
           FROM announcements a LEFT JOIN teams t ON t.id = a.team_id
           WHERE a.removed_at IS NULL
             AND (a.team_id IS NULL OR (NOT $2 AND a.team_id = $1))
           ORDER BY a.created_at DESC
           LIMIT $3"#,
        team,
        only_league,
        limit
    )
    .fetch_all(exec)
    .await
}

/// Live posts an admin can take down: all for the league, their teams' for coaches.
pub async fn manageable(
    exec: impl PgExecutor<'_>,
    league: bool,
    teams: &[Uuid],
) -> Result<Vec<Post>, sqlx::Error> {
    sqlx::query_as!(
        Post,
        r#"SELECT a.id, a.team_id, t.slug AS "team_slug?", t.name AS "team_name?", a.title, a.body, a.email, a.created_at
           FROM announcements a LEFT JOIN teams t ON t.id = a.team_id
           WHERE a.removed_at IS NULL AND ($1 OR a.team_id = ANY($2))
           ORDER BY a.created_at DESC
           LIMIT 100"#,
        league,
        teams
    )
    .fetch_all(exec)
    .await
}

pub async fn get(exec: impl PgExecutor<'_>, id: Uuid) -> Result<Option<Post>, sqlx::Error> {
    sqlx::query_as!(
        Post,
        r#"SELECT a.id, a.team_id, t.slug AS "team_slug?", t.name AS "team_name?", a.title, a.body, a.email, a.created_at
           FROM announcements a LEFT JOIN teams t ON t.id = a.team_id
           WHERE a.id = $1 AND a.removed_at IS NULL"#,
        id
    )
    .fetch_optional(exec)
    .await
}

/// Who gets an emailed post: players on that team (any team, for league
/// posts) in seasons that aren't archived, with news emails on, and the
/// consenting parent of each under-18.
#[derive(Debug, Clone)]
pub struct Reader {
    pub person_id: Uuid,
    pub full_name: String,
    pub email: String,
    pub guardian: bool,
}

pub async fn readers(
    exec: impl PgExecutor<'_>,
    team: Option<Uuid>,
) -> Result<Vec<Reader>, sqlx::Error> {
    sqlx::query_as!(
        Reader,
        r#"SELECT DISTINCT ON (email, person_id) person_id AS "person_id!", full_name AS "full_name!",
                  email AS "email!", guardian AS "guardian!"
           FROM (
             SELECT p.id AS person_id, p.full_name, p.email, false AS guardian
             FROM roster_entries r
             JOIN programs pr ON pr.id = r.program_id AND pr.status <> 'archived'
             JOIN people p ON p.id = r.person_id
             LEFT JOIN email_prefs e ON e.person_id = p.id
             WHERE ($1::uuid IS NULL OR r.team_id = $1) AND p.email IS NOT NULL
               AND coalesce(e.announcements, true)
             UNION ALL
             SELECT p.id, p.full_name, rg.email, true
             FROM roster_entries r
             JOIN programs pr ON pr.id = r.program_id AND pr.status <> 'archived'
             JOIN people p ON p.id = r.person_id
             JOIN registrations reg ON reg.person_id = r.person_id AND reg.program_id = r.program_id
             JOIN registration_guardians rg ON rg.registration_id = reg.id
             LEFT JOIN email_prefs e ON e.person_id = p.id
             WHERE ($1::uuid IS NULL OR r.team_id = $1) AND reg.is_minor AND reg.status <> 'cancelled'
               AND coalesce(e.announcements, true)
           ) x
           ORDER BY email, person_id
           LIMIT 5000"#,
        team
    )
    .fetch_all(exec)
    .await
}
