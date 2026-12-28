//! Public information. Runs on the read pool, whose login can only read (design D2, R2).
use sqlx::PgPool;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Team {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub accent_hex: Option<String>,
}

pub async fn teams(pool: &PgPool) -> Result<Vec<Team>, sqlx::Error> {
    sqlx::query_as!(
        Team,
        "SELECT id, slug, name, accent_hex FROM teams ORDER BY name, id LIMIT 100"
    )
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone)]
pub struct Game {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub status: String,
    pub period: Option<i16>,
    pub home_slug: String,
    pub home_team: String,
    pub away_slug: Option<String>,
    pub away_team: Option<String>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
}

/// The next game that hasn't finished (games started up to 3 hours ago still count).
pub async fn next_game(pool: &PgPool) -> Result<Option<Game>, sqlx::Error> {
    sqlx::query_as!(
        Game,
        r#"SELECT g.id, g.starts_at, g.venue, g.status::text AS "status!", g.period,
                  h.slug AS home_slug, h.name AS home_team, a.slug AS "away_slug?", a.name AS "away_team?",
                  g.home_score, g.away_score
           FROM games g
           JOIN programs p ON p.id = g.program_id AND p.status <> 'draft'
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.status IN ('scheduled', 'live') AND g.starts_at > now() - interval '3 hours'
           ORDER BY g.starts_at, g.id
           LIMIT 1"#
    )
    .fetch_optional(pool)
    .await
}

/// The schedule, a page at a time, ordered by start time ("after this game" paging, R3).
pub async fn games(
    pool: &PgPool,
    program_slug: Option<&str>,
    team_slug: Option<&str>,
    after: Option<(OffsetDateTime, Uuid)>,
    limit: i64,
) -> Result<Vec<Game>, sqlx::Error> {
    let (after_at, after_id) = after.unzip();
    sqlx::query_as!(
        Game,
        r#"SELECT g.id, g.starts_at, g.venue, g.status::text AS "status!", g.period,
                  h.slug AS home_slug, h.name AS home_team, a.slug AS "away_slug?", a.name AS "away_team?",
                  g.home_score, g.away_score
           FROM games g
           JOIN programs p ON p.id = g.program_id AND p.status <> 'draft'
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE ($1::text IS NULL OR p.slug = $1)
             AND ($2::timestamptz IS NULL OR (g.starts_at, g.id) > ($2, $3::uuid))
             AND ($5::text IS NULL OR h.slug = $5 OR a.slug = $5)
           ORDER BY g.starts_at, g.id
           LIMIT $4"#,
        program_slug,
        after_at,
        after_id,
        limit,
        team_slug,
    )
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone)]
pub struct Program {
    pub id: Uuid,
    pub kind: String,
    pub slug: String,
    pub name: String,
    pub starts_on: Date,
    pub registration_closes_at: OffsetDateTime,
    pub fee_cents: i64,
    pub spots_left: Option<i32>,
    /// Total spots, for the "spots left" bar. Empty means no limit.
    pub capacity: Option<i32>,
    pub venue: Option<String>,
    pub details: Option<String>,
}

/// Programs taking sign-ups right now.
pub async fn open_programs(pool: &PgPool) -> Result<Vec<Program>, sqlx::Error> {
    sqlx::query_as!(
        Program,
        r#"SELECT id, kind::text AS "kind!", slug, name, starts_on, registration_closes_at, fee_cents, spots_left,
                  capacity, venue, details
           FROM programs
           WHERE status = 'open' AND now() >= registration_opens_at AND now() < registration_closes_at
           ORDER BY starts_on, id
           LIMIT 50"#
    )
    .fetch_all(pool)
    .await
}

#[derive(Debug, Clone)]
pub struct GalleryPhoto {
    pub id: Uuid,
    pub storage_key: String,
    pub width: i32,
    pub height: i32,
    pub alt_text: String,
    pub team_slug: String,
    pub team_name: String,
    pub created_at: OffsetDateTime,
}

/// Every team's photos for the gallery, newest first.
pub async fn gallery(pool: &PgPool) -> Result<Vec<GalleryPhoto>, sqlx::Error> {
    sqlx::query_as!(
        GalleryPhoto,
        "SELECT p.id, p.storage_key, p.width, p.height, p.alt_text,
                t.slug AS team_slug, t.name AS team_name, p.created_at
         FROM photos p JOIN teams t ON t.id = p.team_id
         ORDER BY p.created_at DESC, p.id
         LIMIT 200"
    )
    .fetch_all(pool)
    .await
}
