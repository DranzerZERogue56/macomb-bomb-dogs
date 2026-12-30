//! Players leaving or moving teams (design §13i). Ben's rules:
//! - The player asks from their profile: leave the team, or move to a named team.
//! - Their current team's manager approves; for a move, the new team's manager
//!   approves too; a parent or guardian approves for a player under 18.
//! - Once every approval is in, the player moves in one step. Points already
//!   scored stay with the old team. The player can cancel while it's open.
use super::admin::{one_line, rid};
use super::shared::Checker;
use crate::extract::parse_json;
use crate::session::{Admin, Session};
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::ids::MoveId;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

/// Maps the database's refusals to plain answers.
fn move_error(e: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(d) = &e {
        match d.code().as_deref() {
            Some("23505") => {
                return AppError::Conflict(
                    "You already have a request waiting. Cancel it first to ask again.",
                );
            }
            Some("23514") => return AppError::Conflict("This request was already answered."),
            Some("42501") => return AppError::NotFound("Not found."),
            _ => {}
        }
    }
    e.into()
}

async fn notify(tx: &mut sqlx::PgConnection, id: Uuid, event: &str) -> Result<(), AppError> {
    db::jobs::enqueue(
        tx,
        db::jobs::NOTIFY_MOVE,
        &json!({ "move_id": id, "event": event }),
    )
    .await?;
    Ok(())
}

// ---------- the player's side ----------

/// `GET /api/v1/me/moves`: the player's requests, plus the teams they could move to.
pub async fn my_moves(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Response, AppError> {
    let moves = db::moves::mine(&state.pools.write, s.account().uuid()).await?;
    let teams: Vec<_> = db::public::teams(&state.pools.read)
        .await?
        .into_iter()
        .map(|t| json!({ "slug": t.slug, "name": t.name }))
        .collect();
    Ok(Json(json!({ "moves": moves, "teams": teams })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveIn {
    /// Empty means "leave the team".
    to_team: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// `POST /api/v1/me/moves`: `{"to_team": "slug"}` asks to move; `null` asks to leave.
pub async fn request(
    State(state): State<AppState>,
    Session(s): Session,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: MoveIn = parse_json(&body)?;
    let mut c = Checker::default();
    let note = match input.note.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => c.check("note", one_line::<300>(raw)),
    };
    let to_slug = input
        .to_team
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let to_slug = match to_slug {
        Some(t) => c.check("to_team", domain::Slug::parse(t)),
        None => None,
    };
    c.finish()?;
    let to = match to_slug {
        Some(slug) => Some(
            db::game_day::team(&state.pools.write, slug.as_str())
                .await?
                .ok_or(AppError::NotFound("We don't have that team."))?
                .id,
        ),
        None => None,
    };
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    let id = db::moves::request(&mut tx, account, to, note.as_deref())
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.code().as_deref() == Some("42501") => {
                AppError::NotFound("You need to be on a team to ask to leave it.")
            }
            sqlx::Error::Database(d) if d.code().as_deref() == Some("23514") => {
                AppError::Conflict("You're already on that team.")
            }
            _ => move_error(e),
        })?;
    notify(&mut tx, id.uuid(), "requested").await?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        if to.is_some() {
            "move.requested"
        } else {
            "move.leave_requested"
        },
        "team_move",
        id.uuid(),
        &["to_team_id", "note"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `POST /api/v1/me/moves/{id}/cancel`: takes back an open request.
pub async fn cancel(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    db::moves::cancel(&mut tx, account, MoveId::from_uuid(id))
        .await
        .map_err(move_error)?;
    notify(&mut tx, id, "cancelled").await?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        "move.cancelled",
        "team_move",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveIn {
    approve: bool,
}

/// `GET /api/v1/me/guardian-moves`: requests from the children this login
/// is the parent or guardian on record for.
pub async fn guardian_moves(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Response, AppError> {
    let moves = db::moves::for_guardian(&state.pools.write, s.account().uuid()).await?;
    Ok(Json(json!({ "moves": moves })).into_response())
}

/// `POST /api/v1/me/guardian-moves/{id}`: `{"approve": true|false}`.
pub async fn guardian_answer(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ApproveIn = parse_json(&body)?;
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    let result = db::moves::guardian_answer(&mut tx, account, MoveId::from_uuid(id), input.approve)
        .await
        .map_err(move_error)?;
    if result != "waiting" {
        notify(&mut tx, id, &result).await?;
    }
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        if input.approve {
            "move.guardian_approved"
        } else {
            "move.guardian_declined"
        },
        "team_move",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "result": result })).into_response())
}

// ---------- managers ----------

/// `GET /api/v1/admin/teams/{id}/moves`: requests to leave or join this team.
pub async fn team_moves(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let moves = db::moves::for_team(&mut tx, team).await?;
    tx.commit().await?;
    Ok(Json(json!({ "moves": moves })).into_response())
}

/// `POST /api/v1/admin/teams/{id}/moves/{move_id}`: `{"approve": true|false}`,
/// answering for this team's side of the request.
pub async fn manager_answer(
    State(state): State<AppState>,
    admin: Admin,
    Path((team, id)): Path<(Uuid, Uuid)>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let input: ApproveIn = parse_json(&body)?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let result = db::moves::manager_answer(&mut tx, MoveId::from_uuid(id), team, input.approve)
        .await
        .map_err(move_error)?;
    if result != "waiting" {
        notify(&mut tx, id, &result).await?;
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        if input.approve {
            "move.team_approved"
        } else {
            "move.team_declined"
        },
        "team_move",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "result": result })).into_response())
}
