//! Calendar feeds (design §13n). Phones and Google Calendar subscribe once and
//! check back about every hour, so schedule changes show up on their own.
//! - `league.ics`: every game. `teams/{slug}.ics`: one team's games.
//! - `me/{token}.ics`: a player's own games, by a secret link they can replace.
use crate::session::Session;
use crate::{AppError, AppState, tokens};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use domain::ical::{Event, calendar};
use serde_json::json;
use time::{Duration, OffsetDateTime};

const GAME_LENGTH: Duration = Duration::hours(2);

fn ics_response(body: String, private: bool) -> Response {
    let mut r = body.into_response();
    let h = r.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/calendar; charset=utf-8"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(if private {
            "private, max-age=300"
        } else {
            "public, max-age=300, s-maxage=300"
        }),
    );
    r
}

fn render(state: &AppState, name: &str, games: &[db::calendar::FeedGame]) -> String {
    let site = state.config.public_site_url.trim_end_matches('/');
    let rows: Vec<(String, String, String)> = games
        .iter()
        .map(|g| {
            let away = g.away_team.as_deref().unwrap_or("TBA");
            let mut summary = format!("{} vs {away}", g.home_team);
            match g.status.as_str() {
                "postponed" => summary.push_str(" (postponed)"),
                "cancelled" => summary.push_str(" (cancelled)"),
                _ => {}
            }
            let url = format!("{site}/game?id={}", g.id);
            let description = format!("Game page, live score and box score: {url}");
            (summary, url, description)
        })
        .collect();
    let events: Vec<Event<'_>> = games
        .iter()
        .zip(&rows)
        .map(|(g, (summary, url, description))| Event {
            uid: format!("game-{}@lba", g.id),
            start: g.starts_at,
            end: g.starts_at.saturating_add(GAME_LENGTH),
            summary,
            location: &g.venue,
            description,
            url,
            cancelled: g.status == "cancelled",
            sequence: g.sequence,
        })
        .collect();
    calendar(name, OffsetDateTime::now_utc(), &events)
}

/// `GET /api/v1/calendar/league.ics`
pub async fn league(State(state): State<AppState>) -> Result<Response, AppError> {
    let games = db::calendar::games(&state.pools.read, None).await?;
    Ok(ics_response(render(&state, "LBA games", &games), false))
}

/// `GET /api/v1/calendar/teams/{slug}.ics`
pub async fn team(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
    let slug = file
        .strip_suffix(".ics")
        .and_then(|s| domain::Slug::parse(s).ok())
        .ok_or(AppError::NotFound("Not found."))?;
    let name = db::calendar::team_name(&state.pools.read, slug.as_str())
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let games = db::calendar::games(&state.pools.read, Some(slug.as_str())).await?;
    Ok(ics_response(
        render(&state, &format!("{name} games (LBA)"), &games),
        false,
    ))
}

/// `GET /api/v1/calendar/me/{token}.ics`: a player's own games.
pub async fn mine(
    State(state): State<AppState>,
    Path(file): Path<String>,
) -> Result<Response, AppError> {
    let hash = file
        .strip_suffix(".ics")
        .and_then(tokens::token_hash)
        .ok_or(AppError::NotFound("Not found."))?;
    let account = db::calendar::account_for(&state.pools.write, &hash)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let games = db::calendar::my_games(&state.pools.write, account).await?;
    Ok(ics_response(render(&state, "My LBA games", &games), true))
}

/// `POST /api/v1/me/calendar`: makes the private link (a new one each time;
/// the old link stops working).
pub async fn new_link(State(state): State<AppState>, s: Session) -> Result<Response, AppError> {
    let (text, hash) = tokens::new_token();
    let account = s.0.account().uuid();
    db::calendar::set_token(&state.pools.write, account, &hash).await?;
    let mut tx = state.pools.write.begin().await?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        "calendar.link_made",
        "account",
        account,
        &["calendar_token"],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "path": format!("/api/v1/calendar/me/{text}.ics") })).into_response())
}
