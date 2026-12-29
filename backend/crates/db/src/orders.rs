//! Orders, holds, Stripe messages and the payment ledger (design §7).
//!
//! Promises:
//! - Stock is only taken or returned through the database's own functions,
//!   each one conditional statement, so it can never go below zero (C7a).
//! - Every status change says what it expects the status to be now, and
//!   reports whether it happened, so nothing happens twice (C9).
//! - Orders are always read together with their owner: someone else's order
//!   looks exactly like one that doesn't exist (U4).
use domain::ids::{AccountId, HoldId, LedgerId, OrderId, OrderLineId};
use domain::order::{HoldStatus, LineKind, OrderStatus};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

// ---------- stock ----------

/// What the database handed back when it took stock: the name and the price
/// at that very moment.
#[derive(Debug, Clone)]
pub struct Taken {
    pub name: String,
    pub price_cents: i64,
}

/// Takes `qty` of a product if it's on sale and in stock. None: not for sale,
/// or not enough left. Nothing changes in that case.
pub async fn take_product(
    conn: &mut PgConnection,
    id: Uuid,
    qty: i32,
) -> Result<Option<Taken>, sqlx::Error> {
    sqlx::query_as!(
        Taken,
        r#"SELECT name AS "name!", price_cents AS "price_cents!" FROM lba_take_product($1, $2)"#,
        id,
        qty
    )
    .fetch_optional(conn)
    .await
}

/// Takes `qty` tickets if the game is on sale, hasn't started, has enough left
/// and `qty` is within its per-order limit.
pub async fn take_tickets(
    conn: &mut PgConnection,
    game: Uuid,
    qty: i32,
) -> Result<Option<Taken>, sqlx::Error> {
    sqlx::query_as!(
        Taken,
        r#"SELECT name AS "name!", price_cents AS "price_cents!" FROM lba_take_tickets($1, $2)"#,
        game,
        qty
    )
    .fetch_optional(conn)
    .await
}

/// A game's per-order ticket limit, to explain a refusal. Read only.
pub async fn ticket_limit(conn: &mut PgConnection, game: Uuid) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT max_per_order FROM ticket_inventory WHERE game_id = $1",
        game
    )
    .fetch_optional(conn)
    .await
}

// ---------- sign-up fees ----------

#[derive(Debug, Clone)]
pub struct FeeDue {
    pub registration_id: Uuid,
    pub program_name: String,
    pub player_name: String,
    pub fee_cents: i64,
}

/// Locks a sign-up fee that this email may pay: the registration is waiting
/// for payment, has a fee, and the email is the player's own or the
/// guardian's on record. Anyone else gets None, the same as "doesn't exist".
pub async fn lock_fee(
    conn: &mut PgConnection,
    registration: Uuid,
    payer_email: &str,
) -> Result<Option<FeeDue>, sqlx::Error> {
    sqlx::query_as!(
        FeeDue,
        r#"SELECT r.id AS registration_id, p.name AS program_name, r.full_name AS player_name, r.fee_cents
           FROM registrations r JOIN programs p ON p.id = r.program_id
           WHERE r.id = $1 AND r.status = 'pending_payment' AND r.fee_cents >= 1
             AND (r.email = $2 OR EXISTS (
                   SELECT 1 FROM registration_guardians g
                   WHERE g.registration_id = r.id AND g.email = $2))
           FOR UPDATE OF r"#,
        registration,
        payer_email,
    )
    .fetch_optional(conn)
    .await
}

/// Sign-up fees this email may pay right now (own, or as the guardian).
pub async fn fees_due(
    exec: impl PgExecutor<'_>,
    payer_email: &str,
) -> Result<Vec<FeeDue>, sqlx::Error> {
    sqlx::query_as!(
        FeeDue,
        r#"SELECT r.id AS registration_id, p.name AS program_name, r.full_name AS player_name, r.fee_cents
           FROM registrations r JOIN programs p ON p.id = r.program_id
           WHERE r.status = 'pending_payment' AND r.fee_cents >= 1
             AND (r.email = $1 OR EXISTS (
                   SELECT 1 FROM registration_guardians g
                   WHERE g.registration_id = r.id AND g.email = $1))
           ORDER BY r.created_at, r.id
           LIMIT 20"#,
        payer_email,
    )
    .fetch_all(exec)
    .await
}

// ---------- creating an order ----------

pub struct NewOrder {
    pub id: OrderId,
    pub account: AccountId,
    pub total_cents: i64,
    /// How long holds last: Stripe's 30-minute page plus a 15-minute grace (C8).
    pub hold_secs: i32,
}

/// How many unpaid orders this account is holding stock with. Takes a lock
/// until the transaction ends, so two checkouts at once can't both slip in.
pub async fn unpaid_count(conn: &mut PgConnection, account: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query!(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::uuid::text, 0))",
        account
    )
    .execute(&mut *conn)
    .await?;
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM orders
           WHERE account_id = $1 AND status = 'pending' AND holds_expire_at > now()"#,
        account
    )
    .fetch_one(conn)
    .await
}

pub async fn insert_order(conn: &mut PgConnection, o: &NewOrder) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO orders (id, account_id, total_cents, holds_expire_at)
         VALUES ($1, $2, $3, now() + ($4::int * interval '1 second'))",
        o.id.uuid(),
        o.account.uuid(),
        o.total_cents,
        o.hold_secs,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub struct NewLine<'a> {
    pub order: OrderId,
    pub line_no: i16,
    pub kind: LineKind,
    pub target: Option<Uuid>,
    pub name: &'a str,
    pub unit_cents: i64,
    pub qty: i32,
    pub line_cents: i64,
}

pub async fn insert_line(conn: &mut PgConnection, l: &NewLine<'_>) -> Result<(), sqlx::Error> {
    let (product, game, registration) = targets(l.kind, l.target);
    sqlx::query!(
        "INSERT INTO order_lines (id, order_id, line_no, kind, product_id, game_id, registration_id,
                                  name, unit_cents, qty, line_cents)
         VALUES ($1, $2, $3, ($4::text)::line_kind, $5, $6, $7, $8, $9, $10, $11)",
        OrderLineId::new().uuid(),
        l.order.uuid(),
        l.line_no,
        l.kind.as_db(),
        product,
        game,
        registration,
        l.name,
        l.unit_cents,
        l.qty,
        l.line_cents,
    )
    .execute(conn)
    .await?;
    Ok(())
}

fn targets(kind: LineKind, target: Option<Uuid>) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
    match kind {
        LineKind::Product => (target, None, None),
        LineKind::Ticket => (None, target, None),
        LineKind::RegistrationFee => (None, None, target),
        LineKind::Donation => (None, None, None),
    }
}

/// Holds stock for an order. For a sign-up fee, returns false if another
/// order already holds or paid it (the unique rule refuses a second one).
pub async fn insert_hold(
    conn: &mut PgConnection,
    order: OrderId,
    kind: LineKind,
    target: Uuid,
    qty: i32,
) -> Result<bool, sqlx::Error> {
    let (product, game, registration) = targets(kind, Some(target));
    let n = sqlx::query!(
        "INSERT INTO holds (id, order_id, kind, product_id, game_id, registration_id, qty)
         VALUES ($1, $2, ($3::text)::line_kind, $4, $5, $6, $7)
         ON CONFLICT (registration_id)
           WHERE registration_id IS NOT NULL AND status IN ('active', 'converted')
         DO NOTHING",
        HoldId::new().uuid(),
        order.uuid(),
        kind.as_db(),
        product,
        game,
        registration,
        qty,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Saves the Stripe page's ID, once, while the order is still waiting.
pub async fn set_session(
    exec: impl PgExecutor<'_>,
    order: OrderId,
    session_id: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE orders SET stripe_session_id = $2
         WHERE id = $1 AND status = 'pending' AND stripe_session_id IS NULL",
        order.uuid(),
        session_id,
    )
    .execute(exec)
    .await?
    .rows_affected();
    Ok(n == 1)
}

// ---------- reading orders ----------

#[derive(Debug, Clone)]
pub struct OrderRow {
    pub id: Uuid,
    pub account_id: Uuid,
    pub status: String,
    pub total_cents: i64,
    pub currency: String,
    pub stripe_session_id: Option<String>,
    pub stripe_payment_intent: Option<String>,
    pub created_at: OffsetDateTime,
    pub paid_at: Option<OffsetDateTime>,
}

impl OrderRow {
    pub fn status(&self) -> Option<OrderStatus> {
        OrderStatus::from_db(&self.status).ok()
    }
}

/// Locks an order for the rest of the transaction.
pub async fn lock_order(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<OrderRow>, sqlx::Error> {
    sqlx::query_as!(
        OrderRow,
        r#"SELECT id, account_id, status::text AS "status!", total_cents, currency, stripe_session_id,
                  stripe_payment_intent, created_at, paid_at
           FROM orders WHERE id = $1 FOR UPDATE"#,
        id
    )
    .fetch_optional(conn)
    .await
}

/// Locks the order a Stripe payment belongs to.
pub async fn lock_order_by_intent(
    conn: &mut PgConnection,
    payment_intent: &str,
) -> Result<Option<OrderRow>, sqlx::Error> {
    sqlx::query_as!(
        OrderRow,
        r#"SELECT id, account_id, status::text AS "status!", total_cents, currency, stripe_session_id,
                  stripe_payment_intent, created_at, paid_at
           FROM orders WHERE stripe_payment_intent = $1 FOR UPDATE"#,
        payment_intent
    )
    .fetch_optional(conn)
    .await
}

/// One of this account's orders. Someone else's order gives None.
pub async fn my_order(
    exec: impl PgExecutor<'_>,
    id: Uuid,
    account: AccountId,
) -> Result<Option<OrderRow>, sqlx::Error> {
    sqlx::query_as!(
        OrderRow,
        r#"SELECT id, account_id, status::text AS "status!", total_cents, currency, stripe_session_id,
                  stripe_payment_intent, created_at, paid_at
           FROM orders WHERE id = $1 AND account_id = $2"#,
        id,
        account.uuid()
    )
    .fetch_optional(exec)
    .await
}

/// This account's latest orders.
pub async fn my_orders(
    exec: impl PgExecutor<'_>,
    account: AccountId,
) -> Result<Vec<OrderRow>, sqlx::Error> {
    sqlx::query_as!(
        OrderRow,
        r#"SELECT id, account_id, status::text AS "status!", total_cents, currency, stripe_session_id,
                  stripe_payment_intent, created_at, paid_at
           FROM orders WHERE account_id = $1
           ORDER BY created_at DESC, id DESC LIMIT 50"#,
        account.uuid()
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct LineRow {
    pub line_no: i16,
    pub kind: String,
    pub name: String,
    pub unit_cents: i64,
    pub qty: i32,
    pub line_cents: i64,
    #[serde(skip)]
    pub target: Option<Uuid>,
}

pub async fn lines(exec: impl PgExecutor<'_>, order: Uuid) -> Result<Vec<LineRow>, sqlx::Error> {
    sqlx::query_as!(
        LineRow,
        r#"SELECT line_no, kind::text AS "kind!", name, unit_cents, qty, line_cents,
                  coalesce(product_id, game_id, registration_id) AS target
           FROM order_lines WHERE order_id = $1 ORDER BY line_no LIMIT 10"#,
        order
    )
    .fetch_all(exec)
    .await
}

// ---------- status changes ----------

/// pending or expired → paid, only if it's still `from`.
pub async fn mark_paid(
    conn: &mut PgConnection,
    id: Uuid,
    from: OrderStatus,
    payment_intent: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE orders SET status = 'paid', paid_at = now(), stripe_payment_intent = $3
         WHERE id = $1 AND status = ($2::text)::order_status",
        id,
        from.as_db(),
        payment_intent,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// pending or expired → needs review, with a short reason for the admin.
pub async fn mark_review(
    conn: &mut PgConnection,
    id: Uuid,
    from: OrderStatus,
    reason: &str,
    payment_intent: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE orders SET status = 'needs_review', review_reason = left($3, 200),
                stripe_payment_intent = coalesce($4, stripe_payment_intent)
         WHERE id = $1 AND status = ($2::text)::order_status",
        id,
        from.as_db(),
        reason,
        payment_intent,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

#[derive(Debug, Clone)]
pub struct HoldRow {
    pub id: Uuid,
    pub kind: String,
    pub target: Uuid,
    pub qty: i32,
    pub status: String,
}

pub async fn holds(conn: &mut PgConnection, order: Uuid) -> Result<Vec<HoldRow>, sqlx::Error> {
    sqlx::query_as!(
        HoldRow,
        r#"SELECT id, kind::text AS "kind!", coalesce(product_id, game_id, registration_id) AS "target!",
                  qty, status::text AS "status!"
           FROM holds WHERE order_id = $1
           ORDER BY kind, coalesce(product_id, game_id, registration_id), id"#,
        order
    )
    .fetch_all(conn)
    .await
}

/// Moves one hold, only if it's still `from`. True if this call moved it.
pub async fn move_hold(
    conn: &mut PgConnection,
    id: Uuid,
    from: HoldStatus,
    to: HoldStatus,
) -> Result<bool, sqlx::Error> {
    let name = |s: HoldStatus| match s {
        HoldStatus::Active => "active",
        HoldStatus::Converted => "converted",
        HoldStatus::Released => "released",
    };
    let n = sqlx::query!(
        "UPDATE holds SET status = ($3::text)::hold_status
         WHERE id = $1 AND status = ($2::text)::hold_status",
        id,
        name(from),
        name(to),
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Gives back what a hold took. Call only after `move_hold` returned true,
/// so stock is returned exactly once.
pub async fn return_stock(conn: &mut PgConnection, h: &HoldRow) -> Result<(), sqlx::Error> {
    match h.kind.as_str() {
        "product" => {
            sqlx::query!("SELECT lba_return_product($1, $2)", h.target, h.qty)
                .execute(conn)
                .await?;
        }
        "ticket" => {
            sqlx::query!("SELECT lba_return_tickets($1, $2)", h.target, h.qty)
                .execute(conn)
                .await?;
        }
        _ => {} // a fee hold has no stock
    }
    Ok(())
}

/// Ends a waiting order and gives its stock back, exactly once. False if the
/// order wasn't waiting (already paid, already expired...).
pub async fn expire(conn: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "UPDATE orders SET status = 'expired' WHERE id = $1 AND status = 'pending'",
        id
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if n != 1 {
        return Ok(false);
    }
    for h in holds(conn, id).await? {
        if move_hold(conn, h.id, HoldStatus::Active, HoldStatus::Released).await? {
            return_stock(conn, &h).await?;
        }
    }
    Ok(true)
}

/// Waiting orders whose holds have run out, locked so two workers never
/// handle the same one.
pub async fn due_to_expire(conn: &mut PgConnection, max: i64) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM orders WHERE status = 'pending' AND holds_expire_at < now()
         ORDER BY holds_expire_at LIMIT $1 FOR UPDATE SKIP LOCKED",
        max
    )
    .fetch_all(conn)
    .await
}

// ---------- Stripe messages and the ledger ----------

/// Records a Stripe message. False if it was already handled (Stripe resends).
pub async fn record_event(
    conn: &mut PgConnection,
    id: &str,
    kind: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "INSERT INTO stripe_events (id, type) VALUES ($1, $2) ON CONFLICT (id) DO NOTHING",
        id,
        kind
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// Adds a ledger row. False if this Stripe reference is already recorded.
pub async fn add_ledger(
    conn: &mut PgConnection,
    order: Uuid,
    kind: &str,
    amount_cents: i64,
    stripe_ref: &str,
) -> Result<bool, sqlx::Error> {
    let n = sqlx::query!(
        "INSERT INTO payment_ledger (id, order_id, kind, amount_cents, stripe_ref)
         VALUES ($1, $2, ($3::text)::ledger_kind, $4, $5)
         ON CONFLICT (stripe_ref) DO NOTHING",
        LedgerId::new().uuid(),
        order,
        kind,
        amount_cents,
        stripe_ref,
    )
    .execute(conn)
    .await?
    .rows_affected();
    Ok(n == 1)
}

/// How much has been refunded on an order so far.
pub async fn refunded(exec: impl PgExecutor<'_>, order: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT coalesce(sum(amount_cents), 0)::bigint AS "n!"
           FROM payment_ledger WHERE order_id = $1 AND kind = 'refund'"#,
        order
    )
    .fetch_one(exec)
    .await
}

// ---------- shop and tickets (public, read pool) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct ShopItem {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub price_cents: i64,
    pub sold_out: bool,
}

pub async fn shop(exec: impl PgExecutor<'_>) -> Result<Vec<ShopItem>, sqlx::Error> {
    sqlx::query_as!(
        ShopItem,
        r#"SELECT id, slug, name, description, price_cents,
                  coalesce(stock = 0, false) AS "sold_out!"
           FROM products WHERE active AND price_cents >= 1
           ORDER BY name, id LIMIT 100"#
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct TicketGame {
    pub game_id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub home_team: String,
    pub away_team: Option<String>,
    pub price_cents: i64,
    pub max_per_order: i32,
    pub sold_out: bool,
}

/// Upcoming games with tickets on sale.
pub async fn ticket_games(exec: impl PgExecutor<'_>) -> Result<Vec<TicketGame>, sqlx::Error> {
    sqlx::query_as!(
        TicketGame,
        r#"SELECT g.id AS game_id, g.starts_at, g.venue, h.name AS home_team, a.name AS "away_team?",
                  t.price_cents, t.max_per_order, (t.available = 0) AS "sold_out!"
           FROM ticket_inventory t
           JOIN games g ON g.id = t.game_id
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.status = 'scheduled' AND g.starts_at > now() AND t.price_cents >= 1
           ORDER BY g.starts_at, g.id LIMIT 100"#
    )
    .fetch_all(exec)
    .await
}

// ---------- league admin view ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminOrder {
    pub id: Uuid,
    pub buyer_email: String,
    pub status: String,
    pub total_cents: i64,
    pub refunded_cents: i64,
    pub review_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn admin_orders(exec: impl PgExecutor<'_>) -> Result<Vec<AdminOrder>, sqlx::Error> {
    sqlx::query_as!(
        AdminOrder,
        r#"SELECT o.id, a.email AS buyer_email, o.status::text AS "status!", o.total_cents,
                  coalesce((SELECT sum(l.amount_cents) FROM payment_ledger l
                            WHERE l.order_id = o.id AND l.kind = 'refund'), 0)::bigint AS "refunded_cents!",
                  o.review_reason, o.created_at
           FROM orders o JOIN accounts a ON a.id = o.account_id
           WHERE o.status <> 'expired'
           ORDER BY o.created_at DESC, o.id DESC LIMIT 200"#
    )
    .fetch_all(exec)
    .await
}

/// Whether another order already holds or paid this sign-up fee.
pub async fn fee_held_elsewhere(
    conn: &mut PgConnection,
    registration: Uuid,
    order: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM holds
                          WHERE registration_id = $1 AND order_id <> $2
                            AND status IN ('active', 'converted')) AS "taken!""#,
        registration,
        order
    )
    .fetch_one(conn)
    .await
}

/// The email of the account that owns an order (for its receipt).
pub async fn owner_email(
    exec: impl PgExecutor<'_>,
    order: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT a.email FROM orders o JOIN accounts a ON a.id = o.account_id WHERE o.id = $1",
        order
    )
    .fetch_optional(exec)
    .await
}
