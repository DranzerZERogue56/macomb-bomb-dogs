//! League and team announcements (design §13s). The league posts to everyone
//! or one team; coaches post to their own team. Public to read.
use super::PUBLIC_CACHE;
use super::admin::{one_line, rid};
use crate::extract::{parse_json, parse_query};
use crate::session::Admin;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::text::{FreeText, Slug};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    /// A team's slug: that team's posts too.
    team: Option<String>,
}

/// `GET /api/v1/announcements[?team=slug]`: league-wide posts, plus that
/// team's when asked, newest first.
pub async fn list(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    let q: ListQuery = parse_query(q.as_deref())?;
    let pool = &state.pools.read;
    let team = match q.team.as_deref() {
        None => None,
        Some(raw) => {
            let slug = Slug::parse(raw).map_err(|_| AppError::NotFound("Not found."))?;
            let t = db::public::teams(pool)
                .await?
                .into_iter()
                .find(|t| t.slug == slug.as_str())
                .ok_or(AppError::NotFound("Not found."))?;
            Some(t.id)
        }
    };
    let posts = db::announcements::list(pool, team, team.is_none(), 20).await?;
    Ok(([PUBLIC_CACHE], Json(json!({ "announcements": posts }))).into_response())
}

/// `GET /api/v1/admin/announcements`: live posts this admin can take down.
pub async fn manageable(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let posts =
        db::announcements::manageable(&state.pools.write, admin.is_league(), &admin.team_ids())
            .await?;
    Ok(Json(json!({ "announcements": posts })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostIn {
    /// Empty for a league-wide post (league admins only).
    team_id: Option<Uuid>,
    title: String,
    body: String,
    email: bool,
}

/// `POST /api/v1/admin/announcements`
pub async fn add(
    State(state): State<AppState>,
    admin: Admin,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: PostIn = parse_json(&body)?;
    match input.team_id {
        None => admin.require_league()?,
        Some(t) => admin.require_team(t)?,
    }
    let mut c = super::shared::Checker::default();
    let title = c.check("title", one_line::<120>(&input.title));
    let text = c.check("body", FreeText::<2000>::parse(&input.body));
    c.finish()?;
    let (Some(title), Some(text)) = (title, text) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let id = db::announcements::add(
        &mut tx,
        input.team_id,
        &title,
        text.as_str(),
        input.email,
        admin.session.account().uuid(),
    )
    .await?;
    if input.email {
        db::jobs::enqueue(
            &mut tx,
            db::jobs::SEND_ANNOUNCEMENT,
            &json!({ "announcement_id": id }),
        )
        .await?;
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "announcement.posted",
        "announcement",
        id,
        &["team_id", "title", "email"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `DELETE /api/v1/admin/announcements/{id}`: takes the post down.
pub async fn take_down(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    if !db::announcements::take_down(&mut tx, id, admin.session.account().uuid()).await? {
        return Err(AppError::NotFound("Not found."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "announcement.removed",
        "announcement",
        id,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
