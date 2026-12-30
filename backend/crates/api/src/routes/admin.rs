//! The admin area (design §8, D11). Every route here:
//! 1. needs the `Admin` login (role + two-step login passed in this session),
//! 2. checks the admin may touch this team (`require_team` / `require_league`),
//! 3. runs its change in `db::admin::begin`, so the database checks again,
//! 4. writes an audit record with field names only, in the same transaction.
use super::shared::{Checker, request_hash};
use crate::extract::{IdempotencyKey, parse_json, parse_query};
use crate::media;
use crate::session::Admin;
use crate::{AppError, AppState, idempotent};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use db::admin::{CapResult, Grant, ProgramUpdate};
use domain::ids::{GameId, PhotoId, ProductId, RosterEntryId, TeamId};
use domain::kinds::{DocumentKind, GameStatus, ProgramKind, ProgramStatus};
use domain::{Email, FreeText, Invalid, Slug};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

pub(super) fn rid() -> String {
    crate::error::current_request_id()
}

/// One line of text, 1..=MAX characters.
pub(super) fn one_line<const MAX: usize>(raw: &str) -> Result<String, Invalid> {
    let t = FreeText::<MAX>::parse(raw)?;
    if t.as_str().contains(['\n', '\r', '\t']) {
        return Err(Invalid("Please keep this on one line."));
    }
    Ok(t.as_str().to_owned())
}

fn accent(raw: Option<&str>) -> Result<Option<String>, Invalid> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => {
            let up = s.to_ascii_uppercase();
            let ok = up.len() == 7
                && up.starts_with('#')
                && up.bytes().skip(1).all(|b| b.is_ascii_hexdigit());
            if ok {
                Ok(Some(up))
            } else {
                Err(Invalid("Use a colour like #C8102E."))
            }
        }
    }
}

pub(super) fn moment(raw: &str) -> Result<OffsetDateTime, Invalid> {
    let t = OffsetDateTime::parse(raw.trim(), &Rfc3339)
        .map_err(|_| Invalid("Please enter a date and time."))?;
    if !(2020..=2100).contains(&t.year()) {
        return Err(Invalid("Please enter a date between 2020 and 2100."));
    }
    Ok(t)
}

fn day(raw: &str) -> Result<Date, Invalid> {
    let fmt = time::macros::format_description!("[year]-[month]-[day]");
    let d = Date::parse(raw.trim(), &fmt)
        .map_err(|_| Invalid("Please enter a date like 2027-04-05."))?;
    if !(2020..=2100).contains(&d.year()) {
        return Err(Invalid("Please enter a date between 2020 and 2100."));
    }
    Ok(d)
}

pub(super) fn in_range<T: PartialOrd>(v: T, lo: T, hi: T, msg: &'static str) -> Result<T, Invalid> {
    if v >= lo && v <= hi {
        Ok(v)
    } else {
        Err(Invalid(msg))
    }
}

const MAX_CENTS: i64 = 10_000_000; // $100,000: far above any real fee or price

// ---------- overview ----------

/// `GET /api/v1/admin/overview`: what this admin can manage.
pub async fn overview(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let teams = db::public::teams(&state.pools.write).await?;
    let as_json = |t: &db::public::Team| json!({ "id": t.id, "slug": t.slug, "name": t.name, "accent_hex": t.accent_hex });
    let mine: Vec<_> = teams
        .iter()
        .filter(|t| admin.can_manage(t.id))
        .map(as_json)
        .collect();
    let all: Vec<_> = teams.iter().map(as_json).collect();
    let programs = db::admin::programs(&state.pools.write).await?;
    Ok(Json(json!({
        "is_league_admin": admin.is_league(),
        "is_it_admin": admin.is_it(),
        "teams": mine,
        "all_teams": all,
        "programs": programs,
        "roles": admin.roles,
        "fresh_two_step": admin.require_fresh().is_ok(),
    }))
    .into_response())
}

// ---------- teams ----------

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TeamIn {
    slug: Option<String>,
    name: String,
    accent_hex: Option<String>,
}

/// `POST /api/v1/admin/teams` (league admins)
pub async fn create_team(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: TeamIn = parse_json(&body)?;
    let mut c = Checker::default();
    let slug = c.check("slug", Slug::parse(input.slug.as_deref().unwrap_or("")));
    let name = c.check("name", one_line::<80>(&input.name));
    let hex = c.check("accent_hex", accent(input.accent_hex.as_deref()));
    c.finish()?;
    let (Some(slug), Some(name), Some(hex)) = (slug, name, hex) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.create_team",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let id = db::admin::create_team(&mut tx, slug.as_str(), &name, hex.as_deref()).await?;
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "team.created",
                "team",
                id.uuid(),
                &["slug", "name", "accent_hex"],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::CREATED, json!({ "id": id })))
        },
    )
    .await
}

/// `PUT /api/v1/admin/teams/{id}`
pub async fn update_team(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(id)?;
    let input: TeamIn = parse_json(&body)?;
    let mut c = Checker::default();
    let name = c.check("name", one_line::<80>(&input.name));
    let hex = c.check("accent_hex", accent(input.accent_hex.as_deref()));
    c.finish()?;
    let (Some(name), Some(hex)) = (name, hex) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    if !db::admin::update_team(&mut tx, TeamId::from_uuid(id), &name, hex.as_deref()).await? {
        return Err(AppError::NotFound("Not found."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "team.updated",
        "team",
        id,
        &["name", "accent_hex"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

// ---------- games ----------

/// `GET /api/v1/admin/games`
pub async fn games(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    let rows = db::admin::games(&state.pools.write, admin.is_league(), &admin.team_ids()).await?;
    Ok(Json(json!({ "games": rows })).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GameIn {
    program_id: Uuid,
    home_team_id: Uuid,
    away_team_id: Option<Uuid>,
    starts_at: String,
    venue: String,
}

/// `POST /api/v1/admin/games`: league admins only (Ben's rule: the league builds the schedule).
pub async fn create_game(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: GameIn = parse_json(&body)?;
    let mut c = Checker::default();
    let starts = c.check("starts_at", moment(&input.starts_at));
    let venue = c.check("venue", one_line::<120>(&input.venue));
    if input.away_team_id == Some(input.home_team_id) {
        c.fail("away_team_id", "A team can't play itself.");
    }
    c.finish()?;
    let (Some(starts), Some(venue)) = (starts, venue) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.create_game",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let fields = db::admin::GameFields {
                program_id: input.program_id,
                home_team_id: input.home_team_id,
                away_team_id: input.away_team_id,
                starts_at: starts,
                venue: &venue,
            };
            let id = db::admin::create_game(&mut tx, &fields).await?;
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
            tx.commit().await?;
            Ok((StatusCode::CREATED, json!({ "id": id })))
        },
    )
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameUpdateIn {
    away_team_id: Option<Uuid>,
    starts_at: String,
    venue: String,
    status: String,
    home_score: Option<i32>,
    away_score: Option<i32>,
}

/// `PUT /api/v1/admin/games/{id}`: schedule, status and score. League admins
/// only; moving, postponing or cancelling tells everyone involved.
pub async fn update_game(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: GameUpdateIn = parse_json(&body)?;
    let mut c = Checker::default();
    let starts = c.check("starts_at", moment(&input.starts_at));
    let venue = c.check("venue", one_line::<120>(&input.venue));
    let status = c.check("status", GameStatus::from_db(&input.status));
    for (field, score) in [
        ("home_score", input.home_score),
        ("away_score", input.away_score),
    ] {
        if let Some(s) = score {
            c.check(field, in_range(s, 0, 500, "Scores go from 0 to 500."));
        }
    }
    c.finish()?;
    let (Some(starts), Some(venue), Some(status)) = (starts, venue, status) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    // A game scored basket by basket keeps the score its baskets add up to.
    if let Some(now) = db::game_day::game(&state.pools.write, id).await?
        && db::game_day::has_baskets(&state.pools.write, id).await?
        && (now.home_score, now.away_score) != (input.home_score, input.away_score)
    {
        return Err(AppError::Conflict(
            "This game is scored basket by basket. Fix the score in its scorebook.",
        ));
    }
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let was = db::schedule::lock(&mut tx, id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let was_status =
        GameStatus::from_db(&was.status).map_err(|e| AppError::Internal(e.0.into()))?;
    if was_status == GameStatus::Cancelled && status != GameStatus::Cancelled {
        return Err(AppError::Conflict(
            "A cancelled game stays cancelled. Add a new game instead.",
        ));
    }
    let change = domain::schedule::change_kind(
        domain::schedule::Slot {
            status: was_status,
            starts: was.starts_at,
            venue: &was.venue,
        },
        domain::schedule::Slot {
            status,
            starts,
            venue: &venue,
        },
    );
    if change == Some(domain::schedule::Change::Cancelled) {
        // Cancelling refunds tickets, so it needs a recent two-step code.
        admin.require_fresh()?;
    }
    let update = db::admin::GameUpdate {
        away_team_id: input.away_team_id,
        starts_at: starts,
        venue: &venue,
        status: status.as_db(),
        home_score: input.home_score,
        away_score: input.away_score,
    };
    // The database only lets this through for the admin's own games.
    if !db::admin::update_game(&mut tx, GameId::from_uuid(id), &update).await? {
        return Err(AppError::NotFound("Not found."));
    }
    if let Some(change) = change {
        super::schedule::tell(&mut tx, id, change, was.starts_at, &was.venue).await?;
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "game.updated",
        "game",
        id,
        &[
            "away_team_id",
            "starts_at",
            "venue",
            "status",
            "home_score",
            "away_score",
        ],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    super::game_day::forget_game(&state, id, true).await;
    Ok(Json(json!({ "id": id })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TicketsIn {
    capacity: i32,
    max_per_order: i32,
    price_cents: i64,
}

/// `PUT /api/v1/admin/games/{id}/tickets`: the game's admins set its ticket cap (design P1a).
pub async fn set_tickets(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let input: TicketsIn = parse_json(&body)?;
    let mut c = Checker::default();
    c.check(
        "capacity",
        in_range(
            input.capacity,
            1,
            100_000,
            "Ticket caps go from 1 to 100,000.",
        ),
    );
    c.check(
        "max_per_order",
        in_range(
            input.max_per_order,
            1,
            50,
            "Each order can have 1 to 50 tickets.",
        ),
    );
    if input.max_per_order > input.capacity {
        c.fail("max_per_order", "Can't be more than the ticket cap.");
    }
    c.check(
        "price_cents",
        in_range(
            input.price_cents,
            0,
            MAX_CENTS,
            "Please enter a price from $0 to $100,000.",
        ),
    );
    c.finish()?;
    if !admin.is_league() {
        let game = db::game_day::game(&state.pools.write, id)
            .await?
            .ok_or(AppError::NotFound("Not found."))?;
        let home = admin.team_ids().contains(&game.home_team_id);
        if !home {
            return Err(AppError::Forbidden(
                "Only the home team's coach can set a game's tickets.",
            ));
        }
    }
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let result = db::admin::set_ticket_caps(
        &mut tx,
        GameId::from_uuid(id),
        input.capacity,
        input.max_per_order,
        input.price_cents,
    )
    .await?
    .ok_or(AppError::NotFound("Not found."))?;
    match result {
        CapResult::BelowSold => Err(AppError::Conflict(
            "More tickets are already sold than that cap allows.",
        )),
        CapResult::Saved {
            capacity,
            available,
        } => {
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "tickets.cap_set",
                "game",
                id,
                &["capacity", "max_per_order", "price_cents"],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok(Json(json!({ "capacity": capacity, "available": available })).into_response())
        }
    }
}

// ---------- rosters ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramQuery {
    program_id: Uuid,
}

/// `GET /api/v1/admin/teams/{id}/roster?program_id=`: with contact details,
/// for the admin's own teams only.
pub async fn roster(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    RawQuery(q): RawQuery,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let q: ProgramQuery = parse_query(q.as_deref())?;
    let players =
        db::admin::roster(&state.pools.write, TeamId::from_uuid(team), q.program_id).await?;
    Ok(Json(json!({ "players": players })).into_response())
}

/// `DELETE /api/v1/admin/roster/{id}`
pub async fn remove_player(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    // Row security hides other teams' players, so this deletes nothing for them.
    db::admin::remove_from_roster(&mut tx, RosterEntryId::from_uuid(id))
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "roster.removed",
        "roster_entry",
        id,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---------- products (league admins) ----------

pub async fn products(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    admin.require_league()?;
    Ok(Json(json!({ "products": db::admin::products(&state.pools.write).await? })).into_response())
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProductIn {
    slug: Option<String>,
    name: String,
    description: String,
    price_cents: i64,
    active: bool,
    stock: Option<i32>,
}

fn check_product(c: &mut Checker, input: &ProductIn) -> (Option<String>, Option<String>) {
    let name = c.check("name", one_line::<80>(&input.name));
    let description = if input.description.trim().is_empty() {
        Some(String::new())
    } else {
        c.check(
            "description",
            FreeText::<1000>::parse(&input.description).map(|t| t.as_str().to_owned()),
        )
    };
    c.check(
        "price_cents",
        in_range(
            input.price_cents,
            0,
            MAX_CENTS,
            "Please enter a price from $0 to $100,000.",
        ),
    );
    if let Some(s) = input.stock {
        c.check(
            "stock",
            in_range(s, 0, 1_000_000, "Stock goes from 0 to 1,000,000."),
        );
    }
    (name, description)
}

pub async fn create_product(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: ProductIn = parse_json(&body)?;
    let mut c = Checker::default();
    let slug = c.check("slug", Slug::parse(input.slug.as_deref().unwrap_or("")));
    let (name, description) = check_product(&mut c, &input);
    c.finish()?;
    let (Some(slug), Some(name), Some(description)) = (slug, name, description) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.create_product",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let fields = db::admin::ProductFields {
                name: &name,
                description: &description,
                price_cents: input.price_cents,
                active: input.active,
                stock: input.stock,
            };
            let id = db::admin::create_product(&mut tx, slug.as_str(), &fields).await?;
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "product.created",
                "product",
                id.uuid(),
                &[
                    "slug",
                    "name",
                    "description",
                    "price_cents",
                    "active",
                    "stock",
                ],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::CREATED, json!({ "id": id })))
        },
    )
    .await
}

pub async fn update_product(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: ProductIn = parse_json(&body)?;
    let mut c = Checker::default();
    let (name, description) = check_product(&mut c, &input);
    c.finish()?;
    let (Some(name), Some(description)) = (name, description) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let fields = db::admin::ProductFields {
        name: &name,
        description: &description,
        price_cents: input.price_cents,
        active: input.active,
        stock: input.stock,
    };
    if !db::admin::update_product(&mut tx, ProductId::from_uuid(id), &fields).await? {
        return Err(AppError::NotFound("Not found."));
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "product.updated",
        "product",
        id,
        &["name", "description", "price_cents", "active", "stock"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

// ---------- programs: seasons, tryouts, camps (league admins) ----------

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProgramIn {
    kind: Option<String>,
    slug: Option<String>,
    name: String,
    status: String,
    starts_on: String,
    registration_opens_at: String,
    registration_closes_at: String,
    fee_cents: i64,
    capacity: Option<i32>,
    venue: Option<String>,
    details: Option<String>,
}

struct CheckedProgram {
    name: String,
    status: ProgramStatus,
    starts_on: Date,
    opens: OffsetDateTime,
    closes: OffsetDateTime,
    venue: Option<String>,
    details: Option<String>,
}

/// Optional text: blank means "none", otherwise 1..=MAX characters.
fn optional_text<const MAX: usize>(raw: Option<&str>) -> Result<Option<String>, Invalid> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => FreeText::<MAX>::parse(s).map(|t| Some(t.as_str().to_owned())),
    }
}

fn check_program(c: &mut Checker, input: &ProgramIn) -> Option<CheckedProgram> {
    let name = c.check("name", one_line::<80>(&input.name));
    let status = c.check("status", ProgramStatus::from_db(&input.status));
    let starts_on = c.check("starts_on", day(&input.starts_on));
    let opens = c.check(
        "registration_opens_at",
        moment(&input.registration_opens_at),
    );
    let closes = c.check(
        "registration_closes_at",
        moment(&input.registration_closes_at),
    );
    if let (Some(o), Some(cl)) = (opens, closes)
        && cl <= o
    {
        c.fail(
            "registration_closes_at",
            "Sign-ups must close after they open.",
        );
    }
    c.check(
        "fee_cents",
        in_range(
            input.fee_cents,
            0,
            MAX_CENTS,
            "Please enter a fee from $0 to $100,000.",
        ),
    );
    if let Some(cap) = input.capacity {
        c.check(
            "capacity",
            in_range(cap, 1, 100_000, "Spots go from 1 to 100,000."),
        );
    }
    let venue = c.check("venue", optional_text::<120>(input.venue.as_deref()));
    let details = c.check("details", optional_text::<1000>(input.details.as_deref()));
    Some(CheckedProgram {
        venue: venue?,
        details: details?,
        name: name?,
        status: status?,
        starts_on: starts_on?,
        opens: opens?,
        closes: closes?,
    })
}

pub async fn programs(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    admin.require_league()?;
    Ok(Json(json!({ "programs": db::admin::programs(&state.pools.write).await? })).into_response())
}

pub async fn create_program(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: ProgramIn = parse_json(&body)?;
    let mut c = Checker::default();
    let kind = c.check(
        "kind",
        ProgramKind::from_db(input.kind.as_deref().unwrap_or("")),
    );
    let slug = c.check("slug", Slug::parse(input.slug.as_deref().unwrap_or("")));
    let p = check_program(&mut c, &input);
    c.finish()?;
    let (Some(kind), Some(slug), Some(p)) = (kind, slug, p) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.create_program",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let fields = db::admin::ProgramFields {
                name: &p.name,
                status: p.status.as_db(),
                starts_on: p.starts_on,
                opens_at: p.opens,
                closes_at: p.closes,
                fee_cents: input.fee_cents,
                capacity: input.capacity,
                venue: p.venue.as_deref(),
                details: p.details.as_deref(),
            };
            let id =
                db::admin::create_program(&mut tx, kind.as_db(), slug.as_str(), &fields).await?;
            // New programs need the waiver and code of conduct by default (design F1).
            db::admin::require_document(&mut tx, id, "waiver").await?;
            db::admin::require_document(&mut tx, id, "code_of_conduct").await?;
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "program.created",
                "program",
                id,
                &[
                    "kind",
                    "slug",
                    "name",
                    "status",
                    "dates",
                    "fee_cents",
                    "capacity",
                ],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::CREATED, json!({ "id": id })))
        },
    )
    .await
}

pub async fn update_program(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: ProgramIn = parse_json(&body)?;
    let mut c = Checker::default();
    let p = check_program(&mut c, &input);
    c.finish()?;
    let Some(p) = p else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let fields = db::admin::ProgramFields {
        name: &p.name,
        status: p.status.as_db(),
        starts_on: p.starts_on,
        opens_at: p.opens,
        closes_at: p.closes,
        fee_cents: input.fee_cents,
        capacity: input.capacity,
        venue: p.venue.as_deref(),
        details: p.details.as_deref(),
    };
    match db::admin::update_program(&mut tx, id, &fields).await? {
        ProgramUpdate::NotFound => return Err(AppError::NotFound("Not found.")),
        ProgramUpdate::CapacityConflict => {
            return Err(AppError::Conflict(
                "More spots are already taken than that, or the spot limit can't be added or removed after sign-ups started.",
            ));
        }
        ProgramUpdate::Saved => {}
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "program.updated",
        "program",
        id,
        &["name", "status", "dates", "fee_cents", "capacity"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequiredDocsIn {
    kinds: Vec<String>,
}

/// `PUT /api/v1/admin/programs/{id}/documents`: which forms players must sign.
pub async fn set_required_documents(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    let input: RequiredDocsIn = parse_json(&body)?;
    let mut wanted = Vec::new();
    for k in &input.kinds {
        match DocumentKind::from_db(k) {
            Ok(DocumentKind::GuardianConsent) | Err(_) => {
                return Err(AppError::field(
                    "kinds",
                    "Choose from the waiver, code of conduct and photo release.",
                ));
            }
            Ok(kind) => wanted.push(kind.as_db()),
        }
    }
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    for kind in [
        DocumentKind::Waiver,
        DocumentKind::CodeOfConduct,
        DocumentKind::PhotoRelease,
    ] {
        if wanted.contains(&kind.as_db()) {
            db::admin::require_document(&mut tx, id, kind.as_db()).await?;
        } else {
            db::admin::unrequire_document(&mut tx, id, kind.as_db()).await?;
        }
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "program.documents_set",
        "program",
        id,
        &["required_documents"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "kinds": wanted })).into_response())
}

// ---------- forms (league admins) ----------

pub async fn documents(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    admin.require_league()?;
    Ok(
        Json(json!({ "documents": db::admin::current_documents(&state.pools.write).await? }))
            .into_response(),
    )
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentIn {
    kind: String,
    title: String,
    body_text: String,
}

/// `POST /api/v1/admin/documents`: publishes a new version of a form. Needs
/// a fresh two-step code, because people will sign this text.
pub async fn publish_document(
    State(state): State<AppState>,
    admin: Admin,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    admin.require_fresh()?;
    let input: DocumentIn = parse_json(&body)?;
    let mut c = Checker::default();
    let kind = c.check("kind", DocumentKind::from_db(&input.kind));
    let title = c.check("title", one_line::<120>(&input.title));
    let text = c.check(
        "body_text",
        FreeText::<50000>::parse(&input.body_text).map(|t| t.as_str().to_owned()),
    );
    c.finish()?;
    let (Some(kind), Some(title), Some(text)) = (kind, title, text) else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &admin.owner(),
        "admin.publish_document",
        key,
        &hash,
        || async {
            let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
            let (id, version) =
                db::admin::publish_document(&mut tx, kind.as_db(), &title, &text).await?;
            db::audit::record(
                &mut tx,
                &admin.actor(),
                "document.published",
                "document",
                id.uuid(),
                &["kind", "title", "body_text"],
                &rid(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::CREATED, json!({ "id": id, "version": version })))
        },
    )
    .await
}

// ---------- admins (league admins, fresh code) ----------

pub async fn admins(State(state): State<AppState>, admin: Admin) -> Result<Response, AppError> {
    admin.require_league()?;
    Ok(Json(json!({ "admins": db::admin::admins(&state.pools.write).await? })).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantIn {
    email: String,
    role: String,
    team_id: Option<Uuid>,
}

/// `POST /api/v1/admin/admins`: the person must already have an account.
pub async fn grant(
    State(state): State<AppState>,
    admin: Admin,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_league()?;
    admin.require_fresh()?;
    let input: GrantIn = parse_json(&body)?;
    let email = Email::parse(&input.email).map_err(|e| AppError::field("email", e.0))?;
    let (league, team) = match (input.role.as_str(), input.team_id) {
        ("league_admin", None) => (true, None),
        ("team_admin", Some(t)) => (false, Some(t)),
        _ => {
            return Err(AppError::field(
                "role",
                "Choose league admin, or team admin with a team.",
            ));
        }
    };
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let account =
        match db::admin::grant_role(&mut tx, email.as_str(), league, team, &admin.actor()).await? {
            Grant::NoAccount => {
                return Err(AppError::field(
                    "email",
                    "No account uses that email. Ask them to create one first.",
                ));
            }
            Grant::AlreadyHad(a) => {
                return Ok(Json(json!({ "account_id": a, "changed": false })).into_response());
            }
            Grant::Granted(a) => a,
        };
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "role.granted",
        "account",
        account,
        &["role", "team_id"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "account_id": account, "changed": true })),
    )
        .into_response())
}

/// `DELETE /api/v1/admin/admins/{role_id}`: the last league admin can't be
/// removed, and nobody here can remove the IT admin.
pub async fn revoke(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_league()?;
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let (_, role, it_admin) = db::admin::role_owner(&mut tx, id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    // The IT admin's league access is set in stone (the database refuses
    // too); their other roles are theirs to change (design §13o).
    if it_admin && (role == "league_admin" || !admin.is_it()) {
        return Err(AppError::Forbidden(
            "The IT admin's access can only be changed from the server.",
        ));
    }
    let team = db::admin::role_team(&mut tx, id).await?;
    let account = db::admin::revoke_role(&mut tx, id)
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    if db::admin::league_admin_count(&mut *tx).await? == 0 {
        return Err(AppError::Conflict(
            "The league needs at least one league admin.",
        ));
    }
    if let Some(team) = team {
        db::game_day::drop_scorekeeper_for_team(&mut tx, account, team).await?;
    }
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "role.revoked",
        "account",
        account,
        &["role"],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ---------- photos ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhotoQuery {
    alt_text: String,
    /// Optional: the game the photo is from.
    game_id: Option<Uuid>,
}

/// `POST /api/v1/admin/teams/{id}/photos?alt_text=...&game_id=...`: the body is the raw
/// image (JPEG, PNG or WebP, up to 10 MB).
pub async fn upload_photo(
    State(state): State<AppState>,
    admin: Admin,
    Path(team): Path<Uuid>,
    RawQuery(q): RawQuery,
    IdempotencyKey(key): IdempotencyKey,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, AppError> {
    admin.require_team(team)?;
    let q: PhotoQuery = parse_query(q.as_deref())?;
    let alt = one_line::<200>(&q.alt_text).map_err(|e| AppError::field("alt_text", e.0))?;
    let claimed = match headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        Some("image/jpeg") => image::ImageFormat::Jpeg,
        Some("image/png") => image::ImageFormat::Png,
        Some("image/webp") => image::ImageFormat::WebP,
        _ => return Err(AppError::UnsupportedMediaType),
    };
    if body.is_empty() {
        return Err(AppError::field("photo", "Please choose a photo."));
    }
    let game = q.game_id;
    if let Some(g) = game
        && !db::game_day::game_has_team(&state.pools.write, g, team).await?
    {
        return Err(AppError::field("game_id", "Pick one of this team's games."));
    }
    // Cheap check now, so an obviously wrong file is refused while they watch.
    match media::sniff(&body) {
        None => {
            return Err(AppError::field(
                "photo",
                "That file isn't a JPEG, PNG or WebP photo.",
            ));
        }
        Some(found) if found != claimed => {
            return Err(AppError::field(
                "photo",
                "The file's contents don't match its type.",
            ));
        }
        Some(_) => {}
    }
    let file = super::uploads::Incoming {
        team: Some(team),
        kind: db::uploads::PHOTO,
        content_type: claimed.to_mime_type(),
        label: &alt,
        game,
        body: &body,
    };
    super::uploads::enqueue(&state, &admin, key, file).await
}

/// `DELETE /api/v1/admin/photos/{id}`
pub async fn delete_photo(
    State(state): State<AppState>,
    admin: Admin,
    Path(id): Path<Uuid>,
) -> Result<Response, AppError> {
    admin.require_fresh()?;
    let mut tx = db::admin::begin(&state.pools.write, &admin.scope()).await?;
    let key = db::admin::delete_photo(&mut tx, PhotoId::from_uuid(id))
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    db::audit::record(
        &mut tx,
        &admin.actor(),
        "photo.deleted",
        "photo",
        id,
        &[],
        &rid(),
    )
    .await?;
    tx.commit().await?;
    // The file goes after the commit; if that fails, the photo already
    // stopped being served because its record is gone.
    if let Err(e) = state.media.delete(&key).await {
        tracing::warn!(error = %e, "could not remove photo file");
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// `GET /api/v1/teams/{slug}/photos` (public)
pub async fn team_photos(
    State(state): State<AppState>,
    Path(slug): Path<String>,
) -> Result<Response, AppError> {
    let slug = Slug::parse(&slug).map_err(|_| AppError::NotFound("Not found."))?;
    let team = db::public::teams(&state.pools.read)
        .await?
        .into_iter()
        .find(|t| t.slug == slug.as_str())
        .ok_or(AppError::NotFound("Not found."))?;
    let photos = db::admin::team_photos(&state.pools.read, TeamId::from_uuid(team.id)).await?;
    let list: Vec<_> = photos
        .iter()
        .map(|p| json!({ "id": p.id, "url": format!("/media/{}", p.storage_key), "width": p.width, "height": p.height, "alt_text": p.alt_text }))
        .collect();
    Ok(([super::PUBLIC_CACHE], Json(json!({ "photos": list }))).into_response())
}

/// `GET /media/{key}`: only files that still have a photo record are served.
pub async fn media_file(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, AppError> {
    if !media::valid_key(&key) {
        return Err(AppError::NotFound("Not found."));
    }
    if key.ends_with(".pdf") {
        return document(&state, &key).await;
    }
    if !db::admin::photo_exists(&state.pools.read, &key).await? {
        return Err(AppError::NotFound("Not found."));
    }
    let (body, size) = stored(&state, &key).await?;
    Ok((
        [
            (header::CONTENT_TYPE, "image/jpeg".to_owned()),
            (
                header::CACHE_CONTROL,
                // Short, so a removed photo disappears within the hour.
                "public, max-age=3600".to_owned(),
            ),
            (header::CONTENT_DISPOSITION, "inline".to_owned()),
            (header::CONTENT_LENGTH, size.to_string()),
        ],
        body,
    )
        .into_response())
}

/// A stored file. The store being unreachable is our fault (500), not "no
/// such file" (404), which a browser or Cloudflare might remember.
async fn stored(state: &AppState, key: &str) -> Result<(Body, u64), AppError> {
    state
        .media
        .open(key)
        .await
        .map_err(AppError::Internal)?
        .ok_or(AppError::NotFound("Not found."))
}

/// A public PDF: always a download, named after its title.
async fn document(state: &AppState, key: &str) -> Result<Response, AppError> {
    let gone = || AppError::NotFound("Not found.");
    let title = db::uploads::file_title(&state.pools.read, key)
        .await?
        .ok_or_else(gone)?;
    let (body, size) = stored(state, key).await?;
    let name: String = title
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let name = name
        .split('-')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let name = if name.is_empty() {
        "document".to_owned()
    } else {
        name
    };
    Ok((
        [
            (header::CONTENT_TYPE, "application/pdf".to_owned()),
            // Short, so a removed document disappears within the hour.
            (header::CACHE_CONTROL, "public, max-age=3600".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}.pdf\""),
            ),
            (header::CONTENT_LENGTH, size.to_string()),
        ],
        body,
    )
        .into_response())
}
