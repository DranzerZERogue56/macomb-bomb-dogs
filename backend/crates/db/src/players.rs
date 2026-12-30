//! League leaders and player cards (design §13q). Public reads use the read
//! login and only the `public_roster` view, so guests never see full names.
//! "Played" means a finished game they scored in: the site doesn't record
//! minutes.
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

/// One roster spot's season so far, for the leaders.
#[derive(Debug, Clone)]
pub struct SeasonLine {
    pub roster_id: Uuid,
    pub public_name: String,
    pub team_id: Uuid,
    pub team_slug: String,
    pub adult: bool,
    pub team_games: i64,
    pub played: i64,
    pub points: i64,
    pub fg3: i64,
    pub ftm: i64,
}

pub async fn season_lines(
    exec: impl PgExecutor<'_>,
    program: Uuid,
) -> Result<Vec<SeasonLine>, sqlx::Error> {
    sqlx::query_as!(
        SeasonLine,
        r#"WITH fin AS (
             SELECT id, home_team_id, away_team_id FROM games
             WHERE program_id = $1 AND status = 'final' AND away_team_id IS NOT NULL
           ), tg AS (
             SELECT team_id, count(*) AS n FROM (
               SELECT home_team_id AS team_id FROM fin UNION ALL SELECT away_team_id FROM fin) x
             GROUP BY team_id
           ), st AS (
             SELECT s.team_id, s.person_id,
                    count(DISTINCT s.game_id) AS played,
                    sum(s.points)::bigint AS points,
                    count(*) FILTER (WHERE s.points = 3) AS fg3,
                    count(*) FILTER (WHERE s.points = 1) AS ftm
             FROM score_events s JOIN fin ON fin.id = s.game_id
             WHERE s.voided_at IS NULL AND s.person_id IS NOT NULL
             GROUP BY s.team_id, s.person_id
           )
           SELECT r.id AS "roster_id!", r.public_name AS "public_name!", r.team_id AS "team_id!",
                  t.slug AS team_slug, coalesce(r.adult, false) AS "adult!",
                  coalesce(tg.n, 0) AS "team_games!", coalesce(st.played, 0) AS "played!",
                  coalesce(st.points, 0) AS "points!", coalesce(st.fg3, 0) AS "fg3!",
                  coalesce(st.ftm, 0) AS "ftm!"
           FROM public_roster r
           JOIN teams t ON t.id = r.team_id
           LEFT JOIN tg ON tg.team_id = r.team_id
           LEFT JOIN st ON st.team_id = r.team_id AND st.person_id = r.person_id
           WHERE r.program_id = $1
           LIMIT 2000"#,
        program
    )
    .fetch_all(exec)
    .await
}

/// The top of a player card.
#[derive(Debug, Clone)]
pub struct CardHead {
    pub roster_id: Uuid,
    pub person_id: Uuid,
    pub program_id: Uuid,
    pub program_name: String,
    pub public_name: String,
    pub adult: bool,
    pub jersey_number: Option<i16>,
    pub position: Option<String>,
    pub height_in: Option<i16>,
    pub weight_lb: Option<i16>,
    pub team_id: Uuid,
    pub team_slug: String,
    pub team_name: String,
    pub accent_hex: Option<String>,
}

pub async fn card_head(
    exec: impl PgExecutor<'_>,
    roster: Uuid,
) -> Result<Option<CardHead>, sqlx::Error> {
    sqlx::query_as!(
        CardHead,
        r#"SELECT r.id AS "roster_id!", r.person_id AS "person_id!", r.program_id AS "program_id!",
                  p.name AS program_name, r.public_name AS "public_name!",
                  coalesce(r.adult, false) AS "adult!", r.jersey_number, r.position,
                  r.height_in, r.weight_lb, r.team_id AS "team_id!", t.slug AS team_slug,
                  t.name AS team_name, t.accent_hex
           FROM public_roster r
           JOIN teams t ON t.id = r.team_id
           JOIN programs p ON p.id = r.program_id
           WHERE r.id = $1"#,
        roster
    )
    .fetch_optional(exec)
    .await
}

/// One finished game on a player card.
#[derive(Debug, Clone)]
pub struct LogGame {
    pub game_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub home: bool,
    pub opponent: Option<String>,
    pub team_score: Option<i32>,
    pub opponent_score: Option<i32>,
    pub points: i64,
    pub fg3: i64,
    pub ftm: i64,
}

/// Every finished game of the player's team that season, newest first.
pub async fn game_log(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
    person: Uuid,
) -> Result<Vec<LogGame>, sqlx::Error> {
    sqlx::query_as!(
        LogGame,
        r#"SELECT g.id AS game_id, g.starts_at, (g.home_team_id = $1) AS "home!",
                  CASE WHEN g.home_team_id = $1 THEN a.name ELSE h.name END AS "opponent?",
                  CASE WHEN g.home_team_id = $1 THEN g.home_score ELSE g.away_score END AS team_score,
                  CASE WHEN g.home_team_id = $1 THEN g.away_score ELSE g.home_score END AS opponent_score,
                  coalesce(sum(s.points), 0)::bigint AS "points!",
                  count(s.id) FILTER (WHERE s.points = 3) AS "fg3!",
                  count(s.id) FILTER (WHERE s.points = 1) AS "ftm!"
           FROM games g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LEFT JOIN score_events s ON s.game_id = g.id AND s.team_id = $1
                                   AND s.person_id = $3 AND s.voided_at IS NULL
           WHERE g.program_id = $2 AND g.status = 'final' AND $1 IN (g.home_team_id, g.away_team_id)
           GROUP BY g.id, h.name, a.name
           ORDER BY g.starts_at DESC
           LIMIT 200"#,
        team,
        program,
        person
    )
    .fetch_all(exec)
    .await
}

/// One season on a player card.
#[derive(Debug, Clone)]
pub struct Season {
    pub program_name: String,
    pub team_name: String,
    pub played: i64,
    pub points: i64,
    pub fg3: i64,
    pub ftm: i64,
}

/// Every season they've been on a roster, newest first.
pub async fn career(exec: impl PgExecutor<'_>, person: Uuid) -> Result<Vec<Season>, sqlx::Error> {
    sqlx::query_as!(
        Season,
        r#"SELECT p.name AS program_name, t.name AS team_name,
                  count(DISTINCT s.game_id) FILTER (WHERE g.status = 'final') AS "played!",
                  coalesce(sum(s.points) FILTER (WHERE g.status = 'final'), 0)::bigint AS "points!",
                  count(s.id) FILTER (WHERE s.points = 3 AND g.status = 'final') AS "fg3!",
                  count(s.id) FILTER (WHERE s.points = 1 AND g.status = 'final') AS "ftm!"
           FROM public_roster r
           JOIN programs p ON p.id = r.program_id
           JOIN teams t ON t.id = r.team_id
           LEFT JOIN score_events s ON s.person_id = r.person_id AND s.team_id = r.team_id
                                   AND s.voided_at IS NULL
           LEFT JOIN games g ON g.id = s.game_id AND g.program_id = r.program_id
           WHERE r.person_id = $1
           GROUP BY p.id, p.name, p.starts_on, t.name
           ORDER BY p.starts_on DESC
           LIMIT 50"#,
        person
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct Highlight {
    pub youtube_id: String,
    pub title: String,
}

pub async fn highlight(
    exec: impl PgExecutor<'_>,
    person: Uuid,
    program: Uuid,
) -> Result<Option<Highlight>, sqlx::Error> {
    sqlx::query_as!(
        Highlight,
        "SELECT youtube_id, title FROM player_highlights WHERE person_id = $1 AND program_id = $2",
        person,
        program
    )
    .fetch_optional(exec)
    .await
}

/// Who a roster spot belongs to, for setting a highlight.
pub async fn roster_owner(
    exec: impl PgExecutor<'_>,
    roster: Uuid,
) -> Result<Option<(Uuid, Uuid, Uuid)>, sqlx::Error> {
    let row = sqlx::query!(
        "SELECT team_id, person_id, program_id FROM roster_entries WHERE id = $1",
        roster
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map(|r| (r.team_id, r.person_id, r.program_id)))
}

/// Sets or replaces the clip. Row security limits it to the player's team admins.
pub async fn set_highlight(
    conn: &mut PgConnection,
    person: Uuid,
    program: Uuid,
    youtube_id: &str,
    title: &str,
    set_by: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO player_highlights (person_id, program_id, youtube_id, title, set_by)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (person_id, program_id)
         DO UPDATE SET youtube_id = EXCLUDED.youtube_id, title = EXCLUDED.title,
                       set_by = EXCLUDED.set_by, created_at = now()",
        person,
        program,
        youtube_id,
        title,
        set_by
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn remove_highlight(
    conn: &mut PgConnection,
    person: Uuid,
    program: Uuid,
) -> Result<bool, sqlx::Error> {
    let r = sqlx::query!(
        "DELETE FROM player_highlights WHERE person_id = $1 AND program_id = $2",
        person,
        program
    )
    .execute(conn)
    .await?;
    Ok(r.rows_affected() == 1)
}
