//! One-tap In / Out from a reminder email, email settings and stop links
//! (design §13r). The In / Out page sends the answer with JavaScript, so
//! email scanners that open links can't answer for anyone.
use super::admin::one_line;
use crate::extract::parse_json;
use crate::session::Session;
use crate::tokens::token_hash;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use domain::game::Availability;
use serde::Deserialize;
use serde_json::json;
use time::format_description::well_known::Rfc3339;

const GONE: AppError = AppError::NotFound(
    "This link has stopped working. The game may have started, or a newer reminder replaced it.",
);

/// A note with an answer: empty means none.
pub(super) fn answer_note(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => one_line::<80>(s)
            .map(Some)
            .map_err(|e| AppError::field("note", e.0)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    token: String,
    /// Leave out to just look.
    status: Option<Availability>,
    note: Option<String>,
}

/// `POST /api/v1/answer`: In or Out from the email link, no login needed,
/// until tip-off. Answers with the player's first name and the game.
pub async fn answer(State(state): State<AppState>, body: Bytes) -> Result<Response, AppError> {
    let input: AnswerIn = parse_json(&body)?;
    let hash = token_hash(&input.token).ok_or(GONE)?;
    let pool = &state.pools.write;
    let link = db::reminders::answer_link(pool, &hash).await?.ok_or(GONE)?;
    let (mut status, mut note) = (link.status.clone(), link.note.clone());
    if let Some(s) = input.status {
        if !db::game_day::can_answer(pool, link.game_id, link.person_id).await? {
            return Err(GONE);
        }
        let n = answer_note(input.note.as_deref())?;
        db::game_day::set_answer(pool, link.game_id, link.person_id, s.as_db(), n.as_deref())
            .await?;
        status = Some(s.as_db().to_owned());
        note = n;
    }
    let first = link
        .full_name
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_owned();
    Ok(Json(json!({
        "first_name": first,
        "status": status,
        "note": note,
        "game": {
            "id": link.game_id,
            "starts_at": link.starts_at.format(&Rfc3339).unwrap_or_default(),
            "venue": link.venue,
            "home_team": link.home_team,
            "away_team": link.away_team,
        },
    }))
    .into_response())
}

async fn my_person(state: &AppState, s: &Session) -> Result<uuid::Uuid, AppError> {
    db::game_day::person_for_account(&state.pools.write, s.0.account().uuid())
        .await?
        .ok_or(AppError::NotFound("Not found."))
}

/// `GET /api/v1/me/email-prefs`: only for players (people on a roster list).
pub async fn get_prefs(State(state): State<AppState>, s: Session) -> Result<Response, AppError> {
    let person = my_person(&state, &s).await?;
    let (reminders, announcements) = db::reminders::prefs(&state.pools.write, person).await?;
    Ok(Json(json!({ "reminders": reminders, "announcements": announcements })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefsIn {
    reminders: bool,
    announcements: bool,
}

/// `PUT /api/v1/me/email-prefs`
pub async fn set_prefs(
    State(state): State<AppState>,
    s: Session,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: PrefsIn = parse_json(&body)?;
    let person = my_person(&state, &s).await?;
    db::reminders::set_prefs(
        &state.pools.write,
        person,
        input.reminders,
        input.announcements,
    )
    .await?;
    Ok(
        Json(json!({ "reminders": input.reminders, "announcements": input.announcements }))
            .into_response(),
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnsubscribeIn {
    token: String,
}

/// `POST /api/v1/unsubscribe`: the "stop these emails" link, no login needed.
pub async fn unsubscribe(State(state): State<AppState>, body: Bytes) -> Result<Response, AppError> {
    let input: UnsubscribeIn = parse_json(&body)?;
    let bad = || {
        AppError::NotFound("This link doesn't work. You can change your emails on your profile.")
    };
    let hash = token_hash(&input.token).ok_or_else(bad)?;
    let mut conn = state.pools.write.acquire().await?;
    let kind = db::reminders::unsubscribe(&mut conn, &hash)
        .await?
        .ok_or_else(bad)?;
    Ok(Json(json!({ "stopped": kind })).into_response())
}
