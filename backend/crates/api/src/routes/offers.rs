//! The free agent pool and team offers (design §13f). Ben's rules:
//! - Nobody joins a team until they say yes. Team and league admins send an
//!   offer; the player accepts or declines it on their account page.
//! - The pool is everyone with a confirmed sign-up who isn't on a team.
//! - A parent or guardian must approve before a player under 18 joins: the
//!   player says yes first, then the guardian on record approves or declines.
//! - Height and weight are set by the player or their team's admins, and shown
//!   publicly only for players 18 and over.
use super::admin::{in_range, one_line, rid};
use super::game_day::check_body;
use super::shared::Checker;
use crate::extract::{parse_json, parse_query};
use crate::session::{Admin, Session};
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::game::Position;
use domain::ids::{OfferId, TeamId};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramQuery {
    program_id: Uuid,
}

/// Maps the database's refusals for offers to plain answers.
fn offer_error(e: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(d) = &e {
        match d.code().as_deref() {
            Some("23505") => {
                return AppError::Conflict("That player already has an offer from this team.");
            }
            Some("23514") => return AppError::Conflict("That player is already on a team."),
            Some("42501") => return AppError::NotFound("Not found."),
            _ => {}
        }
    }
    e.into()
}

/// `GET /api/v1/admin/teams/{id}/free-agents?program_id=`: the pool, with
/// which players this team already has an offer out to.
pub async fn free_agents(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let q: ProgramQuery = parse_query(q.as_deref())?;
    // The admin's scope, so row security shows this team's own offers.
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let pool = db::offers::free_agents(&mut *tx, TeamId::from_uuid(team), q.program_id).await?;
    tx.commit().await?;
    Ok(Json(json!({ "free_agents": pool })).into_response())
}

/// `GET /api/v1/admin/teams/{id}/offers?program_id=`
pub async fn team_offers(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let q: ProgramQuery = parse_query(q.as_deref())?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let offers = db::offers::for_team(&mut *tx, TeamId::from_uuid(team), q.program_id).await?;
    tx.commit().await?;
    Ok(Json(json!({ "offers": offers })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferIn {
    registration_id: Uuid,
    #[serde(default)]
    jersey_number: Option<i16>,
    #[serde(default)]
    position: Option<Position>,
    #[serde(default)]
    note: Option<String>,
}

/// `POST /api/v1/admin/teams/{id}/offers`: asks a free agent to join.
pub async fn add_offer(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let input: OfferIn = parse_json(&body)?;
    let mut c = Checker::default();
    if let Some(n) = input.jersey_number {
        c.check(
            "jersey_number",
            in_range(n, 0, 99, "Jersey numbers go from 0 to 99."),
        );
    }
    let note = match input.note.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => c.check("note", one_line::<300>(raw)),
    };
    c.finish()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let made = db::offers::add(
        &mut tx,
        TeamId::from_uuid(team),
        input.registration_id,
        input.jersey_number,
        input.position.map(Position::as_db),
        note.as_deref(),
        admin.session.account().uuid(),
    )
    .await
    .map_err(offer_error)?
    .ok_or(AppError::NotFound(
        "That player hasn't finished signing up.",
    ))?;
    let team_name = db::offers::team_name(&mut *tx, team)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    db::jobs::enqueue(
        &mut tx,
        db::jobs::NOTIFY_OFFER,
        &json!({
            "offer_id": made.id,
            "email": made.email,
            "full_name": made.full_name,
            "team": team_name,
            "program": made.program_name,
            "minor": made.is_minor,
        }),
    )
    .await?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "offer.sent",
        "team_offer",
        made.id.uuid(),
        &["team_id", "person_id", "jersey_number", "position", "note"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": made.id }))).into_response())
}

/// `POST /api/v1/admin/offers/{id}/withdraw`: takes back an open offer.
pub async fn withdraw(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    // Row security hides other teams' offers, so this changes nothing for them.
    let team = db::offers::withdraw(&mut tx, OfferId::from_uuid(id))
        .await?
        .ok_or(AppError::NotFound("That offer isn't open any more."))?;
    admin.require_team(team)?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "offer.withdrawn",
        "team_offer",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

// ---------- the player's side ----------

/// `GET /api/v1/me/offers`: the logged-in player's offers.
pub async fn my_offers(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Response, AppError> {
    let offers = db::offers::mine(&state.pools.write, s.account().uuid()).await?;
    Ok(Json(json!({ "offers": offers })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    accept: bool,
}

/// `POST /api/v1/me/offers/{id}`: `{"accept": true}` joins the team and
/// takes back the player's other open offers; `false` turns it down.
pub async fn answer(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: AnswerIn = parse_json(&body)?;
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    let entry = db::offers::answer(&mut tx, OfferId::from_uuid(id), account, input.accept)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.code().as_deref() == Some("23514") => {
                AppError::Conflict("This offer was already answered.")
            }
            sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => {
                AppError::Conflict("You're already on a team this season.")
            }
            _ => offer_error(e),
        })?;
    // A yes that didn't join the team is a player under 18: ask their guardian.
    let waiting = input.accept && entry.is_none();
    if waiting {
        db::jobs::enqueue(
            &mut tx,
            db::jobs::NOTIFY_OFFER_GUARDIAN,
            &json!({ "offer_id": id }),
        )
        .await?;
    }
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        match (input.accept, waiting) {
            (true, true) => "offer.player_said_yes",
            (true, false) => "offer.accepted",
            (false, _) => "offer.declined",
        },
        "team_offer",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(
        Json(json!({ "id": id, "roster_entry_id": entry, "waiting_for_guardian": waiting }))
            .into_response(),
    )
}

/// `GET /api/v1/me/guardian-offers`: offers to the children this login is
/// the parent or guardian on record for.
pub async fn guardian_offers(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Response, AppError> {
    let offers = db::offers::for_guardian(&state.pools.write, s.account().uuid()).await?;
    Ok(Json(json!({ "offers": offers })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveIn {
    approve: bool,
}

/// `POST /api/v1/me/guardian-offers/{id}`: `{"approve": true}` lets the
/// player join; `false` turns the offer down. Only after the player said yes.
pub async fn guardian_answer(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ApproveIn = parse_json(&body)?;
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    let entry =
        db::offers::guardian_answer(&mut tx, OfferId::from_uuid(id), account, input.approve)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(d) if d.code().as_deref() == Some("23514") => {
                    AppError::Conflict("This offer isn't waiting for your answer.")
                }
                sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => {
                    AppError::Conflict("Your player is already on a team this season.")
                }
                _ => offer_error(e),
            })?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        if input.approve {
            "offer.guardian_approved"
        } else {
            "offer.guardian_declined"
        },
        "team_offer",
        id,
        &["status"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "roster_entry_id": entry })).into_response())
}

/// `GET /api/v1/me/body`: the player's own height and weight. `player` is
/// false when the account has no sign-up yet, so there's nothing to set.
pub async fn my_body(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Response, AppError> {
    let body = db::offers::my_body(&state.pools.write, s.account().uuid()).await?;
    Ok(Json(match body {
        Some(b) => json!({ "player": true, "height_in": b.height_in, "weight_lb": b.weight_lb }),
        None => json!({ "player": false, "height_in": null, "weight_lb": null }),
    })
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyIn {
    height_in: Option<i64>,
    weight_lb: Option<i64>,
}

/// `PUT /api/v1/me/body`: the player sets their own height and weight;
/// `null` clears one.
pub async fn set_my_body(
    State(state): State<AppState>,
    Session(s): Session,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: BodyIn = parse_json(&body)?;
    let mut c = Checker::default();
    let (height, weight) = check_body(&mut c, input.height_in, input.weight_lb);
    c.finish()?;
    let account = s.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    if !db::offers::set_my_body(&mut tx, account, height, weight).await? {
        return Err(AppError::NotFound(
            "Sign up for a season first, then you can add your height and weight.",
        ));
    }
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        "player.body_updated",
        "account",
        account,
        &["height_in", "weight_lb"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "height_in": height, "weight_lb": weight })).into_response())
}
