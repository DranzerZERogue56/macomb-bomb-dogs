//! League schedule tools (design §13e): the calendar, the game-day desk, the
//! season builder, change requests, fixing points, and who to tell when a game
//! moves. Days are counted in the league's time zone, America/Detroit, the
//! same zone ticket names use.
use domain::ids::{CorrectionId, GameId, RequestId, ScoreEventId};
use sqlx::{PgConnection, PgExecutor};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

// ---------- calendar and desk ----------

/// A day as "2027-01-05".
pub fn ymd<S: serde::Serializer>(d: &Date, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(&format_args!(
        "{:04}-{:02}-{:02}",
        d.year(),
        u8::from(d.month()),
        d.day()
    ))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScheduleGame {
    pub id: Uuid,
    pub program_id: Uuid,
    pub home_team_id: Uuid,
    pub home_team: String,
    pub away_team_id: Option<Uuid>,
    pub away_team: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    /// The game's day in the league's time zone.
    #[serde(serialize_with = "ymd")]
    pub day: Date,
    pub venue: String,
    pub status: String,
    pub period: Option<i16>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
    pub scorekeepers: Vec<String>,
}

/// Games between two moments, for the admin's teams (or all, for league admins).
pub async fn between(
    exec: impl PgExecutor<'_>,
    all: bool,
    team_ids: &[Uuid],
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<ScheduleGame>, sqlx::Error> {
    sqlx::query_as!(
        ScheduleGame,
        r#"SELECT g.id, g.program_id, g.home_team_id, h.name AS home_team,
                  g.away_team_id, a.name AS "away_team?", g.starts_at,
                  (g.starts_at AT TIME ZONE 'America/Detroit')::date AS "day!",
                  g.venue, g.status::text AS "status!", g.period, g.home_score, g.away_score,
                  ARRAY(SELECT ac.email FROM game_scorekeepers s JOIN accounts ac ON ac.id = s.account_id
                        WHERE s.game_id = g.id ORDER BY ac.email LIMIT 10) AS "scorekeepers!"
           FROM games g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE ($1 OR g.home_team_id = ANY($2) OR g.away_team_id = ANY($2))
             AND g.starts_at >= $3 AND g.starts_at < $4
           ORDER BY g.starts_at, g.id
           LIMIT 500"#,
        all,
        team_ids,
        from,
        to,
    )
    .fetch_all(exec)
    .await
}

/// Whether this account is a league admin (the caller checks two-step login).
pub async fn is_league_admin(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT lba_account_is_league_admin($1) AS "yes!""#,
        account
    )
    .fetch_one(exec)
    .await
}

/// A moment as the league reads it: "Tue, Jan 5 at 7:00 PM".
pub async fn local_label(
    exec: impl PgExecutor<'_>,
    at: OffsetDateTime,
) -> Result<String, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT to_char($1 AT TIME ZONE 'America/Detroit', 'Dy, Mon FMDD "at" FMHH12:MI AM') AS "label!""#,
        at
    )
    .fetch_one(exec)
    .await
}

// ---------- season builder ----------

pub struct NewGame<'a> {
    pub home_team_id: Uuid,
    pub away_team_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: &'a str,
}

/// Adds many games in the caller's transaction: all of them or none.
pub async fn create_games(
    conn: &mut PgConnection,
    program: Uuid,
    games: &[NewGame<'_>],
) -> Result<Vec<GameId>, sqlx::Error> {
    let mut ids = Vec::with_capacity(games.len());
    for g in games {
        let id = GameId::new();
        sqlx::query!(
            "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
             VALUES ($1, $2, $3, $4, $5, $6)",
            id.uuid(),
            program,
            g.home_team_id,
            g.away_team_id,
            g.starts_at,
            g.venue,
        )
        .execute(&mut *conn)
        .await?;
        ids.push(id);
    }
    Ok(ids)
}

/// The local day of each moment, as the database counts it.
pub async fn local_days(
    exec: impl PgExecutor<'_>,
    moments: &[OffsetDateTime],
) -> Result<Vec<Date>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT (m AT TIME ZONE 'America/Detroit')::date AS "day!"
           FROM unnest($1::timestamptz[]) WITH ORDINALITY AS t(m, n) ORDER BY n"#,
        moments,
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct Moved {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
}

/// Postpones every scheduled game between two moments. Returns the games moved.
pub async fn postpone_between(
    conn: &mut PgConnection,
    from: OffsetDateTime,
    to: OffsetDateTime,
) -> Result<Vec<Moved>, sqlx::Error> {
    sqlx::query_as!(
        Moved,
        "UPDATE games SET status = 'postponed'
         WHERE starts_at >= $1 AND starts_at < $2 AND status = 'scheduled'
         RETURNING id, starts_at, venue",
        from,
        to,
    )
    .fetch_all(conn)
    .await
}

/// A game's time, place and status, locked for a change.
#[derive(Debug, Clone)]
pub struct GameNow {
    pub status: String,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub home_team_id: Uuid,
    pub away_team_id: Option<Uuid>,
}

pub async fn lock(conn: &mut PgConnection, game: Uuid) -> Result<Option<GameNow>, sqlx::Error> {
    sqlx::query_as!(
        GameNow,
        r#"SELECT status::text AS "status!", starts_at AS "starts_at!", venue AS "venue!",
                  home_team_id AS "home_team_id!", away_team_id
           FROM lba_lock_game($1)"#,
        game
    )
    .fetch_optional(conn)
    .await
}

/// Moves, postpones or cancels one game. False if it's no longer upcoming.
pub async fn apply_change(
    conn: &mut PgConnection,
    game: Uuid,
    status: &str,
    starts_at: OffsetDateTime,
    venue: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE games SET status = ($2::text)::game_status, starts_at = $3, venue = $4
         WHERE id = $1 AND status IN ('scheduled', 'postponed')",
        game,
        status,
        starts_at,
        venue,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

// ---------- change requests: teams ask, the league decides ----------

pub struct NewRequest<'a> {
    pub game: Uuid,
    pub team: Uuid,
    pub by: Uuid,
    pub kind: &'a str,
    pub new_starts_at: Option<OffsetDateTime>,
    pub new_venue: Option<&'a str>,
    pub note: &'a str,
}

pub async fn add_request(
    conn: &mut PgConnection,
    r: &NewRequest<'_>,
) -> Result<RequestId, sqlx::Error> {
    let id = RequestId::new();
    sqlx::query!(
        "INSERT INTO schedule_requests (id, game_id, team_id, requested_by, kind, new_starts_at, new_venue, note)
         VALUES ($1, $2, $3, $4, ($5::text)::change_kind, $6, $7, $8)",
        id.uuid(),
        r.game,
        r.team,
        r.by,
        r.kind,
        r.new_starts_at,
        r.new_venue,
        r.note,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct RequestRow {
    pub id: Uuid,
    pub game_id: Uuid,
    pub team_id: Uuid,
    pub team: String,
    pub home_team: String,
    pub away_team: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub game_status: String,
    pub kind: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub new_starts_at: Option<OffsetDateTime>,
    pub new_venue: Option<String>,
    pub note: String,
    pub status: String,
    pub answer: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

/// Requests this admin may see (row security limits it to their teams), waiting ones first.
pub async fn requests(conn: &mut PgConnection) -> Result<Vec<RequestRow>, sqlx::Error> {
    sqlx::query_as!(
        RequestRow,
        r#"SELECT r.id, r.game_id, r.team_id, t.name AS team, h.name AS home_team, a.name AS "away_team?",
                  g.starts_at, g.venue, g.status::text AS "game_status!", r.kind::text AS "kind!",
                  r.new_starts_at, r.new_venue, r.note, r.status::text AS "status!", r.answer, r.created_at
           FROM schedule_requests r
           JOIN teams t ON t.id = r.team_id
           JOIN games g ON g.id = r.game_id
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           ORDER BY (r.status = 'pending') DESC, r.created_at DESC
           LIMIT 200"#
    )
    .fetch_all(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct OpenRequest {
    pub game_id: Uuid,
    pub kind: String,
    pub new_starts_at: Option<OffsetDateTime>,
    pub new_venue: Option<String>,
}

/// A waiting request, locked so two admins can't answer it at once.
pub async fn lock_open_request(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<OpenRequest>, sqlx::Error> {
    sqlx::query_as!(
        OpenRequest,
        r#"SELECT game_id, kind::text AS "kind!", new_starts_at, new_venue
           FROM schedule_requests WHERE id = $1 AND status = 'pending' FOR UPDATE"#,
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn answer_request(
    conn: &mut PgConnection,
    id: Uuid,
    approve: bool,
    by: Uuid,
    answer: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let status = if approve { "approved" } else { "declined" };
    let n = sqlx::query!(
        "UPDATE schedule_requests
         SET status = ($2::text)::request_status, decided_by = $3, decided_at = now(), answer = $4
         WHERE id = $1 AND status = 'pending'",
        id,
        status,
        by,
        answer,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

// ---------- fixing points ----------

pub struct Fix<'a> {
    pub game: Uuid,
    pub by: Uuid,
    /// The wrong basket, if one is being changed or taken away.
    pub old: Option<Uuid>,
    /// The right basket, if one is being changed or added.
    pub new: Option<NewPoints>,
    pub reason: &'a str,
}

#[derive(Debug, Clone, Copy)]
pub struct NewPoints {
    pub team: Uuid,
    pub person: Option<Uuid>,
    pub points: i16,
    pub period: i16,
}

/// One fix, all or nothing. False if the game isn't live or finished, or the
/// old basket isn't in this game or was already changed.
pub async fn correct(
    conn: &mut PgConnection,
    f: &Fix<'_>,
) -> Result<Option<CorrectionId>, sqlx::Error> {
    let id = CorrectionId::new();
    let new_id = f.new.map(|_| ScoreEventId::new().uuid());
    let ok = sqlx::query_scalar!(
        r#"SELECT lba_correct_basket($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) AS "ok!""#,
        id.uuid(),
        f.game,
        f.by,
        f.old,
        new_id,
        f.new.map(|n| n.team),
        f.new.and_then(|n| n.person),
        f.new.map(|n| n.points),
        f.new.map(|n| n.period),
        f.reason,
    )
    .fetch_one(conn)
    .await?;
    Ok(ok.then_some(id))
}

/// Every basket in a game, voided ones too, oldest first, for the change history.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HistoryBasket {
    pub id: Uuid,
    pub team_id: Uuid,
    pub roster_id: Option<Uuid>,
    pub player: Option<String>,
    pub jersey_number: Option<i16>,
    pub points: i16,
    pub period: i16,
    pub created_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub voided_by: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub voided_at: Option<OffsetDateTime>,
}

pub async fn history(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<HistoryBasket>, sqlx::Error> {
    sqlx::query_as!(
        HistoryBasket,
        r#"SELECT s.id, s.team_id, r.id AS "roster_id?", p.full_name AS "player?", r.jersey_number AS "jersey_number?",
                  s.points, s.period, c.email AS created_by, s.created_at,
                  v.email AS "voided_by?", s.voided_at
           FROM score_events s
           JOIN games g ON g.id = s.game_id
           JOIN accounts c ON c.id = s.created_by
           LEFT JOIN accounts v ON v.id = s.voided_by
           LEFT JOIN people p ON p.id = s.person_id
           LEFT JOIN roster_entries r ON r.person_id = s.person_id AND r.team_id = s.team_id AND r.program_id = g.program_id
           WHERE s.game_id = $1
           ORDER BY s.created_at, s.id
           LIMIT 1000"#,
        game
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct CorrectionRow {
    pub id: Uuid,
    pub old_event: Option<Uuid>,
    pub new_event: Option<Uuid>,
    pub reason: String,
    pub made_by: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn corrections(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<CorrectionRow>, sqlx::Error> {
    sqlx::query_as!(
        CorrectionRow,
        r#"SELECT c.id, c.old_event, c.new_event, c.reason, a.email AS made_by, c.created_at
           FROM score_corrections c JOIN accounts a ON a.id = c.made_by
           WHERE c.game_id = $1
           ORDER BY c.created_at, c.id
           LIMIT 500"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// Full names and numbers on both teams, for the fix form.
#[derive(Debug, Clone, serde::Serialize)]
pub struct FixPlayer {
    pub roster_id: Uuid,
    pub team_id: Uuid,
    pub full_name: String,
    pub jersey_number: Option<i16>,
}

pub async fn game_players(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<FixPlayer>, sqlx::Error> {
    sqlx::query_as!(
        FixPlayer,
        r#"SELECT r.id AS roster_id, r.team_id, p.full_name, r.jersey_number
           FROM games g
           JOIN roster_entries r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
           JOIN people p ON p.id = r.person_id
           WHERE g.id = $1
           ORDER BY r.team_id, r.jersey_number NULLS LAST, p.full_name
           LIMIT 200"#,
        game
    )
    .fetch_all(exec)
    .await
}

// ---------- telling people about a change ----------

/// Players on both teams, and the guardians of players under 18.
pub async fn team_emails(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT email AS "email!" FROM (
             SELECT p.email
             FROM games g
             JOIN roster_entries r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             JOIN people p ON p.id = r.person_id
             WHERE g.id = $1 AND p.email IS NOT NULL -- walk-ons have no email
             UNION
             SELECT rg.email
             FROM games g
             JOIN roster_entries r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             JOIN registrations reg ON reg.person_id = r.person_id AND reg.program_id = g.program_id
             JOIN registration_guardians rg ON rg.registration_id = reg.id
             WHERE g.id = $1 AND reg.is_minor AND reg.status <> 'cancelled'
           ) e
           ORDER BY 1 LIMIT 500"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// Everyone who paid for tickets to this game.
pub async fn ticket_buyer_emails(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT DISTINCT a.email AS "email!"
           FROM order_lines l
           JOIN orders o ON o.id = l.order_id
           JOIN accounts a ON a.id = o.account_id
           WHERE l.game_id = $1 AND o.status = 'paid'
           ORDER BY 1 LIMIT 2000"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// A paid order with tickets to this game, and what's owed back for them.
#[derive(Debug, Clone)]
pub struct TicketRefund {
    pub order_id: Uuid,
    pub payment_intent: Option<String>,
    pub ticket_cents: i64,
    pub paid_cents: i64,
    pub refunded_cents: i64,
}

pub async fn ticket_refunds(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<TicketRefund>, sqlx::Error> {
    sqlx::query_as!(
        TicketRefund,
        r#"SELECT o.id AS order_id, o.stripe_payment_intent AS payment_intent,
                  (SELECT coalesce(sum(l.line_cents), 0) FROM order_lines l
                    WHERE l.order_id = o.id AND l.game_id = $1)::bigint AS "ticket_cents!",
                  (SELECT coalesce(sum(p.amount_cents), 0) FROM payment_ledger p
                    WHERE p.order_id = o.id AND p.kind = 'payment')::bigint AS "paid_cents!",
                  (SELECT coalesce(sum(p.amount_cents), 0) FROM payment_ledger p
                    WHERE p.order_id = o.id AND p.kind = 'refund')::bigint AS "refunded_cents!"
           FROM orders o
           WHERE o.status = 'paid'
             AND EXISTS (SELECT 1 FROM order_lines l WHERE l.order_id = o.id AND l.game_id = $1)
           ORDER BY o.id
           LIMIT 2000"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// The refund owed to one order for a cancelled game: saved the first time,
/// then the same amount every time after.
pub async fn fix_refund(
    conn: &mut PgConnection,
    game: Uuid,
    order: Uuid,
    amount_cents: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query!(
        "INSERT INTO game_refunds (game_id, order_id, amount_cents) VALUES ($1, $2, $3)
         ON CONFLICT (game_id, order_id) DO NOTHING",
        game,
        order,
        amount_cents,
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query_scalar!(
        "SELECT amount_cents FROM game_refunds WHERE game_id = $1 AND order_id = $2",
        game,
        order,
    )
    .fetch_one(conn)
    .await
}

/// Refunds already fixed for this game, so a retry doesn't work them out again.
pub async fn fixed_refunds(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<(Uuid, i64)>, sqlx::Error> {
    let rows = sqlx::query!(
        "SELECT order_id, amount_cents FROM game_refunds WHERE game_id = $1 ORDER BY order_id LIMIT 2000",
        game,
    )
    .fetch_all(exec)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.order_id, r.amount_cents))
        .collect())
}
