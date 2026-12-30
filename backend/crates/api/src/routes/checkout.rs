//! Paying for things: shop items, game tickets, sign-up fees and donations
//! (design §7). Card details only ever go to Stripe.
//!
//! Promises:
//! - Only a signed-in account with a confirmed email can pay, and every order
//!   belongs to that account. There is no field for buying on someone else's
//!   behalf; a sign-up fee can be paid only by the player or their guardian.
//! - The browser sends only what and how many. Quantities and donations are
//!   checked types, so zero or negative amounts are refused before anything
//!   else happens, and the database refuses them again.
//! - Prices come from the database, from the same statement that takes the
//!   stock, so nobody can change a price between "check" and "buy".
//! - An order becomes paid only when Stripe's signed message says so, and the
//!   amount Stripe took equals our total to the cent. Each message counts once.
use super::shared::{Checker, limit_hourly, request_hash};
use crate::extract::{IdempotencyKey, parse_json};
use crate::payments::{
    self, CHECKOUT_PAGE_SECS, ChargeObject, Event, HOLD_SECS, PageLine, PageObject, PageRequest,
};
use crate::session::{Admin, Session};
use crate::{AppError, AppState, idempotent};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use domain::Cents;
use domain::ids::OrderId;
use domain::order::{
    BIG_DONATION_CENTS, CartItem, Donation, HoldStatus, LineKind, MAX_ITEMS, OrderStatus, Price,
    Quantity, check_cart, line_total, order_total,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

// ---------- what the browser may send ----------

/// One thing to buy. Exactly these shapes; any other field (a price, a
/// "paid" flag, someone else's email) gets the whole request refused (I1).
/// Unpaid orders one account may hold at once.
const MAX_UNPAID: i64 = 3;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ItemIn {
    Product { product_id: Uuid, qty: i64 },
    Ticket { game_id: Uuid, qty: i64 },
    RegistrationFee { registration_id: Uuid },
    Donation { amount_cents: i64 },
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutIn {
    items: Vec<ItemIn>,
}

/// Turns what was sent into checked cart items, or field errors.
/// Needs: the request. Gives: 1–10 items, each with a quantity of at least 1,
/// nothing twice, at most one donation (also returned on its own).
fn read_cart(input: &CheckoutIn) -> Result<(Vec<CartItem>, Option<Donation>), AppError> {
    if input.items.len() > MAX_ITEMS {
        return Err(AppError::field(
            "items",
            "One order can hold at most 10 items.",
        ));
    }
    let mut c = Checker::default();
    let mut items = Vec::with_capacity(input.items.len());
    let mut donation = None;
    for (i, item) in input.items.iter().enumerate() {
        match item {
            ItemIn::Product { product_id, qty } => {
                if let Some(q) = c.check(&format!("items[{i}].qty"), Quantity::new(*qty)) {
                    items.push(CartItem {
                        kind: LineKind::Product,
                        target: Some(*product_id),
                        qty: q,
                    });
                }
            }
            ItemIn::Ticket { game_id, qty } => {
                if let Some(q) = c.check(&format!("items[{i}].qty"), Quantity::new(*qty)) {
                    items.push(CartItem {
                        kind: LineKind::Ticket,
                        target: Some(*game_id),
                        qty: q,
                    });
                }
            }
            ItemIn::RegistrationFee { registration_id } => items.push(CartItem {
                kind: LineKind::RegistrationFee,
                target: Some(*registration_id),
                qty: Quantity::ONE,
            }),
            ItemIn::Donation { amount_cents } => {
                if let Some(d) = c.check(
                    &format!("items[{i}].amount_cents"),
                    Donation::new(*amount_cents),
                ) {
                    donation = Some(d);
                    items.push(CartItem {
                        kind: LineKind::Donation,
                        target: None,
                        qty: Quantity::ONE,
                    });
                }
            }
        }
    }
    c.finish()?;
    check_cart(&items).map_err(|e| AppError::field("items", e.0))?;
    Ok((items, donation))
}

/// One priced line, ready to save.
struct Priced {
    item: CartItem,
    name: String,
    unit: Price,
    total: Cents,
}

/// `POST /api/v1/checkout`: makes an order and Stripe's page to pay it.
pub async fn create(
    State(state): State<AppState>,
    Session(s): Session,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    if !s.row.verified {
        return Err(AppError::Forbidden(
            "Please confirm your email address before paying.",
        ));
    }
    let input: CheckoutIn = parse_json(&body)?;
    let (mut items, donation) = read_cart(&input)?;
    // Stock is always taken in the same order, so two carts never deadlock (C7c).
    items.sort_by_key(|i| (i.kind, i.target));

    let account = s.account();
    let owner = format!("acct:{account}");
    let hash = request_hash(&input)?;
    idempotent::run(&state, &owner, "checkout.create", key, &hash, || async {
        limit_hourly(
            &state,
            "checkout-account",
            "account",
            &owner,
            state.config.limits.checkout_per_account_per_hour,
        )
        .await?;

        let order_id = OrderId::new();
        let mut tx = state.pools.write.begin().await?;
        if db::orders::unpaid_count(&mut tx, account.uuid()).await? >= MAX_UNPAID {
            return Err(AppError::Conflict(
                "You have 3 unfinished orders. Finish or cancel one of them first.",
            ));
        }
        let mut priced: Vec<Priced> = Vec::with_capacity(items.len());
        for item in &items {
            let qty = item.qty.as_i32();
            let (name, unit_cents) = match (item.kind, item.target) {
                (LineKind::Product, Some(id)) => {
                    let t = db::orders::take_product(&mut tx, id, qty).await?.ok_or_else(|| {
                        AppError::field("items", "Something in your cart is sold out or no longer for sale.")
                    })?;
                    (t.name, t.price_cents)
                }
                (LineKind::Ticket, Some(game)) => match db::orders::take_tickets(&mut tx, game, qty).await? {
                    Some(t) => (t.name, t.price_cents),
                    None => {
                        let limit = db::orders::ticket_limit(&mut tx, game).await?;
                        return Err(match limit {
                            Some(max) if qty > max => AppError::field(
                                "items",
                                &format!("Each order can have at most {max} tickets for that game."),
                            ),
                            _ => AppError::field(
                                "items",
                                "Tickets for that game are sold out or not on sale.",
                            ),
                        });
                    }
                },
                (LineKind::RegistrationFee, Some(reg)) => {
                    // Only the player, or their guardian on record (U4: anyone
                    // else sees "not found", the same as a made-up ID).
                    let fee = db::orders::lock_fee(&mut tx, reg, &s.row.email)
                        .await?
                        .ok_or(AppError::NotFound("Not found."))?;
                    (
                        format!("Sign-up fee: {} ({})", fee.program_name, fee.player_name),
                        fee.fee_cents,
                    )
                }
                (LineKind::Donation, None) => (
                    "Donation to the Liberty Basketball Association".to_owned(),
                    donation
                        .map(|d| d.price().cents().get())
                        .ok_or_else(|| AppError::Internal("donation missing".into()))?,
                ),
                _ => return Err(AppError::Internal("cart item without its target".into())),
            };
            let unit = Price::new(unit_cents)
                .map_err(|e| AppError::field("items", e.0))?;
            let total = line_total(unit, item.qty).map_err(|e| AppError::field("items", e.0))?;
            priced.push(Priced {
                item: *item,
                name,
                unit,
                total,
            });
        }
        let totals: Vec<Cents> = priced.iter().map(|p| p.total).collect();
        let total = order_total(&totals).map_err(|e| AppError::field("items", e.0))?;

        db::orders::insert_order(
            &mut tx,
            &db::orders::NewOrder {
                id: order_id,
                account,
                total_cents: total.cents().get(),
                hold_secs: HOLD_SECS,
            },
        )
        .await?;
        for (n, p) in priced.iter().enumerate() {
            let line_no = i16::try_from(n)
                .ok()
                .and_then(|n| n.checked_add(1))
                .ok_or_else(|| AppError::Internal("too many lines".into()))?;
            db::orders::insert_line(
                &mut tx,
                &db::orders::NewLine {
                    order: order_id,
                    line_no,
                    kind: p.item.kind,
                    target: p.item.target,
                    name: &p.name,
                    unit_cents: p.unit.cents().get(),
                    qty: p.item.qty.as_i32(),
                    line_cents: p.total.get(),
                },
            )
            .await?;
            if let Some(target) = p.item.target {
                let held =
                    db::orders::insert_hold(&mut tx, order_id, p.item.kind, target, p.item.qty.as_i32())
                        .await?;
                if !held {
                    return Err(AppError::Conflict(
                        "This sign-up fee is already paid, or a payment for it is in progress. Check your orders, or cancel the unfinished one first.",
                    ));
                }
            }
        }
        db::audit::record(
            &mut tx,
            &owner,
            "order.created",
            "order",
            order_id.uuid(),
            &["status", "total_cents"],
            &crate::error::current_request_id(),
        )
        .await?;
        tx.commit().await?;

        // Stripe is called after the commit, never inside it (C6).
        let site = &state.config.public_site_url;
        let request = PageRequest {
            order_id: order_id.uuid(),
            attempt: 1,
            email: s.row.email.clone(),
            lines: priced
                .iter()
                .map(|p| PageLine {
                    name: p.name.clone(),
                    unit_cents: p.unit.cents().get(),
                    qty: p.item.qty.as_i32(),
                })
                .collect(),
            success_url: format!("{site}/checkout/done?order={order_id}"),
            cancel_url: format!("{site}/checkout/cancelled?order={order_id}"),
            expires_at_unix: OffsetDateTime::now_utc()
                .unix_timestamp()
                .saturating_add(CHECKOUT_PAGE_SECS),
        };
        match state.config.payments.create_page(&request, site).await {
            Ok(page) => {
                db::orders::set_session(&state.pools.write, order_id, &page.id).await?;
                Ok((
                    StatusCode::CREATED,
                    json!({
                        "order_id": order_id,
                        "checkout_url": page.url,
                        "total_cents": total.cents(),
                    }),
                ))
            }
            Err(e) => {
                tracing::warn!(error = ?e, order = %order_id, "could not make the Stripe page");
                let mut tx = state.pools.write.begin().await?;
                db::orders::expire(&mut tx, order_id.uuid()).await?;
                tx.commit().await?;
                Err(AppError::Busy)
            }
        }
    })
    .await
}

// ---------- reading and cancelling your own orders ----------

#[derive(Serialize)]
struct OrderOut {
    id: Uuid,
    status: String,
    total_cents: i64,
    refunded_cents: i64,
    #[serde(with = "time::serde::rfc3339")]
    created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    paid_at: Option<OffsetDateTime>,
    lines: Vec<db::orders::LineRow>,
}

async fn order_out(state: &AppState, o: db::orders::OrderRow) -> Result<OrderOut, AppError> {
    let lines = db::orders::lines(&state.pools.write, o.id).await?;
    let refunded_cents = db::orders::refunded(&state.pools.write, o.id).await?;
    Ok(OrderOut {
        id: o.id,
        status: o.status,
        total_cents: o.total_cents,
        refunded_cents,
        created_at: o.created_at,
        paid_at: o.paid_at,
        lines,
    })
}

/// `GET /api/v1/orders/{id}`: one of your orders (someone else's is "not found").
pub async fn get_order(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, AppError> {
    // The save pool: the "confirming payment" page must see Stripe's update at once.
    let o = db::orders::my_order(&state.pools.write, id, s.account())
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    Ok(Json(json!(order_out(&state, o).await?)))
}

/// `GET /api/v1/orders`: your latest orders.
pub async fn my_orders(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Json<serde_json::Value>, AppError> {
    let rows = db::orders::my_orders(&state.pools.write, s.account()).await?;
    let mut out = Vec::with_capacity(rows.len());
    for o in rows {
        out.push(order_out(&state, o).await?);
    }
    Ok(Json(json!({ "orders": out })))
}

/// `POST /api/v1/orders/{id}/cancel`: gives back held stock if not yet paid.
pub async fn cancel(
    State(state): State<AppState>,
    Session(s): Session,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, AppError> {
    let mut tx = state.pools.write.begin().await?;
    let o = db::orders::lock_order(&mut tx, id)
        .await?
        .filter(|o| o.account_id == s.account().uuid())
        .ok_or(AppError::NotFound("Not found."))?;
    let cancelled = db::orders::expire(&mut tx, id).await?;
    if cancelled {
        db::audit::record(
            &mut tx,
            &format!("acct:{}", s.account()),
            "order.cancelled",
            "order",
            id,
            &["status"],
            &crate::error::current_request_id(),
        )
        .await?;
    }
    tx.commit().await?;
    // Close Stripe's page too, so it can't be paid later (best effort; a late
    // payment is still handled safely by the webhook).
    if cancelled
        && let Some(page) = &o.stripe_session_id
        && let Err(e) = state.config.payments.expire_page(page).await
    {
        tracing::warn!(error = ?e, order = %id, "could not close the Stripe page");
    }
    let status = if cancelled {
        "expired"
    } else {
        o.status.as_str()
    };
    Ok(Json(json!({ "status": status })))
}

/// `GET /api/v1/me/fees`: sign-up fees you can pay (yours, or as the guardian).
pub async fn fees_due(
    State(state): State<AppState>,
    Session(s): Session,
) -> Result<Json<serde_json::Value>, AppError> {
    if !s.row.verified {
        return Ok(Json(json!({ "fees": [] })));
    }
    let fees: Vec<serde_json::Value> = db::orders::fees_due(&state.pools.write, &s.row.email)
        .await?
        .into_iter()
        .map(|f| {
            json!({
                "registration_id": f.registration_id,
                "program_name": f.program_name,
                "player_name": f.player_name,
                "fee_cents": f.fee_cents,
            })
        })
        .collect();
    Ok(Json(json!({ "fees": fees })))
}

// ---------- what's for sale (public) ----------

/// `GET /api/v1/shop`
pub async fn shop(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let items = db::orders::shop(&state.pools.read).await?;
    Ok(([super::PUBLIC_CACHE], Json(json!({ "products": items }))))
}

/// `GET /api/v1/tickets`
pub async fn tickets(State(state): State<AppState>) -> Result<impl IntoResponse, AppError> {
    let games = db::orders::ticket_games(&state.pools.read).await?;
    Ok(([super::PUBLIC_CACHE], Json(json!({ "games": games }))))
}

/// `GET /api/v1/admin/orders`: league admins only.
pub async fn admin_orders(
    State(state): State<AppState>,
    admin: Admin,
) -> Result<Json<serde_json::Value>, AppError> {
    admin.require_league()?;
    let orders = db::orders::admin_orders(&state.pools.write).await?;
    Ok(Json(json!({ "orders": orders })))
}

// ---------- Stripe's messages (P4) ----------

/// `POST /api/v1/stripe/webhook`. No login, CSRF token or idempotency key:
/// the signature is the proof (I8).
pub async fn webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, AppError> {
    let signature = headers
        .get("stripe-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let now = OffsetDateTime::now_utc().unix_timestamp();
    if payments::verify_signature(&body, signature, &state.config.stripe_webhook_secret.0, now)
        .is_err()
    {
        tracing::warn!("refused a Stripe message with a bad signature");
        return Err(AppError::BadRequest("Bad signature."));
    }
    let event: Event =
        serde_json::from_slice(&body).map_err(|_| AppError::BadRequest("Unreadable message."))?;
    handle_event(&state, event).await?;
    Ok(StatusCode::OK)
}

async fn handle_event(state: &AppState, event: Event) -> Result<(), AppError> {
    if !payments::valid_stripe_id(&event.id, "evt_") {
        return Err(AppError::BadRequest("Unreadable message."));
    }
    match event.kind.as_str() {
        "checkout.session.completed" | "checkout.session.async_payment_succeeded" => {
            let page: PageObject = serde_json::from_value(event.data.object)
                .map_err(|_| AppError::BadRequest("Unreadable message."))?;
            if page.payment_status.as_deref() != Some("paid") {
                return Ok(()); // a slower payment method: wait for its own message
            }
            on_paid(state, &event.id, &event.kind, page).await
        }
        "checkout.session.expired" => {
            let page: PageObject = serde_json::from_value(event.data.object)
                .map_err(|_| AppError::BadRequest("Unreadable message."))?;
            on_page_expired(state, &event.id, &event.kind, page).await
        }
        "charge.refunded" => {
            let charge: ChargeObject = serde_json::from_value(event.data.object)
                .map_err(|_| AppError::BadRequest("Unreadable message."))?;
            on_refund(state, &event.id, &event.kind, charge).await
        }
        _ => Ok(()), // not something we act on
    }
}

fn order_of(page: &PageObject) -> Option<Uuid> {
    page.client_reference_id
        .as_deref()
        .and_then(|s| Uuid::parse_str(s).ok())
}

/// Stripe says a checkout page was paid. All in one transaction: if anything
/// fails, nothing is saved, and Stripe's resend gets a clean second try.
async fn on_paid(
    state: &AppState,
    event_id: &str,
    kind: &str,
    page: PageObject,
) -> Result<(), AppError> {
    let Some(order_id) = order_of(&page) else {
        tracing::warn!(event = %event_id, "paid page has no order of ours");
        return Ok(());
    };
    let mut tx = state.pools.write.begin().await?;
    if !db::orders::record_event(&mut tx, event_id, kind).await? {
        return Ok(()); // already handled: Stripe sent it again
    }
    let Some(order) = db::orders::lock_order(&mut tx, order_id).await? else {
        tracing::warn!(event = %event_id, "paid page for an unknown order");
        tx.commit().await?;
        return Ok(());
    };
    let from = match order.status() {
        Some(s @ (OrderStatus::Pending | OrderStatus::Expired)) => s,
        _ => {
            tx.commit().await?; // already paid or flagged
            return Ok(());
        }
    };
    let intent = page
        .payment_intent
        .clone()
        .filter(|p| payments::valid_stripe_id(p, "pi_"));
    // The money Stripe actually took, recorded whatever happens next.
    let received = page.amount_total.filter(|a| *a >= 1);

    // 1. Stripe's amount and currency must equal our total, to the cent.
    let same_page = order
        .stripe_session_id
        .as_deref()
        .is_none_or(|s| s == page.id);
    let amount_ok = page.amount_total == Some(order.total_cents)
        && page.currency.as_deref() == Some(order.currency.as_str())
        && same_page;
    let Some(intent) = intent else {
        flag(
            state,
            &mut tx,
            order_id,
            from,
            "Stripe's message had no payment ID",
            None,
            None,
        )
        .await?;
        return Ok(tx.commit().await?);
    };
    if !amount_ok {
        flag(
            state,
            &mut tx,
            order_id,
            from,
            "The amount Stripe took doesn't match the order",
            Some(&intent),
            received,
        )
        .await?;
        return Ok(tx.commit().await?);
    }

    // 2. Every sign-up fee must still be waiting for payment.
    let lines = db::orders::lines(&mut *tx, order_id).await?;
    for l in lines
        .iter()
        .filter(|l| l.kind == LineKind::RegistrationFee.as_db())
    {
        let Some(reg) = l.target else { continue };
        let still_due =
            db::registrations::lock(&mut tx, domain::ids::RegistrationId::from_uuid(reg))
                .await?
                .is_some_and(|r| r.status == "pending_payment");
        if !still_due {
            flag_and_refund(
                state,
                &mut tx,
                order_id,
                from,
                "The sign-up was no longer waiting for payment",
                &intent,
                received,
            )
            .await?;
            return Ok(tx.commit().await?);
        }
    }

    // 3. Holds become sales. A hold that already ran out must take its stock
    //    again; if that fails, nothing is taken and the payment is refunded.
    let holds = db::orders::holds(&mut tx, order_id).await?;
    let mut retake = sqlx::Connection::begin(&mut *tx).await?; // a savepoint: undone as a whole if anything is gone
    let mut all_there = true;
    for h in &holds {
        let ok = match h.status.as_str() {
            "active" => {
                db::orders::move_hold(&mut retake, h.id, HoldStatus::Active, HoldStatus::Converted)
                    .await?
            }
            "released" => {
                let back = match h.kind.as_str() {
                    "product" => db::orders::take_product(&mut retake, h.target, h.qty)
                        .await?
                        .is_some(),
                    "ticket" => db::orders::take_tickets(&mut retake, h.target, h.qty)
                        .await?
                        .is_some(),
                    _ => !db::orders::fee_held_elsewhere(&mut retake, h.target, order_id).await?,
                };
                back && db::orders::move_hold(
                    &mut retake,
                    h.id,
                    HoldStatus::Released,
                    HoldStatus::Converted,
                )
                .await?
            }
            _ => false,
        };
        if !ok {
            all_there = false;
            break;
        }
    }
    if !all_there {
        retake.rollback().await?;
        flag_and_refund(
            state,
            &mut tx,
            order_id,
            from,
            "Paid after the hold ran out, and an item was gone",
            &intent,
            received,
        )
        .await?;
        return Ok(tx.commit().await?);
    }
    retake.commit().await?;

    // 4. Paid, exactly once (C9), with the money recorded in the ledger (D6).
    if !db::orders::mark_paid(&mut tx, order_id, from, &intent).await? {
        return Err(AppError::Internal("order changed while being paid".into()));
    }
    db::orders::add_ledger(&mut tx, order_id, "payment", order.total_cents, &intent).await?;
    for l in lines
        .iter()
        .filter(|l| l.kind == LineKind::RegistrationFee.as_db())
    {
        if let Some(reg) = l.target {
            db::registrations::move_status(
                &mut tx,
                domain::ids::RegistrationId::from_uuid(reg),
                "pending_payment",
                "confirmed",
                None,
            )
            .await?;
        }
    }
    db::jobs::enqueue(
        &mut tx,
        db::jobs::SEND_RECEIPT,
        &json!({ "order_id": order_id }),
    )
    .await?;
    let big_gift = lines
        .iter()
        .any(|l| l.kind == LineKind::Donation.as_db() && l.line_cents >= BIG_DONATION_CENTS);
    if big_gift {
        db::jobs::enqueue(
            &mut tx,
            db::jobs::NOTIFY_LEAGUE,
            &json!({ "order_id": order_id, "reason": "big_donation" }),
        )
        .await?;
    }
    db::audit::record(
        &mut tx,
        "stripe",
        "order.paid",
        "order",
        order_id,
        &["status"],
        event_id,
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Marks an order for a person to look at and tells the league.
async fn flag(
    _state: &AppState,
    tx: &mut sqlx::PgConnection,
    order: Uuid,
    from: OrderStatus,
    reason: &str,
    intent: Option<&str>,
    received: Option<i64>,
) -> Result<(), AppError> {
    db::orders::mark_review(&mut *tx, order, from, reason, intent).await?;
    if let (Some(intent), Some(amount)) = (intent, received) {
        db::orders::add_ledger(&mut *tx, order, "payment", amount, intent).await?;
    }
    db::jobs::enqueue(
        &mut *tx,
        db::jobs::NOTIFY_LEAGUE,
        &json!({ "order_id": order, "reason": "needs_review" }),
    )
    .await?;
    db::audit::record(
        &mut *tx,
        "stripe",
        "order.needs_review",
        "order",
        order,
        &["status"],
        "webhook",
    )
    .await?;
    tracing::warn!(order = %order, reason, "order needs review");
    Ok(())
}

async fn flag_and_refund(
    state: &AppState,
    tx: &mut sqlx::PgConnection,
    order: Uuid,
    from: OrderStatus,
    reason: &str,
    intent: &str,
    received: Option<i64>,
) -> Result<(), AppError> {
    flag(state, &mut *tx, order, from, reason, Some(intent), received).await?;
    db::jobs::enqueue(
        &mut *tx,
        db::jobs::REFUND_ORDER,
        &json!({ "order_id": order, "payment_intent": intent }),
    )
    .await?;
    Ok(())
}

/// Stripe's page timed out unpaid: give the stock back, exactly once.
async fn on_page_expired(
    state: &AppState,
    event_id: &str,
    kind: &str,
    page: PageObject,
) -> Result<(), AppError> {
    let Some(order_id) = order_of(&page) else {
        return Ok(());
    };
    let mut tx = state.pools.write.begin().await?;
    if !db::orders::record_event(&mut tx, event_id, kind).await? {
        return Ok(());
    }
    if db::orders::expire(&mut tx, order_id).await? {
        db::audit::record(
            &mut tx,
            "stripe",
            "order.expired",
            "order",
            order_id,
            &["status"],
            event_id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// A refund made in Stripe's dashboard (P6): add it to the ledger.
async fn on_refund(
    state: &AppState,
    event_id: &str,
    kind: &str,
    charge: ChargeObject,
) -> Result<(), AppError> {
    let Some(intent) = charge
        .payment_intent
        .filter(|p| payments::valid_stripe_id(p, "pi_"))
    else {
        return Ok(());
    };
    let mut tx = state.pools.write.begin().await?;
    if !db::orders::record_event(&mut tx, event_id, kind).await? {
        return Ok(());
    }
    let Some(order) = db::orders::lock_order_by_intent(&mut tx, &intent).await? else {
        tx.commit().await?;
        return Ok(());
    };
    if charge.currency != "usd" {
        tracing::warn!(order = %order.id, "refund in an unexpected currency");
    }
    // Stripe reports the running total refunded; record only what's new.
    let already = db::orders::refunded(&mut *tx, order.id).await?;
    let new = charge.amount_refunded.saturating_sub(already);
    if new >= 1 {
        db::orders::add_ledger(&mut tx, order.id, "refund", new, event_id).await?;
        db::audit::record(
            &mut tx,
            "stripe",
            "order.refunded",
            "order",
            order.id,
            &["refund"],
            event_id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

// ---------- test stand-in for Stripe (never in production) ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestPayIn {
    order_id: Uuid,
    outcome: TestOutcome,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum TestOutcome {
    Pay,
    Expire,
}

/// `POST /api/v1/dev/test-pay`: pretends to be Stripe for your own order, by
/// sending a correctly signed message through the real webhook code. Only
/// exists while payments are the stand-in; otherwise "not found".
pub async fn test_pay(
    State(state): State<AppState>,
    Session(s): Session,
    body: Bytes,
) -> Result<Json<serde_json::Value>, AppError> {
    if !state.config.payments.is_fake() {
        return Err(AppError::NotFound("Not found."));
    }
    let input: TestPayIn = parse_json(&body)?;
    let o = db::orders::my_order(&state.pools.write, input.order_id, s.account())
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    let page_id = o.stripe_session_id.clone().unwrap_or_default();
    let (kind, object) = match input.outcome {
        TestOutcome::Pay => (
            "checkout.session.completed",
            json!({
                "id": page_id,
                "client_reference_id": o.id.to_string(),
                "amount_total": o.total_cents,
                "currency": "usd",
                "payment_status": "paid",
                "payment_intent": format!("pi_test_fake_{}", o.id.simple()),
            }),
        ),
        TestOutcome::Expire => (
            "checkout.session.expired",
            json!({
                "id": page_id,
                "client_reference_id": o.id.to_string(),
                "amount_total": o.total_cents,
                "currency": "usd",
                "payment_status": "unpaid",
            }),
        ),
    };
    let event = json!({
        "id": format!("evt_test_fake_{}", Uuid::now_v7().simple()),
        "type": kind,
        "data": { "object": object },
    });
    let bytes = serde_json::to_vec(&event).map_err(|e| AppError::Internal(e.to_string()))?;
    let now = OffsetDateTime::now_utc().unix_timestamp();
    let header = payments::sign(&bytes, &state.config.stripe_webhook_secret.0, now);
    // The same checks a real message gets.
    payments::verify_signature(&bytes, &header, &state.config.stripe_webhook_secret.0, now)
        .map_err(|_| AppError::Internal("test signature failed".into()))?;
    let event: Event =
        serde_json::from_slice(&bytes).map_err(|e| AppError::Internal(e.to_string()))?;
    handle_event(&state, event).await?;
    let after = db::orders::my_order(&state.pools.write, o.id, s.account())
        .await?
        .ok_or(AppError::NotFound("Not found."))?;
    Ok(Json(json!({ "status": after.status })))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn parse(v: serde_json::Value) -> Result<CheckoutIn, AppError> {
        parse_json(&serde_json::to_vec(&v).unwrap())
    }

    #[test]
    fn extra_fields_are_refused() {
        let id = Uuid::nil();
        assert!(parse(json!({"items":[{"kind":"product","product_id":id,"qty":1}]})).is_ok());
        for bad in [
            json!({"items":[{"kind":"product","product_id":id,"qty":1,"price_cents":1}]}),
            json!({"items":[{"kind":"donation","amount_cents":500,"for_email":"x@y.co"}]}),
            json!({"items":[{"kind":"ticket","game_id":id,"qty":1,"paid":true}]}),
            json!({"items":[], "account_id": id}),
            json!({"items":[{"kind":"gift_card","qty":1}]}),
            json!({"items":[{"kind":"product","product_id":id,"qty":1.5}]}),
        ] {
            assert!(parse(bad).is_err());
        }
    }

    #[test]
    fn negative_and_zero_amounts_are_refused() {
        let id = Uuid::nil();
        for bad in [
            json!({"items":[{"kind":"product","product_id":id,"qty":-1}]}),
            json!({"items":[{"kind":"product","product_id":id,"qty":0}]}),
            json!({"items":[{"kind":"ticket","game_id":id,"qty":-5}]}),
            json!({"items":[{"kind":"donation","amount_cents":-100}]}),
            json!({"items":[{"kind":"donation","amount_cents":0}]}),
            json!({"items":[{"kind":"donation","amount_cents":99}]}),
        ] {
            assert!(read_cart(&parse(bad).unwrap()).is_err());
        }
        let ok = parse(json!({"items":[{"kind":"donation","amount_cents":100}]})).unwrap();
        assert!(read_cart(&ok).is_ok());
    }
}
