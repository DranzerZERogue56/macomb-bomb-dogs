//! Team videos and game film (design §13m). Only the YouTube video ID is kept.
use domain::ids::VideoId;
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct NewVideo<'a> {
    pub team: Uuid,
    pub game: Option<Uuid>,
    pub youtube_id: &'a str,
    pub title: &'a str,
    pub by: Uuid,
}

pub async fn add(conn: &mut PgConnection, v: &NewVideo<'_>) -> Result<VideoId, sqlx::Error> {
    let id = VideoId::new();
    let kind = if v.game.is_some() {
        "game_film"
    } else {
        "clip"
    };
    sqlx::query!(
        "INSERT INTO videos (id, team_id, game_id, kind, youtube_id, title, added_by)
         VALUES ($1, $2, $3, ($4::text)::video_kind, $5, $6, $7)",
        id.uuid(),
        v.team,
        v.game,
        kind,
        v.youtube_id,
        v.title,
        v.by,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// Removes a video. False if it's gone, or belongs to a team this admin
/// doesn't manage (the database hides other teams' rows).
pub async fn remove(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("DELETE FROM videos WHERE id = $1 RETURNING team_id", id)
        .fetch_optional(conn)
        .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct VideoRow {
    pub id: Uuid,
    pub youtube_id: String,
    pub title: String,
    pub kind: String,
    pub team_id: Uuid,
    pub team_slug: String,
    pub team_name: String,
    pub game_id: Option<Uuid>,
    pub home_team: Option<String>,
    pub away_team: Option<String>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub game_starts_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Newest first; only one game's film when `game` is given.
pub async fn list(
    exec: impl PgExecutor<'_>,
    game: Option<Uuid>,
) -> Result<Vec<VideoRow>, sqlx::Error> {
    sqlx::query_as!(
        VideoRow,
        r#"SELECT v.id, v.youtube_id, v.title, v.kind::text AS "kind!", v.team_id,
                  t.slug AS team_slug, t.name AS team_name, v.game_id,
                  h.name AS "home_team?", a.name AS "away_team?", g.home_score, g.away_score,
                  g.starts_at AS "game_starts_at?", v.created_at
           FROM videos v
           JOIN teams t ON t.id = v.team_id
           LEFT JOIN games g ON g.id = v.game_id
           LEFT JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE $1::uuid IS NULL OR v.game_id = $1
           ORDER BY v.created_at DESC, v.id
           LIMIT 300"#,
        game
    )
    .fetch_all(exec)
    .await
}
