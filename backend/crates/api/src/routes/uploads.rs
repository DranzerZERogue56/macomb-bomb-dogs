//! Uploads and public documents (design §18). A file is checked quickly,
//! saved in the queue and answered with `202`; the worker does the rest.
use super::PUBLIC_CACHE;
use super::admin::{one_line, rid};
use crate::extract::{IdempotencyKey, parse_query};
use crate::idempotent;
use crate::media;
use crate::session::Admin;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::text::Slug;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// Most uploads one team (or the league) can have waiting at once.
const MAX_WAITING: i64 = 20;

/// A file that passed the quick checks.
pub(crate) struct Incoming<'a> {
    pub team: Option<Uuid>,
    pub kind: &'a str,
    pub content_type: &'a str,
    pub label: &'a str,
    pub game: Option<Uuid>,
    pub body: &'a Bytes,
}

/// Saves the upload and its job in one step, and answers "queued".
/// The caller has already checked permission and that the bytes look right.
pub(crate) async fn enqueue(
    state: &AppState,
    admin: &Admin,
    key: Uuid,
    file: Incoming<'_>,
) -> Result<Response, AppError> {
    let Incoming {
        team,
        kind,
        content_type,
        label,
        game,
        body,
    } = file;
    let hash = crate::tokens::sha256(
        &[
            body.as_ref(),
            kind.as_bytes(),
            label.as_bytes(),
            team.map(|t| *t.as_bytes()).unwrap_or_default().as_slice(),
            game.map(|g| *g.as_bytes()).unwrap_or_default().as_slice(),
        ]
        .concat(),
    );
    idempotent::run(
        state,
        &admin.owner(),
        "admin.upload",
        key,
        &hash,
        || async {
            if db::uploads::waiting(&state.pools.write, team).await? >= MAX_WAITING {
                return Err(AppError::Conflict(
                    "Several uploads are still processing. Wait a minute and try again.",
                ));
            }
            let id = Uuid::now_v7();
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let upload = db::uploads::NewUpload {
                id,
                team,
                kind,
                data: body,
                content_type,
                label,
                game,
                by: admin.session.account().uuid(),
            };
            db::uploads::add(&mut tx, &upload).await?;
            db::jobs::enqueue(
                &mut tx,
                db::jobs::PROCESS_UPLOAD,
                &json!({ "upload_id": id }),
            )
            .await?;
            let action = format!("{kind}.uploaded");
            db::audit::record(
                &mut tx,
                &admin.actor(),
                &action,
                "upload",
                id,
                &["team_id", "label"],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok((
                StatusCode::ACCEPTED,
                json!({ "id": id, "status": "queued" }),
            ))
        },
    )
    .await
}

fn status_json(u: &db::uploads::Status) -> Value {
    json!({
        "id": u.id,
        "team_id": u.team_id,
        "kind": u.kind,
        "status": u.status,
        "error": u.error,
        "label": u.label,
        "result_id": u.result_id,
        "url": u.storage_key.as_ref().map(|k| format!("/media/{k}")),
        "width": u.width,
        "height": u.height,
    })
}

/// `GET /api/v1/admin/uploads`: this admin's recent uploads and how they went.
pub async fn recent(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let list = db::uploads::statuses(
        &state.pools.write,
        admin.is_league(),
        &admin.team_ids(),
        None,
    )
    .await?;
    let list: Vec<Value> = list.iter().map(status_json).collect();
    Ok(Json(json!({ "uploads": list })).into_response())
}

/// `GET /api/v1/admin/uploads/{id}`
pub async fn status(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let list = db::uploads::statuses(
        &state.pools.write,
        admin.is_league(),
        &admin.team_ids(),
        Some(id),
    )
    .await?;
    let u = list.first().ok_or(AppError::NotFound("Not found."))?;
    Ok(Json(status_json(u)).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileQuery {
    title: String,
    /// Empty: a league-wide document (league admins only).
    team_id: Option<Uuid>,
}

/// `POST /api/v1/admin/files?title=...&team_id=...`: the body is the PDF.
pub async fn upload_file(
    State(state): State<AppState>,
    admin: Admin,
    RawQuery(q): RawQuery,
    IdempotencyKey(key): IdempotencyKey,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    let q: FileQuery = parse_query(q.as_deref())?;
    match q.team_id {
        None => admin.require_league()?,
        Some(t) => admin.require_team(t)?,
    }
    let title = one_line::<120>(&q.title).map_err(|e| AppError::field("title", e.0))?;
    let kind = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    if kind != Some("application/pdf") {
        return Err(AppError::UnsupportedMediaType);
    }
    if !media::looks_like_pdf(&body) {
        return Err(AppError::field("file", "That file isn't a PDF."));
    }
    let file = Incoming {
        team: q.team_id,
        kind: db::uploads::PDF,
        content_type: "application/pdf",
        label: &title,
        game: None,
        body: &body,
    };
    enqueue(&state, &admin, key, file).await
}

fn file_json(f: &db::uploads::File) -> Value {
    json!({
        "id": f.id,
        "team_id": f.team_id,
        "team_name": f.team_name,
        "title": f.title,
        "url": format!("/media/{}", f.storage_key),
        "bytes": f.bytes,
        "created_at": f.created_at.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
    })
}

/// `GET /api/v1/admin/files`: documents this admin can remove.
pub async fn manageable(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let list =
        db::uploads::manageable_files(&state.pools.write, admin.is_league(), &admin.team_ids())
            .await?;
    let list: Vec<Value> = list.iter().map(file_json).collect();
    Ok(Json(json!({ "files": list })).into_response())
}

/// `DELETE /api/v1/admin/files/{id}`
pub async fn delete_file(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let key = db::uploads::delete_file(&mut tx, id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "pdf.deleted",
        "file",
        id,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    if let Err(e) = state.media.delete(&key).await {
        tracing::warn!(error = %e, "could not remove document file");
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    team: Option<String>,
}

/// `GET /api/v1/files[?team=slug]` (public): league documents, plus a team's.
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
    let list: Vec<Value> = db::uploads::files(pool, team)
        .await?
        .iter()
        .map(file_json)
        .collect();
    Ok(([PUBLIC_CACHE], Json(json!({ "files": list }))).into_response())
}
