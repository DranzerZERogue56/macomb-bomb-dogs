//! Calendar feeds (design §13n): the games each feed lists, and private links.
use sqlx::{PgExecutor, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct FeedGame {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub status: String,
    pub home_team: String,
    pub away_team: Option<String>,
    /// Goes up each time the game changes.
    pub sequence: i64,
}

/// Games from 30 days ago onward: every team's (`team` empty) or one team's.
pub async fn games(pool: &PgPool, team_slug: Option<&str>) -> Result<Vec<FeedGame>, sqlx::Error> {
    sqlx::query_as!(
        FeedGame,
        r#"SELECT g.id, g.starts_at, g.venue, g.status::text AS "status!", h.name AS home_team,
                  a.name AS "away_team?",
                  (extract(epoch FROM g.updated_at) - extract(epoch FROM g.created_at))::bigint AS "sequence!"
           FROM games g
           JOIN programs p ON p.id = g.program_id AND p.status <> 'draft'
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.starts_at > now() - interval '30 days'
             AND ($1::text IS NULL OR h.slug = $1 OR a.slug = $1)
           ORDER BY g.starts_at, g.id
           LIMIT 500"#,
        team_slug
    )
    .fetch_all(pool)
    .await
}

/// Is there a team with this address name?
pub async fn team_name(pool: &PgPool, slug: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!("SELECT name FROM teams WHERE slug = $1", slug)
        .fetch_optional(pool)
        .await
}

/// A player's games: every team they're on (by their confirmed email) or manage.
pub async fn my_games(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Vec<FeedGame>, sqlx::Error> {
    sqlx::query_as!(
        FeedGame,
        r#"WITH mine AS (
             SELECT r.team_id, r.program_id FROM roster_entries r
               JOIN people p ON p.id = r.person_id
               JOIN accounts a ON a.email = p.email AND a.email_verified_at IS NOT NULL
             WHERE a.id = $1)
           SELECT g.id, g.starts_at, g.venue, g.status::text AS "status!", h.name AS home_team,
                  a.name AS "away_team?",
                  (extract(epoch FROM g.updated_at) - extract(epoch FROM g.created_at))::bigint AS "sequence!"
           FROM games g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.starts_at > now() - interval '30 days'
             AND (EXISTS (SELECT 1 FROM mine m WHERE m.program_id = g.program_id
                            AND m.team_id IN (g.home_team_id, g.away_team_id))
                  OR EXISTS (SELECT 1 FROM account_roles x WHERE x.account_id = $1
                               AND x.team_id IN (g.home_team_id, g.away_team_id)))
           ORDER BY g.starts_at, g.id
           LIMIT 500"#,
        account
    )
    .fetch_all(exec)
    .await
}

/// Saves a new private link for this account, replacing any old one.
pub async fn set_token(
    exec: impl PgExecutor<'_>,
    account: Uuid,
    hash: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO calendar_tokens (account_id, token_hash) VALUES ($1, $2)
         ON CONFLICT (account_id) DO UPDATE SET token_hash = EXCLUDED.token_hash, created_at = now()",
        account,
        hash
    )
    .execute(exec)
    .await?;
    Ok(())
}

pub async fn account_for(
    exec: impl PgExecutor<'_>,
    hash: &[u8],
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT account_id FROM calendar_tokens WHERE token_hash = $1",
        hash
    )
    .fetch_optional(exec)
    .await
}
