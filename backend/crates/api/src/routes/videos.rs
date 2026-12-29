//! Team videos and game film (design §13m). Videos are YouTube links; only the
//! video's ID is kept, and the site builds the player address itself. Coaches
//! add videos for their own team and its finished games; league admins for any.
use super::admin::{one_line, rid};
use crate::extract::{parse_json, parse_query};
use crate::session::Admin;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::video::YouTubeId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    game_id: Option<Uuid>,
}

/// `GET /api/v1/videos[?game_id=]`: every team's videos, newest first, or one
/// game's film.
pub async fn list(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    let q: ListQuery = parse_query(q.as_deref())?;
    let videos = db::videos::list(&state.pools.read, q.game_id).await?;
    Ok(Json(json!({ "videos": videos })).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct VideoIn {
    link: String,
    title: String,
    /// Set for game film: the finished game it shows.
    game_id: Option<Uuid>,
}

/// `POST /api/v1/admin/teams/{id}/videos`: adds a YouTube video to a team.
pub async fn add(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let input: VideoIn = parse_json(&body)?;
    let mut c = super::shared::Checker::default();
    let id = c.check("link", YouTubeId::parse(&input.link));
    let title = c.check("title", one_line::<120>(&input.title));
    c.finish()?;
    let (Some(yt), Some(title)) = (id, title) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    if let Some(game) = input.game_id {
        let g = db::game_day::game(&state.pools.write, game).await?;
        let ok = g.is_some_and(|g| {
            g.status == "final" && (g.home_team_id == team || g.away_team_id == Some(team))
        });
        if !ok {
            return Err(AppError::field(
                "game_id",
                "Pick one of this team's finished games.",
            ));
        }
    }
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let new = db::videos::NewVideo {
        team,
        game: input.game_id,
        youtube_id: yt.as_str(),
        title: &title,
        by: admin.session.account().uuid(),
    };
    let vid = match db::videos::add(&mut tx, &new).await {
        Ok(v) => v,
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23505") => {
            return Err(AppError::field(
                "link",
                "This video is already on the team's list.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "video.added",
        "video",
        vid.uuid(),
        &["team_id", "game_id", "youtube_id", "title"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": vid, "youtube_id": yt })),
    )
        .into_response())
}

/// `DELETE /api/v1/admin/videos/{id}`: takes a video off the site.
pub async fn remove(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    // The database hides other teams' videos, so those look like "not found".
    db::videos::remove(&mut tx, id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "video.removed",
        "video",
        id,
        &["id"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
