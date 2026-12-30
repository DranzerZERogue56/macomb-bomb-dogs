//! League schedule tools (design §13e). Ben's rules:
//! - Only league admins add, move, postpone or cancel games. Team admins see
//!   their own games and ask for changes, which a league admin approves.
//! - Only league admins fix points after a game, and every fix needs a reason.
//! - A moved, postponed or cancelled game emails both teams' players (and the
//!   guardians of players under 18) and everyone with tickets. Cancelled games
//!   refund their tickets through Stripe; moved or postponed games keep them.
use super::admin::{moment, one_line, rid};
use super::shared::{Checker, request_hash};
use crate::extract::{IdempotencyKey, parse_json, parse_query};
use crate::session::Admin;
use crate::{AppError, AppState, idempotent};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::game::{Period, Points};
use domain::kinds::GameStatus;
use domain::schedule::{self, Booking, Change, Slot};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::HashSet;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const DAY_SECS: i64 = 86_400;
const MAX_NEW_GAMES: usize = 300;

fn status_of(raw: &str) -> Result<GameStatus, AppError> {
    GameStatus::from_db(raw).map_err(|e| AppError::Internal(e.0.into()))
}

/// Cancelled and postponed games don't take up a team or a gym.
fn takes_space(status: &str) -> bool {
    !matches!(status, "cancelled" | "postponed")
}

/// Queues the emails (and, for a cancelled game, the ticket refunds) in the
/// same transaction as the change, so they happen exactly when it does.
pub(super) async fn tell(
    conn: &mut PgConnection,
    game: Uuid,
    change: Change,
    was_starts: OffsetDateTime,
    was_venue: &str,
) -> Result<(), AppError> {
    let was = was_starts
        .format(&Rfc3339)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let payload = json!({
        "game_id": game,
        "change": change.as_str(),
        "was_starts_at": was,
        "was_venue": was_venue,
    });
    db::jobs::enqueue(conn, db::jobs::NOTIFY_GAME_CHANGE, &payload).await?;
    if change == Change::Cancelled {
        db::jobs::enqueue(
            conn,
            db::jobs::REFUND_GAME_TICKETS,
            &json!({ "game_id": game }),
        )
        .await?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RangeQuery {
    from: String,
    to: String,
}

fn range(
    from: &str,
    to: &str,
    max_days: i64,
) -> Result<(OffsetDateTime, OffsetDateTime), AppError> {
    let mut c = Checker::default();
    let from = c.check("from", moment(from));
    let to = c.check("to", moment(to));
    c.finish()?;
    let (Some(from), Some(to)) = (from, to) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let span = to.unix_timestamp().saturating_sub(from.unix_timestamp());
    if span <= 0 || span > max_days.saturating_mul(DAY_SECS) {
        return Err(AppError::field(
            "to",
            "Please pick a shorter stretch of days.",
        ));
    }
    Ok((from, to))
}

// ---------- calendar and game-day desk ----------

/// `GET /api/v1/admin/calendar?from=&to=`: games in up to 62 days, with clashes.
/// Team admins see their own games; league admins see every game.
pub async fn calendar(
    State(state): State<AppState>,
    admin: Admin,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    let q: RangeQuery = parse_query(q.as_deref())?;
    let (from, to) = range(&q.from, &q.to, 62)?;
    let games = db::schedule::between(
        &state.pools.write,
        admin.is_league(),
        &admin.team_ids(),
        from,
        to,
    )
    .await?;
    let bookings: Vec<Booking<Uuid, Uuid>> = games
        .iter()
        .filter(|g| takes_space(&g.status))
        .map(|g| Booking {
            id: g.id,
            home: g.home_team_id,
            away: g.away_team_id,
            day: g.day,
            starts: g.starts_at,
            venue: g.venue.clone(),
        })
        .collect();
    let clashes = schedule::clashes(&bookings);
    Ok(Json(json!({
        "games": games,
        "clashes": clashes,
        "is_league_admin": admin.is_league(),
    }))
    .into_response())
}

// ---------- season builder ----------

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SlotIn {
    starts_at: String,
    venue: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PreviewIn {
    program_id: Uuid,
    team_ids: Vec<Uuid>,
    /// Each night's game times, in order.
    nights: Vec<Vec<SlotIn>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Key {
    /// A game in this preview, by its place in the list.
    New(usize),
    /// A game already on the schedule.
    Game(Uuid),
}

#[derive(Clone)]
struct CheckedSlot {
    starts: OffsetDateTime,
    venue: String,
}

/// `POST /api/v1/admin/schedule/preview`: who plays whom on which night, and
/// any clash with each other or with games already on the schedule. Saves nothing.
pub async fn preview(
    State(state): State<AppState>,
    admin: Admin,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: PreviewIn = parse_json(&body)?;
    let longest = input.nights.iter().map(Vec::len).max().unwrap_or(0);
    let mut c = Checker::default();
    c.check(
        "nights",
        schedule::check_sizes(input.team_ids.len(), input.nights.len(), longest),
    );
    c.finish()?;
    let mut seen = HashSet::new();
    if !input.team_ids.iter().all(|t| seen.insert(*t)) {
        return Err(AppError::field(
            "team_ids",
            "Each team can only be picked once.",
        ));
    }
    let teams = db::public::teams(&state.pools.write).await?;
    let name = |id: Uuid| teams.iter().find(|t| t.id == id).map(|t| t.name.clone());
    if input.team_ids.iter().any(|t| name(*t).is_none()) {
        return Err(AppError::field(
            "team_ids",
            "One of those teams doesn't exist.",
        ));
    }
    if !db::admin::programs(&state.pools.write)
        .await?
        .iter()
        .any(|p| p.id == input.program_id)
    {
        return Err(AppError::field("program_id", "Pick a season."));
    }
    let mut slots: Vec<Vec<CheckedSlot>> = Vec::with_capacity(input.nights.len());
    for night in &input.nights {
        let mut times = Vec::with_capacity(night.len());
        for s in night {
            let starts = c_or(moment(&s.starts_at), "nights")?;
            let venue = c_or(one_line::<120>(&s.venue), "nights")?;
            times.push(CheckedSlot { starts, venue });
        }
        slots.push(times);
    }
    let pairings = schedule::season(&input.team_ids, input.nights.len());
    let placed = schedule::place(&slots, &pairings).map_err(|e| {
        AppError::field(
            "nights",
            &format!(
                "Night {} needs {} game times but has {}.",
                e.night, e.need, e.have
            ),
        )
    })?;
    // Which night each game is on, counting from 1.
    let mut night_of = Vec::with_capacity(placed.len());
    for (k, night) in pairings.iter().enumerate() {
        night_of.extend(std::iter::repeat_n(k.saturating_add(1), night.len()));
    }
    let proposed: Vec<(Uuid, Uuid, OffsetDateTime, String)> = placed
        .iter()
        .map(|(p, s)| (p.home, p.away, s.starts, s.venue.clone()))
        .collect();
    let clashes = clashes_with_schedule(&state, &proposed).await?;
    let games: Vec<_> = placed
        .iter()
        .zip(&night_of)
        .map(|((p, s), night)| {
            json!({
                "night": night,
                "home_team_id": p.home,
                "home_team": name(p.home),
                "away_team_id": p.away,
                "away_team": name(p.away),
                "starts_at": s.starts.format(&Rfc3339).unwrap_or_default(),
                "venue": s.venue,
            })
        })
        .collect();
    Ok(Json(json!({ "games": games, "clashes": clashes })).into_response())
}

/// Clashes among proposed games, and between them and games already on the
/// schedule. Clashes only between existing games aren't this builder's business.
pub(super) async fn clashes_with_schedule(
    state: &AppState,
    proposed: &[(Uuid, Uuid, OffsetDateTime, String)],
) -> Result<Vec<schedule::Clash<Key>>, AppError> {
    let starts: Vec<OffsetDateTime> = proposed.iter().map(|g| g.2).collect();
    let days = db::schedule::local_days(&state.pools.write, &starts).await?;
    let mut bookings: Vec<Booking<Key, Uuid>> = proposed
        .iter()
        .zip(&days)
        .enumerate()
        .map(|(i, ((home, away, starts, venue), day))| Booking {
            id: Key::New(i),
            home: *home,
            away: Some(*away),
            day: *day,
            starts: *starts,
            venue: venue.clone(),
        })
        .collect();
    if let (Some(first), Some(last)) = (starts.iter().min(), starts.iter().max()) {
        let existing = db::schedule::between(
            &state.pools.write,
            true,
            &[],
            first.saturating_sub(time::Duration::days(1)),
            last.saturating_add(time::Duration::days(1)),
        )
        .await?;
        bookings.extend(
            existing
                .iter()
                .filter(|g| takes_space(&g.status))
                .map(|g| Booking {
                    id: Key::Game(g.id),
                    home: g.home_team_id,
                    away: g.away_team_id,
                    day: g.day,
                    starts: g.starts_at,
                    venue: g.venue.clone(),
                }),
        );
    }
    Ok(schedule::clashes(&bookings)
        .into_iter()
        .filter(|c| matches!(c.first, Key::New(_)) || matches!(c.second, Key::New(_)))
        .collect())
}

pub(super) fn c_or<T>(r: Result<T, domain::Invalid>, field: &str) -> Result<T, AppError> {
    r.map_err(|e| AppError::field(field, e.0))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NewGameIn {
    home_team_id: Uuid,
    away_team_id: Uuid,
    starts_at: String,
    venue: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManyIn {
    program_id: Uuid,
    games: Vec<NewGameIn>,
}

fn check_new_games(
    games: &[NewGameIn],
) -> Result<Vec<(Uuid, Uuid, OffsetDateTime, String)>, AppError> {
    if games.is_empty() || games.len() > MAX_NEW_GAMES {
        return Err(AppError::field(
            "games",
            "Add between 1 and 300 games at a time.",
        ));
    }
    let mut checked = Vec::with_capacity(games.len());
    for g in games {
        if g.home_team_id == g.away_team_id {
            return Err(AppError::field("games", "A team can't play itself."));
        }
        checked.push((
            g.home_team_id,
            g.away_team_id,
            c_or(moment(&g.starts_at), "games")?,
            c_or(one_line::<120>(&g.venue), "games")?,
        ));
    }
    Ok(checked)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckIn {
    games: Vec<NewGameIn>,
}

/// `POST /api/v1/admin/schedule/check`: clashes for games as edited, before saving.
pub async fn check(
    State(state): State<AppState>,
    admin: Admin,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: CheckIn = parse_json(&body)?;
    let proposed = check_new_games(&input.games)?;
    let clashes = clashes_with_schedule(&state, &proposed).await?;
    Ok(Json(json!({ "clashes": clashes })).into_response())
}

/// `POST /api/v1/admin/schedule/games`: adds a whole schedule at once, all or nothing.
pub async fn create_many(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: ManyIn = parse_json(&body)?;
    let checked = check_new_games(&input.games)?;
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.schedule.create",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let games: Vec<_> = checked
                .iter()
                .map(|(h, a, s, v)| db::schedule::NewGame {
                    home_team_id: *h,
                    away_team_id: *a,
                    starts_at: *s,
                    venue: v,
                })
                .collect();
            let ids = db::schedule::create_games(&mut tx, input.program_id, &games).await?;
            for id in &ids {
                db::audit::record(
                    &mut tx,
                    &admin.actor(),
                    "game.created",
                    "game",
                    id.uuid(),
                    &[
                        "program_id",
                        "home_team_id",
                        "away_team_id",
                        "starts_at",
                        "venue",
                    ],
                    &rid(),
                )
                .await?;
            }
            tx.commit().await?;
            Ok((
                StatusCode::CREATED,
                json!({ "created": ids.len(), "ids": ids }),
            ))
        },
    )
    .await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PostponeIn {
    from: String,
    to: String,
}

/// `POST /api/v1/admin/schedule/postpone`: postpones every scheduled game in a
/// night (up to two days), and tells everyone involved.
pub async fn postpone_night(
    State(state): State<AppState>,
    admin: Admin,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: PostponeIn = parse_json(&body)?;
    let (from, to) = range(&input.from, &input.to, 2)?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    // Postponing twice is harmless: the second time finds nothing scheduled.
    let moved = db::schedule::postpone_between(&mut tx, from, to).await?;
    for g in &moved {
        tell(&mut tx, g.id, Change::Postponed, g.starts_at, &g.venue).await?;
        db::audit::record(
            &mut tx,
            &admin.actor(),
            "game.postponed",
            "game",
            g.id,
            &["status"],
            &rid(),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "postponed": moved.len() })).into_response())
}

// ---------- change requests ----------

/// `GET /api/v1/admin/schedule/requests`: the league sees all; teams see their own.
pub async fn requests(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let rows = db::schedule::requests(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "requests": rows, "is_league_admin": admin.is_league() })).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequestIn {
    team_id: Uuid,
    kind: String,
    new_starts_at: Option<String>,
    new_venue: Option<String>,
    note: String,
}

pub(super) fn note<const MAX: usize>(
    raw: &str,
    msg: &'static str,
) -> Result<String, domain::Invalid> {
    let t = domain::FreeText::<MAX>::parse(raw)?;
    if t.as_str().trim().chars().count() < 3 {
        return Err(domain::Invalid(msg));
    }
    Ok(t.as_str().trim().to_owned())
}

/// `POST /api/v1/admin/games/{id}/requests`: a team admin asks to move,
/// postpone or cancel one of their team's upcoming games.
pub async fn add_request(
    State(state): State<AppState>,
    admin: Admin,
    Path(game): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: RequestIn = parse_json(&body)?;
    admin.require_team(input.team_id)?;
    let g = db::game_day::game(&state.pools.write, game)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    if g.home_team_id != input.team_id && g.away_team_id != Some(input.team_id) {
        return Err(AppError::NotFound("Not found."));
    }
    if !matches!(g.status.as_str(), "scheduled" | "postponed") {
        return Err(AppError::Conflict("Only upcoming games can be changed."));
    }
    let mut c = Checker::default();
    let kind = match input.kind.as_str() {
        k @ ("move" | "postpone" | "cancel") => Some(k),
        _ => {
            c.fail("kind", "Pick move, postpone or cancel.");
            None
        }
    };
    let new_starts = match (kind, input.new_starts_at.as_deref()) {
        (Some("move"), Some(raw)) => c.check("new_starts_at", moment(raw)),
        (Some("move"), None) => {
            c.fail("new_starts_at", "Pick the new date and time.");
            None
        }
        _ => None,
    };
    let new_venue = match (kind, input.new_venue.as_deref().map(str::trim)) {
        (Some("move"), Some(v)) if !v.is_empty() => c.check("new_venue", one_line::<120>(v)),
        _ => None,
    };
    if kind == Some("move")
        && new_starts.is_some_and(|t| t == g.starts_at)
        && new_venue.as_deref().is_none_or(|v| v == g.venue)
    {
        c.fail(
            "new_starts_at",
            "Pick a different time or place than the game has now.",
        );
    }
    let why = c.check(
        "note",
        note::<500>(&input.note, "Please say why, in a few words."),
    );
    c.finish()?;
    let (Some(kind), Some(why)) = (kind, why) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let req = db::schedule::NewRequest {
        game,
        team: input.team_id,
        by: admin.session.account().uuid(),
        kind,
        new_starts_at: new_starts,
        new_venue: new_venue.as_deref(),
        note: &why,
    };
    let id = match db::schedule::add_request(&mut tx, &req).await {
        Ok(id) => id,
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23505") => {
            return Err(AppError::Conflict(
                "Your team already has a request waiting for this game.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "schedule.requested",
        "schedule_request",
        id.uuid(),
        &["kind", "new_starts_at", "new_venue", "note"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    approve: bool,
    answer: Option<String>,
}

/// `POST /api/v1/admin/schedule/requests/{id}`: a league admin approves
/// (the change happens and people are told) or declines.
pub async fn answer_request(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: AnswerIn = parse_json(&body)?;
    let answer = match input.answer.as_deref().map(str::trim) {
        Some(a) if !a.is_empty() => Some(c_or(domain::FreeText::<500>::parse(a), "answer")?),
        _ => None,
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let req = db::schedule::lock_open_request(&mut tx, id)
        .await?
        .ok_or(AppError::Conflict("This request was already answered."))?;
    if input.approve {
        if req.kind == "cancel" {
            // Cancelling refunds money, so it needs a recent two-step code.
            admin.require_fresh()?;
        }
        let was = db::schedule::lock(&mut tx, req.game_id)
            .await?
            .ok_or(AppError::NotFound("Not found."))?;
        let was_status = status_of(&was.status)?;
        let (status, starts, venue) = match req.kind.as_str() {
            "move" => (
                if was_status == GameStatus::Postponed {
                    GameStatus::Scheduled
                } else {
                    was_status
                },
                req.new_starts_at.unwrap_or(was.starts_at),
                req.new_venue.clone().unwrap_or_else(|| was.venue.clone()),
            ),
            "postpone" => (GameStatus::Postponed, was.starts_at, was.venue.clone()),
            _ => (GameStatus::Cancelled, was.starts_at, was.venue.clone()),
        };
        if !db::schedule::apply_change(&mut tx, req.game_id, status.as_db(), starts, &venue).await?
        {
            return Err(AppError::Conflict(
                "This game has started or finished, so it can't be changed now.",
            ));
        }
        let change = schedule::change_kind(
            Slot {
                status: was_status,
                starts: was.starts_at,
                venue: &was.venue,
            },
            Slot {
                status,
                starts,
                venue: &venue,
            },
        );
        if let Some(change) = change {
            tell(&mut tx, req.game_id, change, was.starts_at, &was.venue).await?;
        }
    }
    let by = admin.session.account().uuid();
    let answer_text = answer.as_ref().map(|a| a.as_str().to_owned());
    if !db::schedule::answer_request(&mut tx, id, input.approve, by, answer_text.as_deref()).await?
    {
        return Err(AppError::Conflict("This request was already answered."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        if input.approve {
            "schedule.approved"
        } else {
            "schedule.declined"
        },
        "schedule_request",
        id,
        &["status", "answer"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "approved": input.approve })).into_response())
}

// ---------- fixing points: history and corrections ----------

/// The game, if this admin manages one of its teams.
async fn admin_game(
    state: &AppState,
    admin: &Admin,
    game: Uuid,
) -> Result<db::game_day::GameDetail, AppError> {
    let g = db::game_day::game(&state.pools.write, game)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    if admin.can_manage(g.home_team_id) || g.away_team_id.is_some_and(|t| admin.can_manage(t)) {
        Ok(g)
    } else {
        Err(AppError::NotFound("Not found."))
    }
}

/// `GET /api/v1/admin/games/{id}/history`: every basket (undone ones too), who
/// added or took it away and when, and every fix with its reason.
pub async fn history(
    State(state): State<AppState>,
    admin: Admin,
    Path(game): Path<Uuid>,
) -> Result<Response, AppError> {
    let g = admin_game(&state, &admin, game).await?;
    let pool = &state.pools.write;
    let baskets = db::schedule::history(pool, game).await?;
    let corrections = db::schedule::corrections(pool, game).await?;
    let players = db::schedule::game_players(pool, game).await?;
    let can_fix = admin.is_league() && matches!(g.status.as_str(), "live" | "final");
    // Coaches ask the league for a fix instead (design §13m).
    let can_ask = !admin.is_league() && matches!(g.status.as_str(), "live" | "final");
    Ok(Json(json!({
        "game": {
            "id": g.id,
            "status": g.status,
            "period": g.period,
            "starts_at": g.starts_at.format(&Rfc3339).unwrap_or_default(),
            "venue": g.venue,
            "home_team_id": g.home_team_id,
            "home_team": g.home_team,
            "away_team_id": g.away_team_id,
            "away_team": g.away_team,
            "home_score": g.home_score,
            "away_score": g.away_score,
        },
        "players": players,
        "baskets": baskets,
        "corrections": corrections,
        "can_fix": can_fix,
        "can_ask": can_ask,
    }))
    .into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixIn {
    /// The basket being changed or taken away; empty to add a missed one.
    basket_id: Option<Uuid>,
    /// Take the basket away with nothing in its place.
    remove: bool,
    team_id: Option<Uuid>,
    /// Empty means "Team" (points not credited to one player).
    roster_id: Option<Uuid>,
    points: Option<i64>,
    period: Option<i64>,
    reason: String,
}

/// `POST /api/v1/admin/games/{id}/corrections`: league admins move a basket
/// to the right player, fix its quarter or points, take it away or add a
/// missed one. Always with a reason, always kept.
pub async fn correct(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    Path(game): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: FixIn = parse_json(&body)?;
    let mut c = Checker::default();
    let reason = c.check(
        "reason",
        note::<300>(&input.reason, "Please say why you're making this fix."),
    );
    if input.remove && input.basket_id.is_none() {
        c.fail("basket_id", "Pick the basket to take away.");
    }
    let mut new = None;
    if !input.remove {
        if input.team_id.is_none() {
            c.fail("team_id", "Pick the team.");
        }
        let points = input.points.and_then(|p| c.check("points", Points::new(p)));
        if input.points.is_none() {
            c.fail("points", "Pick 1, 2 or 3 points.");
        }
        let period = input.period.and_then(|p| c.check("period", Period::new(p)));
        if input.period.is_none() {
            c.fail("period", "Pick the quarter.");
        }
        new = input.team_id.zip(points).zip(period);
    }
    c.finish()?;
    let Some(reason) = reason else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&(game, &input))?;
    let by = admin.session.account().uuid();
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.score.fix",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let g = db::game_day::lock_game(&mut tx, game)
                .await?
                .ok_or(AppError::NotFound("Not found."))?;
            if !matches!(g.status.as_str(), "live" | "final") {
                return Err(AppError::Conflict(
                    "Only live or finished games can be fixed.",
                ));
            }
            let mut points = None;
            if let Some(((team, pts), period)) = new {
                if team != g.home_team_id && Some(team) != g.away_team_id {
                    return Err(AppError::field("team_id", "That team isn't in this game."));
                }
                if g.period.is_none_or(|now| period.get() > now) {
                    return Err(AppError::field("period", "That quarter wasn't played."));
                }
                let person = match input.roster_id {
                    None => None,
                    Some(r) => Some(
                        db::game_day::roster_person(&mut tx, r, team, g.program_id)
                            .await?
                            .ok_or_else(|| {
                                AppError::field("roster_id", "That player isn't on this team.")
                            })?,
                    ),
                };
                points = Some(db::schedule::NewPoints {
                    team,
                    person,
                    points: pts.get(),
                    period: period.get(),
                });
            }
            let fix = db::schedule::Fix {
                game,
                by,
                old: input.basket_id,
                new: points,
                reason: &reason,
            };
            let Some(id) = db::schedule::correct(&mut tx, &fix).await? else {
                return Err(AppError::Conflict(
                    "That basket was already changed. Refresh to see the latest.",
                ));
            };
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "score.corrected",
                "game",
                game,
                &["score_events", "reason"],
                &rid(),
            )
            .await?;
            let now = db::game_day::game(&mut *tx, game)
                .await?
                .ok_or(AppError::NotFound("Not found."))?;
            tx.commit().await?;
            super::game_day::forget_game(&state, game, true).await;
            Ok((
                StatusCode::CREATED,
                json!({ "id": id, "home_score": now.home_score, "away_score": now.away_score }),
            ))
        },
    )
    .await
}
