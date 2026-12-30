//! League leaders, player cards and highlight clips (design §13q).
//! Cards are for adults only: an under-18 roster spot looks like it doesn't exist.
use super::PUBLIC_CACHE;
use super::admin::{one_line, rid};
use super::game_day::position_short;
use crate::extract::parse_json;
use crate::session::Admin;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::body::Height;
use domain::leaders::{Candidate, tenths, top};
use domain::video::YouTubeId;
use serde::Deserialize;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const NOT_FOUND: AppError = AppError::NotFound("Not found.");

fn count(n: i64) -> u32 {
    u32::try_from(n).unwrap_or(0)
}

/// `GET /api/v1/leaders`: top 5 per game for points, 3-pointers and free
/// throws this season. Under-18s show by short name but never link to a card.
pub async fn leaders(State(state): State<AppState>) -> Result<Response, AppError> {
    let pool = &state.pools.read;
    let Some(program) = db::standings::current_program(pool).await? else {
        return Ok((
            [PUBLIC_CACHE],
            Json(json!({ "program": null, "points": [], "threes": [], "free_throws": [] })),
        )
            .into_response());
    };
    let lines = db::players::season_lines(pool, program.id).await?;
    let board = |stat: fn(&db::players::SeasonLine) -> i64| -> Vec<Value> {
        let cands: Vec<Candidate<usize>> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| Candidate {
                key: i,
                name: l.public_name.clone(),
                team_games: count(l.team_games),
                played: count(l.played),
                total: count(stat(l)),
            })
            .collect();
        top(&cands, 5)
            .iter()
            .filter_map(|ld| {
                let l = lines.get(ld.key)?;
                Some(json!({
                    "roster_id": l.adult.then_some(l.roster_id),
                    "name": l.public_name,
                    "team_slug": l.team_slug,
                    "total": ld.total,
                    "played": ld.played,
                    "per_game_tenths": ld.per_game_tenths,
                }))
            })
            .collect()
    };
    Ok((
        [PUBLIC_CACHE],
        Json(json!({
            "program": { "slug": program.slug, "name": program.name },
            "points": board(|l| l.points),
            "threes": board(|l| l.fg3),
            "free_throws": board(|l| l.ftm),
        })),
    )
        .into_response())
}

/// `GET /api/v1/players/{roster_id}`: an adult's card. Short name only.
pub async fn card(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let Ok(Path(id)) = id else {
        return Err(NOT_FOUND);
    };
    let pool = &state.pools.read;
    let head = db::players::card_head(pool, id).await?.ok_or(NOT_FOUND)?;
    if !head.adult {
        return Err(NOT_FOUND);
    }
    let log = db::players::game_log(pool, head.team_id, head.program_id, head.person_id).await?;
    let career = db::players::career(pool, head.person_id).await?;
    let clip = db::players::highlight(pool, head.person_id, head.program_id).await?;

    let played: Vec<_> = log.iter().filter(|g| g.points > 0).collect();
    let games = count(i64::try_from(played.len()).unwrap_or(0));
    let sum = |f: fn(&db::players::LogGame) -> i64| count(played.iter().map(|g| f(g)).sum());
    let averages = json!({
        "games": games,
        "points_tenths": tenths(sum(|g| g.points), games),
        "threes_tenths": tenths(sum(|g| g.fg3), games),
        "free_throws_tenths": tenths(sum(|g| g.ftm), games),
    });
    let log_out: Vec<_> = log
        .iter()
        .map(|g| {
            let result = match (g.team_score, g.opponent_score) {
                (Some(a), Some(b)) if a > b => "W",
                (Some(a), Some(b)) if a < b => "L",
                (Some(_), Some(_)) => "T",
                _ => "",
            };
            json!({
                "game_id": g.game_id,
                "starts_at": g.starts_at.format(&Rfc3339).unwrap_or_default(),
                "home": g.home,
                "opponent": g.opponent,
                "result": result,
                "team_score": g.team_score,
                "opponent_score": g.opponent_score,
                "points": g.points,
                "fg3": g.fg3,
                "ftm": g.ftm,
            })
        })
        .collect();
    let career_out: Vec<_> = career
        .iter()
        .map(|s| {
            json!({
                "season": s.program_name,
                "team": s.team_name,
                "games": s.played,
                "points": s.points,
                "points_tenths": tenths(count(s.points), count(s.played)),
                "fg3": s.fg3,
                "ftm": s.ftm,
            })
        })
        .collect();
    Ok((
        [PUBLIC_CACHE],
        Json(json!({
            "player": {
                "roster_id": head.roster_id,
                "name": head.public_name,
                "number": head.jersey_number,
                "position": position_short(head.position.as_deref()),
                "height": head.height_in.and_then(|h| Height::new(i64::from(h)).ok()).map(Height::label),
                "weight_lb": head.weight_lb,
                "season": head.program_name,
                "team": { "slug": head.team_slug, "name": head.team_name, "accent_hex": head.accent_hex },
            },
            "averages": averages,
            "game_log": log_out,
            "career": career_out,
            "highlight": clip.map(|c| json!({ "youtube_id": c.youtube_id, "title": c.title })),
        })),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HighlightIn {
    link: String,
    title: String,
}

/// `PUT /api/v1/admin/roster/{id}/highlight`: the player's team admins or the league.
pub async fn set_highlight(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: HighlightIn = parse_json(&body)?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let (team, person, program) = db::players::roster_owner(&mut *tx, id)
        .await?
        .ok_or(NOT_FOUND)?;
    admin.require_team(team)?;
    let mut c = super::shared::Checker::default();
    let yt = c.check("link", YouTubeId::parse(&input.link));
    let title = c.check("title", one_line::<120>(&input.title));
    c.finish()?;
    let (Some(yt), Some(title)) = (yt, title) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    db::players::set_highlight(
        &mut tx,
        person,
        program,
        yt.as_str(),
        &title,
        admin.session.account().uuid(),
    )
    .await?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "highlight.set",
        "roster_entry",
        id,
        &["youtube_id", "title"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "youtube_id": yt.as_str(), "title": title })).into_response())
}

/// `DELETE /api/v1/admin/roster/{id}/highlight`
pub async fn remove_highlight(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let (team, person, program) = db::players::roster_owner(&mut *tx, id)
        .await?
        .ok_or(NOT_FOUND)?;
    admin.require_team(team)?;
    if !db::players::remove_highlight(&mut tx, person, program).await? {
        return Err(NOT_FOUND);
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "highlight.removed",
        "roster_entry",
        id,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}
