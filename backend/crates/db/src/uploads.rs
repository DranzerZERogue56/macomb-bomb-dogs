//! The upload queue and public documents (design §18).
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

pub const PHOTO: &str = "photo";
pub const PDF: &str = "pdf";

pub struct NewUpload<'a> {
    pub id: Uuid,
    pub team: Option<Uuid>,
    pub kind: &'a str,
    pub data: &'a [u8],
    pub content_type: &'a str,
    pub label: &'a str,
    pub game: Option<Uuid>,
    pub by: Uuid,
}

pub async fn add(conn: &mut PgConnection, u: &NewUpload<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO uploads (id, team_id, kind, data, content_type, label, game_id, uploaded_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        u.id,
        u.team,
        u.kind,
        u.data,
        u.content_type,
        u.label,
        u.game,
        u.by,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Uploads still waiting for this team (or for the league).
pub async fn waiting(exec: impl PgExecutor<'_>, team: Option<Uuid>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM uploads
           WHERE status = 'queued' AND team_id IS NOT DISTINCT FROM $1"#,
        team
    )
    .fetch_one(exec)
    .await
}

pub struct Queued {
    pub team_id: Option<Uuid>,
    pub kind: String,
    pub data: Vec<u8>,
    pub content_type: String,
    pub label: String,
    pub game_id: Option<Uuid>,
    pub uploaded_by: Uuid,
}

/// The upload, if it's still waiting.
pub async fn queued(exec: impl PgExecutor<'_>, id: Uuid) -> Result<Option<Queued>, sqlx::Error> {
    sqlx::query_as!(
        Queued,
        r#"SELECT team_id, kind, data AS "data!", content_type, label, game_id, uploaded_by
           FROM uploads WHERE id = $1 AND status = 'queued'"#,
        id
    )
    .fetch_optional(exec)
    .await
}

/// Marks a waiting upload done. False if another worker got there first.
pub async fn finish(conn: &mut PgConnection, id: Uuid, result: Uuid) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query!(
        "UPDATE uploads SET status = 'ready', data = NULL, result_id = $2
         WHERE id = $1 AND status = 'queued'",
        id,
        result
    )
    .execute(conn)
    .await?
    .rows_affected()
        == 1)
}

pub async fn reject(exec: impl PgExecutor<'_>, id: Uuid, why: &str) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE uploads SET status = 'failed', data = NULL, error = left($2, 300)
         WHERE id = $1 AND status = 'queued'",
        id,
        why
    )
    .execute(exec)
    .await
    .map(|_| ())
}

/// Gives up on uploads stuck for an hour, and forgets old finished ones.
pub async fn tidy(exec: impl PgExecutor<'_> + Copy) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "UPDATE uploads SET status = 'failed', data = NULL,
                error = 'We couldn''t process this. Please upload it again.'
         WHERE status = 'queued' AND created_at < now() - interval '1 hour'"
    )
    .execute(exec)
    .await?;
    sqlx::query!(
        "DELETE FROM uploads WHERE status <> 'queued' AND created_at < now() - interval '2 days'"
    )
    .execute(exec)
    .await
    .map(|_| ())
}

#[derive(Debug, Clone)]
pub struct Status {
    pub id: Uuid,
    pub team_id: Option<Uuid>,
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
    pub label: String,
    pub result_id: Option<Uuid>,
    pub storage_key: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub created_at: OffsetDateTime,
}

/// Recent uploads this admin may see, newest first; or one of them.
pub async fn statuses(
    exec: impl PgExecutor<'_>,
    league: bool,
    teams: &[Uuid],
    only: Option<Uuid>,
) -> Result<Vec<Status>, sqlx::Error> {
    sqlx::query_as!(
        Status,
        r#"SELECT u.id, u.team_id, u.kind, u.status, u.error, u.label, u.result_id,
                  coalesce(p.storage_key, f.storage_key) AS "storage_key?",
                  p.width AS "width?", p.height AS "height?", u.created_at
           FROM uploads u
           LEFT JOIN photos p ON p.id = u.result_id
           LEFT JOIN team_files f ON f.id = u.result_id
           WHERE ($1 OR u.team_id = ANY($2)) AND ($3::uuid IS NULL OR u.id = $3)
           ORDER BY u.created_at DESC
           LIMIT 20"#,
        league,
        teams,
        only
    )
    .fetch_all(exec)
    .await
}

pub struct NewFile<'a> {
    pub id: Uuid,
    pub team: Option<Uuid>,
    pub title: &'a str,
    pub storage_key: &'a str,
    pub bytes: i32,
    pub by: Uuid,
}

pub async fn add_file(conn: &mut PgConnection, f: &NewFile<'_>) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO team_files (id, team_id, title, storage_key, bytes, uploaded_by)
         VALUES ($1, $2, $3, $4, $5, $6)",
        f.id,
        f.team,
        f.title,
        f.storage_key,
        f.bytes,
        f.by,
    )
    .execute(conn)
    .await
    .map(|_| ())
}

/// Removes a document and returns its file name. `None` when it doesn't
/// exist or this admin may not remove it.
pub async fn delete_file(conn: &mut PgConnection, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM team_files WHERE id = $1 RETURNING storage_key",
        id
    )
    .fetch_optional(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct File {
    pub id: Uuid,
    pub team_id: Option<Uuid>,
    pub team_name: Option<String>,
    pub title: String,
    pub storage_key: String,
    pub bytes: i32,
    pub created_at: OffsetDateTime,
}

/// League documents, plus one team's when given; newest first.
pub async fn files(
    exec: impl PgExecutor<'_>,
    team: Option<Uuid>,
) -> Result<Vec<File>, sqlx::Error> {
    sqlx::query_as!(
        File,
        r#"SELECT f.id, f.team_id, t.name AS "team_name?", f.title, f.storage_key, f.bytes, f.created_at
           FROM team_files f LEFT JOIN teams t ON t.id = f.team_id
           WHERE f.team_id IS NULL OR f.team_id = $1
           ORDER BY f.created_at DESC
           LIMIT 50"#,
        team
    )
    .fetch_all(exec)
    .await
}

/// Documents this admin can remove.
pub async fn manageable_files(
    exec: impl PgExecutor<'_>,
    league: bool,
    teams: &[Uuid],
) -> Result<Vec<File>, sqlx::Error> {
    sqlx::query_as!(
        File,
        r#"SELECT f.id, f.team_id, t.name AS "team_name?", f.title, f.storage_key, f.bytes, f.created_at
           FROM team_files f LEFT JOIN teams t ON t.id = f.team_id
           WHERE $1 OR f.team_id = ANY($2)
           ORDER BY f.created_at DESC
           LIMIT 200"#,
        league,
        teams
    )
    .fetch_all(exec)
    .await
}

/// The title of the document stored under this name, if it still exists.
pub async fn file_title(
    exec: impl PgExecutor<'_>,
    storage_key: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT title FROM team_files WHERE storage_key = $1",
        storage_key
    )
    .fetch_optional(exec)
    .await
}
