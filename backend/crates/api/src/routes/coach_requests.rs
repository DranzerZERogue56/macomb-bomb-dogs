//! Coaches' requests to the league (design §13m). Ben's rules:
//! - A team's coaches propose new games. A game goes on the schedule only when
//!   a league admin approves; the other team's coaches are told either way.
//! - A coach asks for an exact score fix (this basket, the right player, points
//!   or quarter). A league admin approves and the fix is made with the coach's
//!   reason, the same way as a fix the league makes itself.
use super::admin::{moment, one_line, rid};
use super::schedule::{Key, c_or, clashes_with_schedule, note};
use super::shared::Checker;
use crate::extract::parse_json;
use crate::session::Admin;
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::game::{Period, Points};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// Room left in a fix's 300-character reason for "Coach request: ".
const COACH_REASON_MAX: usize = 280;

/// Emails these teams' coaches (and the league, if asked) in the same
/// transaction as the change, so they hear about it exactly when it happens.
async fn tell_admins(
    conn: &mut PgConnection,
    teams: &[Uuid],
    league: bool,
    subject: &str,
    body: &str,
) -> Result<(), AppError> {
    let payload = json!({ "teams": teams, "league": league, "subject": subject, "body": body });
    db::jobs::enqueue(conn, db::jobs::NOTIFY_ADMINS, &payload).await?;
    Ok(())
}

fn team_name(teams: &[db::public::Team], id: Uuid) -> String {
    teams
        .iter()
        .find(|t| t.id == id)
        .map_or_else(|| "other team".to_owned(), |t| t.name.clone())
}

fn answer_text(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw.map(str::trim) {
        Some(a) if !a.is_empty() => Ok(Some(
            c_or(domain::FreeText::<500>::parse(a), "answer")?
                .as_str()
                .to_owned(),
        )),
        _ => Ok(None),
    }
}

fn is_db_code(e: &sqlx::Error, code: &str) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some(code))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerIn {
    approve: bool,
    answer: Option<String>,
}

// ---------- game proposals ----------

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProposalIn {
    program_id: Uuid,
    opponent_team_id: Uuid,
    /// True if the proposing team is the home team.
    home: bool,
    starts_at: String,
    venue: String,
    note: Option<String>,
}

/// `POST /api/v1/admin/teams/{id}/game-proposals`: a coach proposes a new game.
pub async fn propose(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let input: ProposalIn = parse_json(&body)?;
    let mut c = Checker::default();
    let starts = c.check("starts_at", moment(&input.starts_at));
    if starts.is_some_and(|t| t <= OffsetDateTime::now_utc()) {
        c.fail(
            "starts_at",
            "Pick a date and time that hasn't happened yet.",
        );
    }
    let venue = c.check("venue", one_line::<120>(&input.venue));
    let why = match input.note.as_deref().map(str::trim) {
        Some(n) if !n.is_empty() => c.check(
            "note",
            note::<500>(n, "Leave the note empty, or write a few words."),
        ),
        _ => None,
    };
    if input.opponent_team_id == team {
        c.fail("opponent_team_id", "Pick another team to play.");
    }
    c.finish()?;
    let (Some(starts), Some(venue)) = (starts, venue) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let pool = &state.pools.write;
    let teams = db::public::teams(pool).await?;
    if !teams.iter().any(|t| t.id == input.opponent_team_id) {
        return Err(AppError::field("opponent_team_id", "Pick a team to play."));
    }
    if !db::admin::programs(pool)
        .await?
        .iter()
        .any(|p| p.id == input.program_id)
    {
        return Err(AppError::field("program_id", "Pick a season."));
    }
    let mut tx = db::admin::begin(pool, &admin.scope()).await?;
    let new = db::coach_requests::NewProposal {
        program: input.program_id,
        team,
        opponent: input.opponent_team_id,
        proposer_home: input.home,
        starts_at: starts,
        venue: &venue,
        note: why.as_deref(),
        by: admin.session.account().uuid(),
    };
    let id = match db::coach_requests::add_proposal(&mut tx, &new).await {
        Ok(id) => id,
        Err(e) if is_db_code(&e, "23505") => {
            return Err(AppError::Conflict(
                "This game is already waiting for the league.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "game.proposed",
        "game_proposal",
        id.uuid(),
        &[
            "program_id",
            "opponent_team_id",
            "proposer_home",
            "starts_at",
            "venue",
            "note",
        ],
        &rid(),
    )
    .await?;
    let label = db::schedule::local_label(&mut *tx, starts).await?;
    let (us, them) = (
        team_name(&teams, team),
        team_name(&teams, input.opponent_team_id),
    );
    let (home, away) = if input.home {
        (&us, &them)
    } else {
        (&them, &us)
    };
    tell_admins(
        &mut tx,
        &[input.opponent_team_id],
        true,
        &format!("The {us} propose a game against the {them}"),
        &format!(
            "The {us} coach proposed a new game:\n\n{home} (home) vs {away}\n{label}\n{venue}\n\n\
             It goes on the schedule only if a league admin approves it, in the admin area under Requests."
        ),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `GET /api/v1/admin/schedule/proposals`: the league sees all; coaches see
/// their own team's and ones proposed against them. Waiting proposals list any
/// clash with games already on the schedule.
pub async fn proposals(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let rows = db::coach_requests::proposals(&mut tx).await?;
    tx.commit().await?;
    let waiting: Vec<&db::coach_requests::ProposalRow> =
        rows.iter().filter(|p| p.status == "pending").collect();
    let proposed: Vec<(Uuid, Uuid, OffsetDateTime, String)> = waiting
        .iter()
        .map(|p| {
            if p.proposer_home {
                (p.team_id, p.opponent_team_id, p.starts_at, p.venue.clone())
            } else {
                (p.opponent_team_id, p.team_id, p.starts_at, p.venue.clone())
            }
        })
        .collect();
    let mut clashes: Vec<serde_json::Value> = Vec::new();
    if !proposed.is_empty() {
        for c in clashes_with_schedule(&state, &proposed).await? {
            for k in [c.first, c.second] {
                if let Key::New(i) = k
                    && let Some(p) = waiting.get(i)
                {
                    clashes.push(json!({ "proposal_id": p.id, "kind": c.kind }));
                }
            }
        }
    }
    Ok(Json(json!({
        "proposals": rows,
        "clashes": clashes,
        "is_league_admin": admin.is_league(),
    }))
    .into_response())
}

/// `POST /api/v1/admin/schedule/proposals/{id}`: a league admin approves (the
/// game is added) or declines. Both teams' coaches are told.
pub async fn answer_proposal(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: AnswerIn = parse_json(&body)?;
    let answer = answer_text(input.answer.as_deref())?;
    let pool = &state.pools.write;
    let teams = db::public::teams(pool).await?;
    let mut tx = db::admin::begin(pool, &admin.scope()).await?;
    let p = db::coach_requests::lock_open_proposal(&mut tx, id)
        .await?
        .ok_or(AppError::Conflict("This proposal was already answered."))?;
    let (home, away) = if p.proposer_home {
        (p.team_id, p.opponent_team_id)
    } else {
        (p.opponent_team_id, p.team_id)
    };
    let game = if input.approve {
        if p.starts_at <= OffsetDateTime::now_utc() {
            return Err(AppError::Conflict(
                "This game's time has passed. Decline it and ask the coach to propose a new time.",
            ));
        }
        let made = db::schedule::create_games(
            &mut tx,
            p.program_id,
            &[db::schedule::NewGame {
                home_team_id: home,
                away_team_id: away,
                starts_at: p.starts_at,
                venue: &p.venue,
            }],
        )
        .await?;
        let game = made
            .first()
            .map(|g| g.uuid())
            .ok_or_else(|| AppError::Internal("game not created".into()))?;
        db::audit::record(
            &mut tx,
            &admin.actor(),
            "game.created",
            "game",
            game,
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
        Some(game)
    } else {
        None
    };
    let by = admin.session.account().uuid();
    if !db::coach_requests::answer_proposal(&mut tx, id, game, by, answer.as_deref()).await? {
        return Err(AppError::Conflict("This proposal was already answered."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        if input.approve {
            "game_proposal.approved"
        } else {
            "game_proposal.declined"
        },
        "game_proposal",
        id,
        &["status", "answer", "game_id"],
        &rid(),
    )
    .await?;
    let label = db::schedule::local_label(&mut *tx, p.starts_at).await?;
    let (h, a) = (team_name(&teams, home), team_name(&teams, away));
    let said = answer
        .as_deref()
        .map(|t| format!("\n\nThe league said: {t}"))
        .unwrap_or_default();
    let (subject, line) = if input.approve {
        (
            format!("Approved: {h} vs {a}"),
            "The league approved it, and it's on the schedule now.",
        )
    } else {
        (
            format!("Not approved: {h} vs {a}"),
            "The league didn't approve it, so it isn't on the schedule.",
        )
    };
    tell_admins(
        &mut tx,
        &[home, away],
        false,
        &subject,
        &format!("{h} (home) vs {a}\n{label}\n{}\n\n{line}{said}", p.venue),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "approved": input.approve, "game_id": game })).into_response())
}

// ---------- score fix requests ----------

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FixAskIn {
    /// The basket that's wrong; empty to report a missed one.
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

/// `POST /api/v1/admin/games/{id}/fix-requests`: a coach of a team in the
/// game asks the league for an exact fix.
pub async fn ask_fix(
    State(state): State<AppState>,
    admin: Admin,
    Path(game): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: FixAskIn = parse_json(&body)?;
    let pool = &state.pools.write;
    let g = db::game_day::game(pool, game)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let mine = admin.team_ids();
    let team = [Some(g.home_team_id), g.away_team_id]
        .into_iter()
        .flatten()
        .find(|t| mine.contains(t));
    let Some(team) = team else {
        if admin.is_league() {
            return Err(AppError::Conflict(
                "League admins fix scores directly on the Scores tab.",
            ));
        }
        return Err(AppError::NotFound("Not found."));
    };
    let mut c = Checker::default();
    let reason = c.check(
        "reason",
        note::<COACH_REASON_MAX>(&input.reason, "Please say what's wrong, in a few words."),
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
    if !matches!(g.status.as_str(), "live" | "final") {
        return Err(AppError::Conflict(
            "Only live or finished games can be fixed.",
        ));
    }
    let mut tx = db::admin::begin(pool, &admin.scope()).await?;
    let mut fix_to = None;
    if let Some(((t, pts), period)) = new {
        if t != g.home_team_id && Some(t) != g.away_team_id {
            return Err(AppError::field("team_id", "That team isn't in this game."));
        }
        if g.period.is_none_or(|now| period.get() > now) {
            return Err(AppError::field("period", "That quarter wasn't played."));
        }
        let person = match input.roster_id {
            None => None,
            Some(r) => Some(
                db::game_day::roster_person(&mut tx, r, t, g.program_id)
                    .await?
                    .ok_or_else(|| {
                        AppError::field("roster_id", "That player isn't on this team.")
                    })?,
            ),
        };
        fix_to = Some((t, person, pts.get(), period.get()));
    }
    let ask = db::coach_requests::NewFixRequest {
        game,
        team,
        by: admin.session.account().uuid(),
        old: input.basket_id,
        remove: input.remove,
        new_team: fix_to.map(|f| f.0),
        new_person: fix_to.and_then(|f| f.1),
        new_points: fix_to.map(|f| f.2),
        new_period: fix_to.map(|f| f.3),
        reason: &reason,
    };
    let id = match db::coach_requests::add_fix_request(&mut tx, &ask).await {
        Ok(id) => id,
        Err(e) if is_db_code(&e, "23505") => {
            return Err(AppError::Conflict(
                "There's already a request waiting for that basket.",
            ));
        }
        Err(e) if is_db_code(&e, "23514") => {
            return Err(AppError::Conflict(
                "That basket was already changed. Refresh to see the latest.",
            ));
        }
        Err(e) => return Err(e.into()),
    };
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "score.fix_requested",
        "score_fix_request",
        id.uuid(),
        &[
            "old_event",
            "remove",
            "new_team_id",
            "new_person_id",
            "new_points",
            "new_period",
            "reason",
        ],
        &rid(),
    )
    .await?;
    let us = if team == g.home_team_id {
        g.home_team.clone()
    } else {
        g.away_team.clone().unwrap_or_default()
    };
    let others: Vec<Uuid> = [Some(g.home_team_id), g.away_team_id]
        .into_iter()
        .flatten()
        .filter(|t| *t != team)
        .collect();
    let label = db::schedule::local_label(&mut *tx, g.starts_at).await?;
    tell_admins(
        &mut tx,
        &others,
        true,
        &format!("The {us} asked for a score fix"),
        &format!(
            "The {us} coach asked for a score fix in {} vs {} ({label}):\n\n\"{reason}\"\n\n\
             A league admin will approve or decline it, in the admin area under Requests. \
             You can see the request there too.",
            g.home_team,
            g.away_team.as_deref().unwrap_or("TBA"),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))).into_response())
}

/// `GET /api/v1/admin/scores/fix-requests`: the league sees all; coaches see
/// requests for games their team played.
pub async fn fix_requests(
    State(state): State<AppState>,
    admin: Admin,
) -> Result<Response, AppError> {
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let rows = db::coach_requests::fix_requests(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(json!({ "requests": rows, "is_league_admin": admin.is_league() })).into_response())
}

/// `POST /api/v1/admin/scores/fix-requests/{id}`: a league admin approves (the
/// fix is made, with the coach's reason) or declines. Both teams are told.
pub async fn answer_fix(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: AnswerIn = parse_json(&body)?;
    let answer = answer_text(input.answer.as_deref())?;
    let by = admin.session.account().uuid();
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let r = db::coach_requests::lock_open_fix_request(&mut tx, id)
        .await?
        .ok_or(AppError::Conflict("This request was already answered."))?;
    let lock = db::game_day::lock_game(&mut tx, r.game_id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let correction = if input.approve {
        if !matches!(lock.status.as_str(), "live" | "final") {
            return Err(AppError::Conflict(
                "Only live or finished games can be fixed.",
            ));
        }
        let new = match (r.new_team_id, r.new_points, r.new_period) {
            (Some(team), Some(points), Some(period)) => Some(db::schedule::NewPoints {
                team,
                person: r.new_person_id,
                points,
                period,
            }),
            _ => None,
        };
        let reason = format!("Coach request: {}", r.reason);
        let fix = db::schedule::Fix {
            game: r.game_id,
            by,
            old: r.old_event,
            new,
            reason: &reason,
        };
        let Some(made) = db::schedule::correct(&mut tx, &fix).await? else {
            return Err(AppError::Conflict(
                "That basket was already changed, so this fix can't be made. Decline it and ask the coach to send a new one.",
            ));
        };
        db::audit::record(
            &mut tx,
            &admin.actor(),
            "score.corrected",
            "game",
            r.game_id,
            &["score_events", "reason"],
            &rid(),
        )
        .await?;
        Some(made.uuid())
    } else {
        None
    };
    if !db::coach_requests::answer_fix_request(&mut tx, id, correction, by, answer.as_deref())
        .await?
    {
        return Err(AppError::Conflict("This request was already answered."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        if input.approve {
            "score_fix_request.approved"
        } else {
            "score_fix_request.declined"
        },
        "score_fix_request",
        id,
        &["status", "answer", "correction_id"],
        &rid(),
    )
    .await?;
    let now = db::game_day::game(&mut *tx, r.game_id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let teams: Vec<Uuid> = [Some(now.home_team_id), now.away_team_id]
        .into_iter()
        .flatten()
        .collect();
    let said = answer
        .as_deref()
        .map(|t| format!("\n\nThe league said: {t}"))
        .unwrap_or_default();
    let away = now.away_team.as_deref().unwrap_or("TBA");
    let (subject, line) = if input.approve {
        (
            format!("Score fixed: {} vs {away}", now.home_team),
            format!(
                "The league approved the fix. The score is now {} {}, {away} {}.",
                now.home_team,
                now.home_score.unwrap_or(0),
                now.away_score.unwrap_or(0)
            ),
        )
    } else {
        (
            format!("Score fix not approved: {} vs {away}", now.home_team),
            "The league didn't approve the fix, so the score stays the same.".to_owned(),
        )
    };
    tell_admins(
        &mut tx,
        &teams,
        false,
        &subject,
        &format!("A coach asked: \"{}\"\n\n{line}{said}", r.reason),
    )
    .await?;
    tx.commit().await?;
    super::game_day::forget_game(&state, now.id, true).await;
    Ok(Json(json!({
        "id": id,
        "approved": input.approve,
        "home_score": now.home_score,
        "away_score": now.away_score,
    }))
    .into_response())
}
