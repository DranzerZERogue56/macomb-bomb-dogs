//! The standings: final scores and next games for one program (design §13g).
//! Runs on the read pool; the ranking rules live in `domain::standings`.
use crate::game_day::ProgramRow;
use crate::public::{Game, Team};
use sqlx::PgPool;
use uuid::Uuid;

/// The program the standings are for: the latest one (not a draft) with games.
pub async fn current_program(pool: &PgPool) -> Result<Option<ProgramRow>, sqlx::Error> {
    sqlx::query_as!(
        ProgramRow,
        "SELECT p.id, p.slug, p.name FROM programs p
         WHERE p.status <> 'draft'
           AND EXISTS (SELECT 1 FROM games g WHERE g.program_id = p.id)
         ORDER BY p.starts_on DESC, p.id
         LIMIT 1"
    )
    .fetch_optional(pool)
    .await
}

/// Teams in the program (they have games or players in it), by name.
pub async fn teams(pool: &PgPool, program: Uuid) -> Result<Vec<Team>, sqlx::Error> {
    sqlx::query_as!(
        Team,
        "SELECT t.id, t.slug, t.name, t.accent_hex FROM teams t
         WHERE EXISTS (SELECT 1 FROM games g WHERE g.program_id = $1
                         AND t.id IN (g.home_team_id, g.away_team_id))
            OR EXISTS (SELECT 1 FROM roster_entries r WHERE r.program_id = $1 AND r.team_id = t.id)
         ORDER BY t.name, t.id
         LIMIT 100",
        program
    )
    .fetch_all(pool)
    .await
}

pub struct FinalRow {
    pub home: Uuid,
    pub away: Uuid,
    pub home_score: i32,
    pub away_score: i32,
}

/// Finished games with both teams and both scores.
pub async fn finals(pool: &PgPool, program: Uuid) -> Result<Vec<FinalRow>, sqlx::Error> {
    sqlx::query_as!(
        FinalRow,
        r#"SELECT g.home_team_id AS home, g.away_team_id AS "away!",
                  g.home_score AS "home_score!", g.away_score AS "away_score!"
           FROM games g
           WHERE g.program_id = $1 AND g.status = 'final'
             AND g.away_team_id IS NOT NULL
             AND g.home_score IS NOT NULL AND g.away_score IS NOT NULL
           ORDER BY g.starts_at, g.id
           LIMIT 5000"#,
        program
    )
    .fetch_all(pool)
    .await
}

pub struct NextRow {
    pub team: Uuid,
    pub game: Game,
}

/// Each team's next game that hasn't finished (started up to 3 hours ago still counts).
pub async fn next_games(pool: &PgPool, program: Uuid) -> Result<Vec<NextRow>, sqlx::Error> {
    let rows = sqlx::query!(
        r#"SELECT t.id AS "team!", g.id AS "id!", g.starts_at AS "starts_at!", g.venue AS "venue!",
                  g.status::text AS "status!", g.period,
                  h.slug AS "home_slug!", h.name AS "home_team!", a.slug AS "away_slug?", a.name AS "away_team?",
                  g.home_score, g.away_score
           FROM teams t
           CROSS JOIN LATERAL (
             SELECT g.id, g.starts_at, g.venue, g.status, g.period, g.home_team_id, g.away_team_id,
                    g.home_score, g.away_score
             FROM games g
             WHERE g.program_id = $1 AND t.id IN (g.home_team_id, g.away_team_id)
               AND g.status IN ('scheduled', 'live') AND g.starts_at > now() - interval '3 hours'
             ORDER BY g.starts_at, g.id
             LIMIT 1
           ) g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LIMIT 100"#,
        program
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| NextRow {
            team: r.team,
            game: Game {
                id: r.id,
                starts_at: r.starts_at,
                venue: r.venue,
                status: r.status,
                period: r.period,
                home_slug: r.home_slug,
                home_team: r.home_team,
                away_slug: r.away_slug,
                away_team: r.away_team,
                home_score: r.home_score,
                away_score: r.away_score,
            },
        })
        .collect())
}
