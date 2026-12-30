//! Public information (read pool; may be cached by Cloudflare for a minute).
use super::PUBLIC_CACHE;
use crate::extract::parse_query;
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::{Path, RawQuery, State};
use domain::ids::ProgramId;
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Serialize)]
pub struct TeamOut {
    slug: String,
    name: String,
    accent_hex: Option<String>,
}

pub async fn teams(
    State(state): State<AppState>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<serde_json::Value>,
    ),
    AppError,
> {
    let teams: Vec<TeamOut> = db::public::teams(&state.pools.read)
        .await?
        .into_iter()
        .map(|t| TeamOut {
            slug: t.slug,
            name: t.name,
            accent_hex: t.accent_hex,
        })
        .collect();
    Ok(([PUBLIC_CACHE], Json(serde_json::json!({ "teams": teams }))))
}

#[derive(Serialize)]
pub struct GameOut {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    venue: String,
    status: String,
    period: Option<i16>,
    home_slug: String,
    away_slug: Option<String>,
    home_team: String,
    /// Empty means "to be announced".
    away_team: Option<String>,
    home_score: Option<i32>,
    away_score: Option<i32>,
}

impl From<db::public::Game> for GameOut {
    fn from(g: db::public::Game) -> Self {
        Self {
            id: g.id,
            starts_at: g.starts_at,
            venue: g.venue,
            status: g.status,
            period: g.period,
            home_slug: g.home_slug,
            away_slug: g.away_slug,
            home_team: g.home_team,
            away_team: g.away_team,
            home_score: g.home_score,
            away_score: g.away_score,
        }
    }
}

pub async fn next_game(
    State(state): State<AppState>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<serde_json::Value>,
    ),
    AppError,
> {
    let game = db::public::next_game(&state.pools.read)
        .await?
        .map(GameOut::from);
    Ok(([PUBLIC_CACHE], Json(serde_json::json!({ "game": game }))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GamesQuery {
    program: Option<String>,
    team: Option<String>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    after_starts_at: Option<OffsetDateTime>,
    after_id: Option<Uuid>,
    limit: Option<u8>,
}

/// The schedule, 50 games at a time (at most 100).
pub async fn games(
    State(state): State<AppState>,
    RawQuery(q): RawQuery,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<serde_json::Value>,
    ),
    AppError,
> {
    let q: GamesQuery = parse_query(q.as_deref())?;
    let program = match q.program.as_deref() {
        Some(p) => Some(domain::Slug::parse(p).map_err(|e| AppError::field("program", e.0))?),
        None => None,
    };
    let team = match q.team.as_deref() {
        Some(t) => Some(domain::Slug::parse(t).map_err(|e| AppError::field("team", e.0))?),
        None => None,
    };
    let after = match (q.after_starts_at, q.after_id) {
        (Some(t), Some(id)) => Some((t, id)),
        (None, None) => None,
        _ => {
            return Err(AppError::field(
                "after_id",
                "Use after_starts_at and after_id together.",
            ));
        }
    };
    let limit = i64::from(q.limit.unwrap_or(50).clamp(1, 100));
    let games: Vec<GameOut> = db::public::games(
        &state.pools.read,
        program.as_ref().map(domain::Slug::as_str),
        team.as_ref().map(domain::Slug::as_str),
        after,
        limit,
    )
    .await?
    .into_iter()
    .map(GameOut::from)
    .collect();
    Ok(([PUBLIC_CACHE], Json(serde_json::json!({ "games": games }))))
}

#[derive(Serialize)]
struct ProgramOut {
    id: Uuid,
    kind: String,
    slug: String,
    name: String,
    #[serde(serialize_with = "db::schedule::ymd")]
    starts_on: Date,
    #[serde(with = "time::serde::rfc3339")]
    registration_closes_at: OffsetDateTime,
    fee_cents: i64,
    spots_left: Option<i32>,
    capacity: Option<i32>,
    venue: Option<String>,
    details: Option<String>,
}

pub async fn programs(
    State(state): State<AppState>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<serde_json::Value>,
    ),
    AppError,
> {
    let programs: Vec<ProgramOut> = db::public::open_programs(&state.pools.read)
        .await?
        .into_iter()
        .map(|p| ProgramOut {
            id: p.id,
            kind: p.kind,
            slug: p.slug,
            name: p.name,
            starts_on: p.starts_on,
            registration_closes_at: p.registration_closes_at,
            fee_cents: p.fee_cents,
            spots_left: p.spots_left,
            capacity: p.capacity,
            venue: p.venue,
            details: p.details,
        })
        .collect();
    Ok((
        [PUBLIC_CACHE],
        Json(serde_json::json!({ "programs": programs })),
    ))
}

#[derive(Serialize)]
pub(crate) struct DocumentOut {
    pub id: Uuid,
    pub kind: domain::kinds::DocumentKind,
    pub version: i32,
    pub title: String,
    pub body_text: String,
}

impl From<db::documents::CurrentDocument> for DocumentOut {
    fn from(d: db::documents::CurrentDocument) -> Self {
        Self {
            id: d.id.uuid(),
            kind: d.kind,
            version: d.version,
            title: d.title,
            body_text: d.body_text,
        }
    }
}

/// The forms an adult signs for this program (latest versions).
pub async fn program_documents(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<
    (
        [(axum::http::HeaderName, &'static str); 1],
        Json<serde_json::Value>,
    ),
    AppError,
> {
    let Ok(Path(id)) = id else {
        return Err(AppError::NotFound("Not found."));
    };
    let docs: Vec<DocumentOut> =
        db::documents::current_for_program(&state.pools.read, ProgramId::from_uuid(id), false)
            .await?
            .into_iter()
            .map(DocumentOut::from)
            .collect();
    Ok((
        [PUBLIC_CACHE],
        Json(serde_json::json!({ "documents": docs })),
    ))
}

/// `GET /api/v1/photos`: every team's photos for the gallery, newest first.
pub async fn gallery(State(state): State<AppState>) -> Result<axum::response::Response, AppError> {
    use axum::response::IntoResponse;
    let photos: Vec<_> = db::public::gallery(&state.pools.read)
        .await?
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id,
                "url": format!("/media/{}", p.storage_key),
                "width": p.width,
                "height": p.height,
                "alt_text": p.alt_text,
                "team_slug": p.team_slug,
                "team_name": p.team_name,
                "created_at": p.created_at.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
            })
        })
        .collect();
    Ok((
        [PUBLIC_CACHE],
        Json(serde_json::json!({ "photos": photos })),
    )
        .into_response())
}
