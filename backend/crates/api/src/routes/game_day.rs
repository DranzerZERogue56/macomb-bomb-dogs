//! Game day (design §13d). Three views of the same games and teams:
//! - guests: schedule, live scoreboard, box score and roster with "Jordan S." names;
//! - the team's own players: whole names, notes from the manager, their own
//!   stats, and saying in or out for the next games;
//! - managers (team admins), league admins and scorekeepers: the live scorebook,
//!   notes, positions and numbers, and who keeps score.
//!
//! Promises:
//! - Guests never receive a full name, email or phone number.
//! - Only a game's scorekeepers, its two teams' admins and league admins can
//!   change its score, and only while it's live. The database checks again.
//! - A basket is worth 1, 2 or 3 points, for a player on one of the two teams.
//! - A retried tap never counts twice (idempotency key), and undo only marks a
//!   basket void, so the score is always the sum of what's left.
//! - Players can answer in/out only for themselves, only for their team's
//!   upcoming games.
use super::PUBLIC_CACHE;
use super::admin::{in_range, rid};
use super::shared::{Checker, request_hash};
use crate::extract::{IdempotencyKey, parse_json};
use crate::session::{Admin, Session};
use crate::{AppError, AppState, idempotent};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use db::game_day::{GameDetail, StatLine};
use domain::Email;
use domain::body::{Height, Weight};
use domain::game::{Availability, ClockAction, Period, Points, Position};
use domain::kinds::GameStatus;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use uuid::Uuid;

/// While a game is live, browsers and Cloudflare may keep a copy for 2 seconds only.
const LIVE_CACHE: (header::HeaderName, &str) =
    (header::CACHE_CONTROL, "public, max-age=2, s-maxage=2");

fn not_found() -> AppError {
    AppError::NotFound("Not found.")
}

fn path_uuid(
    p: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Uuid, AppError> {
    p.map(|Path(id)| id).map_err(|_| not_found())
}

pub(super) fn position_short(p: Option<&str>) -> Option<&'static str> {
    p.and_then(|p| Position::from_db(p).ok())
        .map(Position::short)
}

// ---------- shared shapes ----------

#[derive(Serialize)]
struct Side {
    slug: String,
    name: String,
    score: Option<i32>,
}

#[derive(Serialize)]
struct GameHead {
    id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: time::OffsetDateTime,
    venue: String,
    status: String,
    period: Option<i16>,
    period_label: Option<String>,
    home: Side,
    /// Empty means "to be announced".
    away: Option<Side>,
}

impl From<&GameDetail> for GameHead {
    fn from(g: &GameDetail) -> Self {
        Self {
            id: g.id,
            starts_at: g.starts_at,
            venue: g.venue.clone(),
            status: g.status.clone(),
            period: g.period,
            period_label: g
                .period
                .and_then(|p| Period::new(i64::from(p)).ok())
                .map(Period::label),
            home: Side {
                slug: g.home_slug.clone(),
                name: g.home_team.clone(),
                score: g.home_score,
            },
            away: match (&g.away_slug, &g.away_team) {
                (Some(slug), Some(name)) => Some(Side {
                    slug: slug.clone(),
                    name: name.clone(),
                    score: g.away_score,
                }),
                _ => None,
            },
        }
    }
}

/// A player's line as guests see it. No person ID, no full name.
#[derive(Serialize)]
struct LineOut {
    roster_id: Uuid,
    name: String,
    number: Option<i16>,
    position: Option<&'static str>,
    /// `6' 2"`, adults only.
    height: Option<String>,
    weight_lb: Option<i16>,
    /// Has a public player card.
    adult: bool,
    ftm: i64,
    fg2: i64,
    fg3: i64,
    points: i64,
}

impl From<&StatLine> for LineOut {
    fn from(l: &StatLine) -> Self {
        Self {
            roster_id: l.roster_id,
            name: l.public_name.clone(),
            number: l.jersey_number,
            position: position_short(l.position.as_deref()),
            height: l
                .height_in
                .and_then(|h| Height::new(i64::from(h)).ok())
                .map(Height::label),
            weight_lb: l.weight_lb,
            adult: l.adult,
            ftm: l.ftm,
            fg2: l.fg2,
            fg3: l.fg3,
            points: l.points,
        }
    }
}

// ---------- guests: one game ----------

/// `GET /api/v1/games/{id}`: scoreboard, quarter-by-quarter line and box score.
pub async fn game_page(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let id = path_uuid(id)?;
    let pool = &state.pools.read;
    if db::game_day::is_draft(pool, id).await? {
        return Err(not_found());
    }
    let g = db::game_day::game(pool, id).await?.ok_or_else(not_found)?;
    let lines = db::game_day::box_score(pool, id).await?;
    let per = db::game_day::period_line(pool, id).await?;

    let last = per
        .iter()
        .map(|p| p.period)
        .chain(g.period)
        .max()
        .unwrap_or(0)
        .max(4);
    let periods: Vec<_> = (1..=last)
        .filter_map(|n| Period::new(i64::from(n)).ok())
        .map(|p| {
            let pts = |team: Option<Uuid>| -> i64 {
                per.iter()
                    .filter(|x| Some(x.team_id) == team && x.period == p.get())
                    .map(|x| x.points)
                    .sum()
            };
            json!({ "period": p.get(), "label": p.label(),
                    "home": pts(Some(g.home_team_id)), "away": pts(g.away_team_id) })
        })
        .collect();

    let side = |team: Option<Uuid>, score: Option<i32>| {
        let players: Vec<LineOut> = lines
            .iter()
            .filter(|l| Some(l.team_id) == team)
            .map(LineOut::from)
            .collect();
        let credited: i64 = players.iter().map(|p| p.points).sum();
        // Baskets the scorekeeper didn't credit to a player.
        let team_points = (i64::from(score.unwrap_or(0)) - credited).max(0);
        json!({ "players": players, "team_points": team_points })
    };
    let leaders = game_leaders(&lines, g.home_team_id, g.away_team_id);
    let recap = if g.status == "final" {
        g.away_team.as_ref().map(|away_name| {
            let top =
                |team: Uuid| top_scorer(&lines, team).map(|l| (l.public_name.clone(), l.points));
            let quarters: Vec<domain::recap::Quarter> = (1..=last)
                .filter_map(|n| Period::new(i64::from(n)).ok())
                .map(|p| {
                    let pts = |team: Option<Uuid>| -> i64 {
                        per.iter()
                            .filter(|x| Some(x.team_id) == team && x.period == p.get())
                            .map(|x| x.points)
                            .sum()
                    };
                    (p.label(), pts(Some(g.home_team_id)), pts(g.away_team_id))
                })
                .collect();
            domain::recap::recap(
                &domain::recap::Side {
                    name: g.home_team.clone(),
                    score: i64::from(g.home_score.unwrap_or(0)),
                    top: top(g.home_team_id),
                },
                &domain::recap::Side {
                    name: away_name.clone(),
                    score: i64::from(g.away_score.unwrap_or(0)),
                    top: g.away_team_id.and_then(top),
                },
                &quarters,
            )
        })
    } else {
        None
    };
    let photos: Vec<_> = db::game_day::game_photos(pool, id)
        .await?
        .iter()
        .map(|p| json!({ "id": p.id, "url": format!("/media/{}", p.storage_key), "width": p.width, "height": p.height, "alt_text": p.alt_text }))
        .collect();
    let body = json!({
        "game": GameHead::from(&g),
        "leaders": leaders,
        "recap": recap,
        "photos": photos,
        "periods": periods,
        "box": { "home": side(Some(g.home_team_id), g.home_score),
                 "away": side(g.away_team_id, g.away_score) },
    });
    let cache = if g.status == "live" {
        LIVE_CACHE
    } else {
        PUBLIC_CACHE
    };
    Ok(([cache], Json(body)).into_response())
}

/// The player with the most points on a team (ties: alphabetical), if any scored.
fn top_scorer(lines: &[StatLine], team: Uuid) -> Option<&StatLine> {
    lines
        .iter()
        .filter(|l| l.team_id == team && l.points > 0)
        .min_by(|a, b| {
            b.points
                .cmp(&a.points)
                .then_with(|| a.public_name.cmp(&b.public_name))
        })
}

/// Top scorer for each side, and whoever made the most 3s.
fn game_leaders(lines: &[StatLine], home: Uuid, away: Option<Uuid>) -> serde_json::Value {
    let who = |l: &StatLine| json!({ "roster_id": l.roster_id, "name": l.public_name, "points": l.points, "fg3": l.fg3 });
    let threes = lines
        .iter()
        .filter(|l| l.fg3 > 0)
        .min_by(|a, b| {
            b.fg3
                .cmp(&a.fg3)
                .then_with(|| a.public_name.cmp(&b.public_name))
        })
        .map(|l| {
            let mut v = who(l);
            if let Some(o) = v.as_object_mut() {
                o.insert("home".into(), json!(l.team_id == home));
            }
            v
        });
    json!({
        "home": top_scorer(lines, home).map(who),
        "away": away.and_then(|a| top_scorer(lines, a)).map(who),
        "threes": threes,
    })
}

/// `GET /api/v1/games/{id}/plays`: every basket in order with the score
/// after it. Guests get short names; the page swaps in full names for members.
pub async fn plays(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let id = path_uuid(id)?;
    let pool = &state.pools.read;
    if db::game_day::is_draft(pool, id).await? {
        return Err(not_found());
    }
    let g = db::game_day::game(pool, id).await?.ok_or_else(not_found)?;
    let rows = db::game_day::plays(pool, id).await?;
    let sides: Vec<(bool, i64)> = rows
        .iter()
        .map(|p| (p.team_id == g.home_team_id, i64::from(p.points)))
        .collect();
    let scores = domain::recap::running(&sides);
    let list: Vec<_> = rows
        .iter()
        .zip(scores)
        .map(|(p, (home, away))| {
            let label = Period::new(i64::from(p.period)).map(Period::label).unwrap_or_default();
            json!({
                "id": p.id,
                "period": p.period,
                "period_label": label,
                "home": p.team_id == g.home_team_id,
                "points": p.points,
                "roster_id": p.roster_id,
                "name": p.public_name,
                "home_score": home,
                "away_score": away,
                "at": p.created_at.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
            })
        })
        .collect();
    let cache = if g.status == "live" {
        LIVE_CACHE
    } else {
        PUBLIC_CACHE
    };
    Ok(([cache], Json(json!({ "plays": list }))).into_response())
}

// ---------- guests: one team ----------

/// `GET /api/v1/teams/{slug}`: roster with short names, season stats and schedule.
pub async fn team_page(
    State(state): State<AppState>,
    slug: Result<Path<String>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let Ok(Path(slug)) = slug else {
        return Err(not_found());
    };
    let slug = domain::Slug::parse(&slug).map_err(|_| not_found())?;
    let pool = &state.pools.read;
    let team = db::game_day::team(pool, slug.as_str())
        .await?
        .ok_or_else(not_found)?;
    let program = db::game_day::team_program(pool, team.id).await?;
    let (roster, played, games, standing) = match &program {
        Some(p) => {
            let stats = db::game_day::season_stats(pool, team.id, p.id).await?;
            let played = db::game_day::games_played(pool, team.id, p.id).await?;
            let games =
                db::public::games(pool, Some(&p.slug), Some(slug.as_str()), None, 100).await?;
            let table = super::standings::table_for(pool, p.id).await?;
            let of = table.len();
            let standing = table.into_iter().find(|r| r.slug == team.slug).map(|r| {
                json!({
                    "rank": r.rank, "of": of, "wins": r.wins, "losses": r.losses,
                    "ties": r.ties, "pct": r.pct, "behind_halves": r.behind_halves,
                    "points_for": r.points_for, "points_against": r.points_against,
                })
            });
            (stats, played, games, standing)
        }
        None => (Vec::new(), 0, Vec::new(), None),
    };
    let roster: Vec<LineOut> = roster.iter().map(LineOut::from).collect();
    let games: Vec<super::public::GameOut> = games.into_iter().map(Into::into).collect();
    Ok((
        [PUBLIC_CACHE],
        Json(json!({
            "team": { "slug": team.slug, "name": team.name, "accent_hex": team.accent_hex },
            "program": program.map(|p| json!({ "slug": p.slug, "name": p.name })),
            "games_played": played,
            "standing": standing,
            "roster": roster,
            "games": games,
        })),
    )
        .into_response())
}

// ---------- the team's own players and managers ----------

enum Insider {
    Player {
        roster_id: Uuid,
        person: Uuid,
    },
    Manager {
        person: Option<Uuid>,
        roster_id: Option<Uuid>,
    },
}

/// A manager here means an admin for this team (or a league admin) who has
/// passed two-step login in this session, the same bar as the admin area.
async fn manages(state: &AppState, s: &Session, team: Uuid) -> Result<bool, AppError> {
    let row = &s.0.row;
    if !(row.mfa_enabled && row.mfa_verified_at.is_some()) {
        return Ok(false);
    }
    let roles = db::accounts::roles(&state.pools.write, s.0.account()).await?;
    Ok(roles
        .iter()
        .any(|r| r.role == "league_admin" || r.team_id == Some(team)))
}

async fn insider(
    state: &AppState,
    s: &Session,
    team: Uuid,
    program: Uuid,
) -> Result<Insider, AppError> {
    let pool = &state.pools.write;
    let person = db::game_day::person_for_account(pool, s.0.account().uuid()).await?;
    let roster_id = match person {
        Some(p) => db::game_day::membership(pool, team, program, p).await?,
        None => None,
    };
    if manages(state, s, team).await? {
        return Ok(Insider::Manager { person, roster_id });
    }
    match (person, roster_id) {
        (Some(person), Some(roster_id)) => Ok(Insider::Player { roster_id, person }),
        // Not on this team: looks the same as a team that doesn't exist (design U4).
        _ => Err(not_found()),
    }
}

/// `GET /api/v1/teams/{slug}/inside`: for the team's own players and managers.
pub async fn team_inside(
    State(state): State<AppState>,
    s: Session,
    slug: Result<Path<String>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let Ok(Path(slug)) = slug else {
        return Err(not_found());
    };
    let slug = domain::Slug::parse(&slug).map_err(|_| not_found())?;
    let pool = &state.pools.write;
    let team = db::game_day::team(pool, slug.as_str())
        .await?
        .ok_or_else(not_found)?;
    let program = db::game_day::team_program(pool, team.id)
        .await?
        .ok_or_else(not_found)?;
    let who = insider(&state, &s, team.id, program.id).await?;
    let (manager, me_roster, me_person) = match &who {
        Insider::Player { roster_id, person } => (false, Some(*roster_id), Some(*person)),
        Insider::Manager { person, roster_id } => (true, *roster_id, *person),
    };

    let names = db::game_day::full_names(pool, team.id, program.id).await?;
    let notes = db::game_day::notes(pool, team.id).await?;
    let upcoming = db::game_day::upcoming(pool, team.id, program.id).await?;
    let ids: Vec<Uuid> = upcoming.iter().map(|g| g.id).collect();
    let answers = db::game_day::answers(pool, team.id, program.id, &ids).await?;
    // person -> roster entry, so managers see who answered without person IDs.
    let stats = db::game_day::season_stats(pool, team.id, program.id).await?;
    let roster_of: HashMap<Uuid, Uuid> = stats.iter().map(|l| (l.person_id, l.roster_id)).collect();

    let games: Vec<_> = upcoming
        .iter()
        .map(|g| {
            let here: Vec<_> = answers.iter().filter(|a| a.game_id == g.id).collect();
            let list = |status: &str| -> Vec<Uuid> {
                here.iter()
                    .filter(|a| a.status == status)
                    .filter_map(|a| roster_of.get(&a.person_id).copied())
                    .collect()
            };
            let (going, out) = (list("in"), list("out"));
            let mine_row = me_person.and_then(|p| here.iter().find(|a| a.person_id == p));
            let mine = mine_row.map(|a| a.status.clone());
            let my_note = mine_row.and_then(|a| a.note.clone());
            let home = g.home_team_id == team.id;
            let opponent = if home { g.away_team.clone() } else { Some(g.home_team.clone()) };
            let mut v = json!({
                "id": g.id,
                "starts_at": g.starts_at.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
                "venue": g.venue,
                "home": home,
                "opponent": opponent,
                "mine": mine,
                "my_note": my_note,
                "in_count": going.len(),
                "out_count": out.len(),
            });
            if manager && let Some(o) = v.as_object_mut() {
                o.insert("in".into(), json!(going));
                o.insert("out".into(), json!(out));
                // Coaches see each player's note next to their answer.
                let notes: HashMap<Uuid, &str> = here
                    .iter()
                    .filter_map(|a| Some((*roster_of.get(&a.person_id)?, a.note.as_deref()?)))
                    .collect();
                o.insert("answer_notes".into(), json!(notes));
            }
            v
        })
        .collect();

    Ok(Json(json!({
        "role": if manager { "manager" } else { "player" },
        "me": me_roster,
        "team_id": team.id,
        "names": names,
        "notes": notes,
        "games": games,
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    status: Availability,
    /// Optional, one line, up to 80 characters ("Running 10 minutes late").
    note: Option<String>,
}

/// `PUT /api/v1/games/{id}/availability`: a player says in or out, for themselves only.
pub async fn set_availability(
    State(state): State<AppState>,
    s: Session,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let input: AnswerIn = parse_json(&body)?;
    let pool = &state.pools.write;
    let person = db::game_day::person_for_account(pool, s.0.account().uuid())
        .await?
        .ok_or_else(not_found)?;
    if !db::game_day::can_answer(pool, game, person).await? {
        return Err(not_found());
    }
    let note = super::reminders::answer_note(input.note.as_deref())?;
    db::game_day::set_answer(pool, game, person, input.status.as_db(), note.as_deref()).await?;
    Ok(Json(json!({ "status": input.status, "note": note })).into_response())
}

// ---------- scorekeeping ----------

/// Lets this login keep score for this game, or refuses as "not found".
/// Admins keep score through their admin role, so they need two-step login
/// passed in this session; volunteer scorekeepers need a confirmed email.
async fn require_scorer(state: &AppState, s: &Session, game: Uuid) -> Result<bool, AppError> {
    let pool = &state.pools.write;
    let acct = s.0.account().uuid();
    if !s.0.row.verified || !db::game_day::can_score(pool, game, acct).await? {
        return Err(not_found());
    }
    let admin = db::game_day::is_game_admin(pool, game, acct).await?;
    // Admins use two-step even if they are also listed as a scorekeeper.
    if admin {
        if !s.0.row.mfa_enabled {
            return Err(AppError::TwoStepSetupNeeded);
        }
        if s.0.row.mfa_verified_at.is_none() {
            return Err(AppError::TwoStepNeeded);
        }
    }
    Ok(admin && s.0.row.mfa_enabled && s.0.row.mfa_verified_at.is_some())
}

/// `GET /api/v1/me/game-day`: the teams this login plays on or manages, and
/// the games it can keep score for.
pub async fn my_game_day(State(state): State<AppState>, s: Session) -> Result<Response, AppError> {
    let acct = s.0.account().uuid();
    let teams = db::game_day::my_teams(&state.pools.write, acct).await?;
    let games = db::game_day::my_scoring_games(&state.pools.write, acct).await?;
    Ok(Json(json!({ "teams": teams, "scoring": games })).into_response())
}

async fn scorebook_body(
    state: &AppState,
    game: Uuid,
    can_reopen: bool,
) -> Result<serde_json::Value, AppError> {
    let pool = &state.pools.write;
    let g = db::game_day::game(pool, game)
        .await?
        .ok_or_else(not_found)?;
    let lines = db::game_day::box_score(pool, game).await?;
    let baskets = db::game_day::recent_baskets(pool, game).await?;
    let here = db::game_day::checked_in(pool, game).await?;
    let arrived: Vec<Uuid> = lines
        .iter()
        .filter(|l| here.contains(&l.person_id))
        .map(|l| l.roster_id)
        .collect();
    let roster = |team: Option<Uuid>| -> Vec<LineOut> {
        lines
            .iter()
            .filter(|l| Some(l.team_id) == team)
            .map(LineOut::from)
            .collect()
    };
    let baskets: Vec<_> = baskets
        .iter()
        .map(|b| {
            json!({
                "id": b.id,
                "side": if b.team_id == g.home_team_id { "home" } else { "away" },
                "name": b.public_name,
                "number": b.jersey_number,
                "points": b.points,
                "period_label": Period::new(i64::from(b.period)).map(Period::label).unwrap_or_default(),
                "void": b.void,
            })
        })
        .collect();
    Ok(json!({
        "game": GameHead::from(&g),
        "can_reopen": can_reopen,
        "home_roster": roster(Some(g.home_team_id)),
        "away_roster": roster(g.away_team_id),
        "baskets": baskets,
        "arrived": arrived,
    }))
}

/// `GET /api/v1/games/{id}/scorebook`
pub async fn scorebook(
    State(state): State<AppState>,
    s: Session,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let admin = require_scorer(&state, &s, game).await?;
    let league =
        admin && db::schedule::is_league_admin(&state.pools.write, s.0.account().uuid()).await?;
    Ok(Json(scorebook_body(&state, game, league).await?).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SideIn {
    Home,
    Away,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BasketIn {
    side: SideIn,
    /// Empty means "Team": points not credited to one player.
    roster_id: Option<Uuid>,
    points: i64,
}

/// `POST /api/v1/games/{id}/baskets`: one basket. A retried tap with the same
/// Idempotency-Key gets the first answer back and never counts twice.
pub async fn add_basket(
    State(state): State<AppState>,
    s: Session,
    IdempotencyKey(key): IdempotencyKey,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let input: BasketIn = parse_json(&body)?;
    let points = Points::new(input.points).map_err(|e| AppError::field("points", e.0))?;
    require_scorer(&state, &s, game).await?;
    let acct = s.0.account().uuid();
    let owner = format!("acct:{acct}");
    let hash = request_hash(&(game, &input))?;
    idempotent::run(&state, &owner, "game.basket", key, &hash, || async {
        let mut tx = state.pools.write.begin().await?;
        let g = db::game_day::lock_game(&mut tx, game).await?.ok_or_else(not_found)?;
        let (Some(period), true) = (g.period, g.status == GameStatus::Live.as_db()) else {
            return Err(AppError::Conflict("Points can only be added while the game is live."));
        };
        let team = match input.side {
            SideIn::Home => g.home_team_id,
            SideIn::Away => g.away_team_id.ok_or_else(not_found)?,
        };
        let person = match input.roster_id {
            None => None,
            Some(r) => Some(
                db::game_day::roster_person(&mut tx, r, team, g.program_id)
                    .await?
                    .ok_or_else(|| AppError::field("roster_id", "That player isn't on this team."))?,
            ),
        };
        let basket = db::game_day::add_basket(
            &mut tx,
            &db::game_day::NewBasket { game, team, person, points: points.get(), period, by: acct },
        )
        .await?;
        let now = db::game_day::game(&mut *tx, game).await?.ok_or_else(not_found)?;
        tx.commit().await?;
        forget_game(&state, game, false).await;
        Ok((
            StatusCode::CREATED,
            json!({ "id": basket.uuid(), "home_score": now.home_score, "away_score": now.away_score }),
        ))
    })
    .await
}

/// `POST /api/v1/games/{id}/baskets/{basket}/undo`
pub async fn undo_basket(
    State(state): State<AppState>,
    s: Session,
    ids: Result<Path<(Uuid, Uuid)>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let Ok(Path((game, basket))) = ids else {
        return Err(not_found());
    };
    require_scorer(&state, &s, game).await?;
    let acct = s.0.account().uuid();
    let mut tx = state.pools.write.begin().await?;
    let g = db::game_day::lock_game(&mut tx, game)
        .await?
        .ok_or_else(not_found)?;
    if g.status != GameStatus::Live.as_db() {
        return Err(AppError::Conflict("Reopen the game to fix its score."));
    }
    // Undoing twice is harmless: the second time finds nothing to undo.
    if !db::game_day::undo_basket(&mut tx, game, basket, acct).await? {
        return Err(not_found());
    }
    db::audit::record(
        &mut tx,
        &format!("account:{acct}"),
        "basket.undone",
        "score_event",
        basket,
        &[],
        &rid(),
    )
    .await?;
    let now = db::game_day::game(&mut *tx, game)
        .await?
        .ok_or_else(not_found)?;
    tx.commit().await?;
    forget_game(&state, game, false).await;
    Ok(Json(json!({ "home_score": now.home_score, "away_score": now.away_score })).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClockIn {
    action: ClockAction,
}

/// `POST /api/v1/games/{id}/clock`: start, next/previous quarter, end, reopen.
pub async fn clock(
    State(state): State<AppState>,
    s: Session,
    IdempotencyKey(key): IdempotencyKey,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let input: ClockIn = parse_json(&body)?;
    let admin = require_scorer(&state, &s, game).await?;
    let acct = s.0.account().uuid();
    let league = admin && db::schedule::is_league_admin(&state.pools.write, acct).await?;
    if input.action.league_only() && !league {
        return Err(AppError::Forbidden(
            "Only league admins can reopen a finished game.",
        ));
    }
    if matches!(input.action, ClockAction::Start) && !league {
        let g = db::game_day::game(&state.pools.write, game)
            .await?
            .ok_or_else(not_found)?;
        if g.starts_at > time::OffsetDateTime::now_utc() + time::Duration::hours(1) {
            return Err(AppError::Conflict(
                "A game can be started from an hour before its start time.",
            ));
        }
    }
    let owner = format!("acct:{acct}");
    let hash = request_hash(&(game, &input))?;
    idempotent::run(&state, &owner, "game.clock", key, &hash, || async {
        let mut tx = state.pools.write.begin().await?;
        let g = db::game_day::lock_game(&mut tx, game)
            .await?
            .ok_or_else(not_found)?;
        let status = GameStatus::from_db(&g.status).map_err(|e| AppError::Internal(e.0.into()))?;
        if !input.action.allowed(status, g.period) {
            return Err(AppError::Conflict(
                "That can't be done from where the game is now.",
            ));
        }
        if !db::game_day::clock(&mut tx, game, acct, input.action.as_db()).await? {
            return Err(AppError::Conflict(match input.action {
                ClockAction::Start => "Set the opponent before starting the game.",
                ClockAction::PreviousPeriod => "Undo this quarter's baskets before going back.",
                _ => "That can't be done from where the game is now.",
            }));
        }
        db::audit::record(
            &mut tx,
            &format!("account:{acct}"),
            &format!("game.clock.{}", input.action.as_db()),
            "game",
            game,
            &["status", "period"],
            &rid(),
        )
        .await?;
        tx.commit().await?;
        forget_game(&state, game, true).await;
        Ok((StatusCode::OK, scorebook_body(&state, game, league).await?))
    })
    .await
}

/// Drops the saved copies of a game's public pages after a score change, so
/// watchers see it on their next refresh (design §17). When the game starts
/// or ends, the home page, standings and leaders change too.
pub(crate) async fn forget_game(state: &AppState, game: Uuid, lists: bool) {
    let mut paths = vec![
        format!("/api/v1/games/{game}"),
        format!("/api/v1/games/{game}/plays"),
    ];
    if lists {
        paths.extend(
            ["/api/v1/games/next", "/api/v1/standings", "/api/v1/leaders"].map(str::to_owned),
        );
    }
    state.cache.forget(&paths).await;
}

// ---------- admins: scorekeepers, notes, roster details ----------

/// Refuses unless the admin manages one of the game's teams.
async fn require_game(state: &AppState, admin: &Admin, game: Uuid) -> Result<(), AppError> {
    let g = db::game_day::game(&state.pools.write, game)
        .await?
        .ok_or_else(not_found)?;
    if admin.can_manage(g.home_team_id) || g.away_team_id.is_some_and(|t| admin.can_manage(t)) {
        Ok(())
    } else {
        Err(not_found())
    }
}

/// `GET /api/v1/admin/games/{id}/scorekeepers`
pub async fn scorekeepers(
    State(state): State<AppState>,
    admin: Admin,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    require_game(&state, &admin, game).await?;
    let list = db::game_day::scorekeepers(&state.pools.write, game).await?;
    Ok(Json(json!({ "scorekeepers": list })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScorekeeperIn {
    email: String,
}

/// `POST /api/v1/admin/games/{id}/scorekeepers`: hand someone this game's scorebook.
pub async fn add_scorekeeper(
    State(state): State<AppState>,
    admin: Admin,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let input: ScorekeeperIn = parse_json(&body)?;
    let email = Email::parse(&input.email).map_err(|e| AppError::field("email", e.0))?;
    require_game(&state, &admin, game).await?;
    let account = db::game_day::confirmed_account(&state.pools.write, email.as_str())
        .await?
        .ok_or_else(|| {
            AppError::field(
                "email",
                "No confirmed account uses that email. Ask them to create one and confirm it first.",
            )
        })?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let added =
        db::game_day::add_scorekeeper(&mut tx, game, account, admin.session.account().uuid())
            .await?;
    if added {
        db::audit::record(
            &mut tx,
            &admin.actor(),
            "scorekeeper.added",
            "game",
            game,
            &["account_id"],
            &rid(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "account_id": account }))).into_response())
}

/// `DELETE /api/v1/admin/games/{id}/scorekeepers/{account}`
pub async fn remove_scorekeeper(
    State(state): State<AppState>,
    admin: Admin,
    ids: Result<Path<(Uuid, Uuid)>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let Ok(Path((game, account))) = ids else {
        return Err(not_found());
    };
    require_game(&state, &admin, game).await?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    if !db::game_day::remove_scorekeeper(&mut tx, game, account).await? {
        return Err(not_found());
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "scorekeeper.removed",
        "game",
        game,
        &["account_id"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteIn {
    body: String,
    game_id: Option<Uuid>,
}

/// `POST /api/v1/admin/teams/{id}/notes`: a note only this team can read.
pub async fn add_note(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let team = path_uuid(id)?;
    admin.require_team(team)?;
    let input: NoteIn = parse_json(&body)?;
    let text =
        domain::FreeText::<1000>::parse(&input.body).map_err(|e| AppError::field("body", e.0))?;
    if let Some(game) = input.game_id {
        let g = db::game_day::game(&state.pools.write, game).await?;
        if !g.is_some_and(|g| g.home_team_id == team || g.away_team_id == Some(team)) {
            return Err(AppError::field(
                "game_id",
                "That game isn't one of this team's games.",
            ));
        }
    }
    let owner = admin.owner();
    let hash = request_hash(&(team, text.as_str(), input.game_id))?;
    idempotent::run(&state, &owner, "team.note", key, &hash, || async {
        let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
        let note = db::game_day::add_note(
            &mut tx,
            team,
            input.game_id,
            text.as_str(),
            admin.session.account().uuid(),
        )
        .await?;
        db::audit::record(
            &mut tx,
            &admin.actor(),
            "note.added",
            "team_note",
            note.uuid(),
            &["body", "game_id"],
            &rid(),
        )
        .await?;
        tx.commit().await?;
        Ok((StatusCode::CREATED, json!({ "id": note.uuid() })))
    })
    .await
}

/// `DELETE /api/v1/admin/notes/{id}`
pub async fn delete_note(
    State(state): State<AppState>,
    admin: Admin,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let note = path_uuid(id)?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    // Row security hides other teams' notes, so this deletes nothing for them.
    db::game_day::delete_note(&mut tx, note)
        .await?
        .ok_or_else(not_found)?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "note.deleted",
        "team_note",
        note,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RosterDetailsIn {
    jersey_number: Option<i16>,
    position: Option<Position>,
    /// Leave out to keep what's saved; `null` clears it.
    #[serde(default, deserialize_with = "some_or_null")]
    height_in: Option<Option<i64>>,
    #[serde(default, deserialize_with = "some_or_null")]
    weight_lb: Option<Option<i64>>,
}

/// Tells "left out" (None) apart from "null" (Some(None)).
fn some_or_null<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<i64>>, D::Error> {
    Option::<i64>::deserialize(d).map(Some)
}

/// Checks a height and weight pair the way `PUT /me/body` and the roster do.
pub(super) fn check_body(
    c: &mut Checker,
    height: Option<i64>,
    weight: Option<i64>,
) -> (Option<i16>, Option<i16>) {
    let h = height
        .and_then(|n| c.check("height_in", Height::new(n)))
        .map(Height::inches);
    let w = weight
        .and_then(|n| c.check("weight_lb", Weight::new(n)))
        .map(Weight::pounds);
    (h, w)
}

/// `PUT /api/v1/admin/roster/{id}`: jersey number and position.
pub async fn update_roster_entry(
    State(state): State<AppState>,
    admin: Admin,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    body: Bytes,
) -> Result<Response, AppError> {
    let entry = path_uuid(id)?;
    let input: RosterDetailsIn = parse_json(&body)?;
    let mut c = Checker::default();
    if let Some(n) = input.jersey_number {
        c.check(
            "jersey_number",
            in_range(n, 0, 99, "Jersey numbers go from 0 to 99."),
        );
    }
    let (height, weight) = check_body(&mut c, input.height_in.flatten(), input.weight_lb.flatten());
    c.finish()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let saved = db::game_day::update_roster_entry(
        &mut tx,
        entry,
        input.jersey_number,
        input.position.map(Position::as_db),
    )
    .await;
    let team = match saved {
        Ok(t) => t.ok_or_else(not_found)?,
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            return Err(AppError::field(
                "jersey_number",
                "Someone on this team already wears that number.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    admin.require_team(team)?;
    if input.height_in.is_some() || input.weight_lb.is_some() {
        db::offers::set_body_for_entry(
            &mut tx,
            entry,
            input.height_in.map(|_| height),
            input.weight_lb.map(|_| weight),
        )
        .await?;
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "roster.updated",
        "roster_entry",
        entry,
        &["jersey_number", "position", "height_in", "weight_lb"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": entry })).into_response())
}

// ---------- "your next game" and check-in (design §13t) ----------

/// `GET /api/v1/me/next-game`: the player's live or next game, with their
/// answer, their team's counts and whether "I'm here" is open.
pub async fn next_game(State(state): State<AppState>, s: Session) -> Result<Response, AppError> {
    let pool = &state.pools.write;
    let Some(person) = db::game_day::person_for_account(pool, s.0.account().uuid()).await? else {
        return Ok(Json(json!({ "game": null })).into_response());
    };
    let Some(g) = db::game_day::next_game(pool, person).await? else {
        return Ok(Json(json!({ "game": null })).into_response());
    };
    let can_check_in = !g.checked_in && db::game_day::checkin_open(pool, g.id, person).await?;
    let can_answer = db::game_day::can_answer(pool, g.id, person).await?;
    let period_label = g
        .period
        .and_then(|p| Period::new(i64::from(p)).ok().map(Period::label));
    Ok(Json(json!({ "game": {
        "id": g.id,
        "starts_at": g.starts_at.format(&time::format_description::well_known::Rfc3339).unwrap_or_default(),
        "venue": g.venue,
        "status": g.status,
        "period_label": period_label,
        "home_team": g.home_team,
        "home_slug": g.home_slug,
        "away_team": g.away_team,
        "away_slug": g.away_slug,
        "home_score": g.home_score,
        "away_score": g.away_score,
        "my_team_id": g.my_team_id,
        "my_slug": g.my_slug,
        "mine": g.mine,
        "my_note": g.my_note,
        "in_count": g.in_count,
        "out_count": g.out_count,
        "checked_in": g.checked_in,
        "can_check_in": can_check_in,
        "can_answer": can_answer,
    }}))
    .into_response())
}

/// `POST /api/v1/games/{id}/checkin`: "I'm here", for the player themselves.
pub async fn check_in(
    State(state): State<AppState>,
    s: Session,
    id: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, AppError> {
    let game = path_uuid(id)?;
    let pool = &state.pools.write;
    let person = db::game_day::person_for_account(pool, s.0.account().uuid())
        .await?
        .ok_or_else(not_found)?;
    if !db::game_day::checkin_open(pool, game, person).await? {
        // Not their game at all looks the same as a game that doesn't exist.
        if !db::game_day::plays_in(pool, game, person).await? {
            return Err(not_found());
        }
        return Err(AppError::Conflict(
            "Check-in opens an hour before tip-off and closes when the game ends.",
        ));
    }
    db::game_day::check_in(pool, game, person).await?;
    Ok(Json(json!({ "checked_in": true })).into_response())
}
