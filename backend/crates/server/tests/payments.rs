//! Paying (design §7, T2, T3): no negative or zero purchases, no buying for
//! someone else, prices only from the database, Stripe's word only when
//! signed, each payment counted once, and stock never below zero.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::{Value, json};
use std::sync::Arc;
use uuid::Uuid;

// ---------- set-up helpers ----------

async fn product(db: &TestDb, price: i64, stock: Option<i32>, active: bool) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO products (id, slug, name, description, price_cents, active, stock)
         VALUES ($1, $2, 'Team hoodie', 'Warm.', $3, $4, $5)",
    )
    .bind(id)
    .bind(format!("p-{}", id.simple()))
    .bind(price)
    .bind(active)
    .bind(stock)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

async fn ticket_game(
    db: &TestDb,
    capacity: i32,
    max_per_order: i32,
    price: i64,
    days: i32,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, now() + ($4::int * interval '1 day'), 'Home gym')",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(days)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ticket_inventory (game_id, capacity, available, max_per_order, price_cents)
         VALUES ($1, $2, $2, $3, $4)",
    )
    .bind(id)
    .bind(capacity)
    .bind(max_per_order)
    .bind(price)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

/// A sign-up waiting for its $50 fee. `guardian` adds a parent on record.
async fn fee_due(db: &TestDb, player: &str, guardian: Option<&str>) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, 'Pat Player', '+13135550123', '2000-01-01', now())",
    )
    .bind(person)
    .bind(player)
    .execute(&db.owner)
    .await
    .unwrap();
    let reg = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO registrations (id, program_id, person_id, status, email, full_name, phone,
                                    date_of_birth, is_minor, emergency_name, emergency_phone, fee_cents)
         VALUES ($1, $2::uuid, $3, 'pending_payment', $4, 'Pat Player', '+13135550123', '2000-01-01',
                 $5, 'Sam Contact', '+13135550124', 5000)",
    )
    .bind(reg)
    .bind(PROGRAM)
    .bind(person)
    .bind(player)
    .bind(guardian.is_some())
    .execute(&db.owner)
    .await
    .unwrap();
    if let Some(g) = guardian {
        sqlx::query(
            "INSERT INTO registration_guardians (registration_id, full_name, email, phone, relationship)
             VALUES ($1, 'Gail Guardian', $2, '+13135550125', 'parent')",
        )
        .bind(reg)
        .bind(g)
        .execute(&db.owner)
        .await
        .unwrap();
    }
    reg
}

async fn buyer<'a>(srv: &'a TestServer, email: &str) -> User<'a> {
    srv.verified_account(email).await;
    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.status, 200, "{}", r.body);
    user.unwrap()
}

async fn stock(db: &TestDb, id: Uuid) -> i64 {
    sqlx::query_scalar::<_, Option<i32>>("SELECT stock FROM products WHERE id = $1")
        .bind(id)
        .fetch_one(&db.owner)
        .await
        .unwrap()
        .map_or(-1, i64::from)
}

async fn tickets_left(db: &TestDb, game: Uuid) -> i64 {
    sqlx::query_scalar::<_, i32>("SELECT available FROM ticket_inventory WHERE game_id = $1")
        .bind(game)
        .fetch_one(&db.owner)
        .await
        .unwrap()
        .into()
}

async fn order_status(db: &TestDb, order: &str) -> String {
    sqlx::query_scalar("SELECT status::text FROM orders WHERE id = $1::uuid")
        .bind(order)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

/// Sends a Stripe-style message, signed like Stripe signs them.
async fn stripe_says(srv: &TestServer, event: &Value) -> u16 {
    let body = event.to_string();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let sig = api::payments::sign(body.as_bytes(), WEBHOOK_SECRET, now);
    srv.post_raw(
        "/api/v1/stripe/webhook",
        &body,
        &[
            ("stripe-signature", &sig),
            ("content-type", "application/json"),
        ],
    )
    .await
    .status
}

fn paid(order: &str, amount: i64, event: &str) -> Value {
    json!({
        "id": event,
        "type": "checkout.session.completed",
        "data": { "object": {
            "id": format!("cs_test_fake_{}", order.replace('-', "")),
            "client_reference_id": order,
            "amount_total": amount,
            "currency": "usd",
            "payment_status": "paid",
            "payment_intent": format!("pi_test_{}", order.replace('-', "")),
        }}
    })
}

fn expired(order: &str, event: &str) -> Value {
    json!({
        "id": event,
        "type": "checkout.session.expired",
        "data": { "object": {
            "id": format!("cs_test_fake_{}", order.replace('-', "")),
            "client_reference_id": order,
            "amount_total": 0,
            "currency": "usd",
            "payment_status": "unpaid",
        }}
    })
}

fn evt() -> String {
    format!("evt_{}", Uuid::now_v7().simple())
}

// ---------- the rules ----------

#[tokio::test]
async fn negative_and_zero_purchases_are_refused() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, Some(10), true).await;
    let game = ticket_game(&db, 100, 10, 1500, 7).await;
    let mut u = buyer(&srv, "fan@example.com").await;

    for item in [
        json!({"kind":"product","product_id":hoodie,"qty":-1}),
        json!({"kind":"product","product_id":hoodie,"qty":0}),
        json!({"kind":"product","product_id":hoodie,"qty":-1000000}),
        json!({"kind":"product","product_id":hoodie,"qty":51}),
        json!({"kind":"ticket","game_id":game,"qty":-3}),
        json!({"kind":"ticket","game_id":game,"qty":0}),
        json!({"kind":"donation","amount_cents":-500}),
        json!({"kind":"donation","amount_cents":0}),
        json!({"kind":"donation","amount_cents":99}),
        json!({"kind":"donation","amount_cents":100_000_000}),
    ] {
        let r = u
            .post("/api/v1/checkout", &json!({ "items": [item] }))
            .await;
        assert_eq!(r.status, 422, "{item} -> {}", r.body);
    }
    // A negative line can't be hidden inside an otherwise good cart either.
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({ "items": [
                {"kind":"product","product_id":hoodie,"qty":2},
                {"kind":"donation","amount_cents":-9000}
            ]}),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);

    assert_eq!(db.count("SELECT count(*) FROM orders").await, 0);
    assert_eq!(stock(&db, hoodie).await, 10);
    assert_eq!(tickets_left(&db, game).await, 100);

    // And the database refuses them on its own, too.
    let pools = db.pools().await;
    let direct = sqlx::query("SELECT * FROM lba_take_product($1, -1)")
        .bind(hoodie)
        .execute(&pools.write)
        .await;
    assert!(direct.is_err());
}

#[tokio::test]
async fn nobody_can_buy_for_someone_else() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, Some(10), true).await;

    // Not logged in: no buying at all.
    let r = srv
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
            key(),
        )
        .await;
    assert_eq!(r.status, 401);

    let mut stranger = buyer(&srv, "stranger@example.com").await;
    // No field can name another person or account.
    for body in [
        json!({"items":[{"kind":"product","product_id":hoodie,"qty":1,"for_email":"x@example.com"}]}),
        json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}],"account_id":Uuid::now_v7()}),
        json!({"items":[{"kind":"donation","amount_cents":500,"on_behalf_of":"Pat"}]}),
        json!({"items":[{"kind":"product","product_id":hoodie,"qty":1,"price_cents":1}]}),
    ] {
        let r = stranger.post("/api/v1/checkout", &body).await;
        assert_eq!(r.status, 422, "{body} -> {}", r.body);
    }

    // Someone else's sign-up fee looks exactly like one that doesn't exist.
    let theirs = fee_due(&db, "player@example.com", None).await;
    let r = stranger
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"registration_fee","registration_id":theirs}]}),
        )
        .await;
    assert_eq!(r.status, 404, "{}", r.body);
    let made_up = stranger
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"registration_fee","registration_id":Uuid::now_v7()}]}),
        )
        .await;
    assert_eq!(made_up.status, 404);
    assert_eq!(r.body["error"], made_up.body["error"]);
    assert!(
        stranger.get("/api/v1/me/fees").await.body["fees"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // The player can pay their own...
    let mut player = buyer(&srv, "player@example.com").await;
    assert_eq!(
        player.get("/api/v1/me/fees").await.body["fees"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let r = player
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"registration_fee","registration_id":theirs}]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    assert_eq!(r.body["total_cents"], 5000);

    // ...and nobody else can see, cancel or pay that order.
    assert_eq!(
        stranger
            .get(&format!("/api/v1/orders/{order}"))
            .await
            .status,
        404
    );
    assert_eq!(
        stranger
            .post(&format!("/api/v1/orders/{order}/cancel"), &json!({}))
            .await
            .status,
        404
    );
    assert_eq!(
        stranger
            .post(
                "/api/v1/dev/test-pay",
                &json!({"order_id": order, "outcome":"pay"})
            )
            .await
            .status,
        404
    );
    assert_eq!(order_status(&db, &order).await, "pending");

    // A guardian on record may pay their child's fee; nobody else.
    let child = fee_due(&db, "kid@example.com", Some("parent@example.com")).await;
    let mut parent = buyer(&srv, "parent@example.com").await;
    let r = parent
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"registration_fee","registration_id":child}]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let r = stranger
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"registration_fee","registration_id":child}]}),
        )
        .await;
    assert_eq!(r.status, 404);

    // Every order belongs to the account that made it.
    assert_eq!(
        db.count("SELECT count(*) FROM orders o JOIN accounts a ON a.id = o.account_id WHERE a.email = 'stranger@example.com'").await,
        0
    );
}

#[tokio::test]
async fn a_full_purchase_is_paid_exactly_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, Some(10), true).await;
    let game = ticket_game(&db, 100, 10, 1500, 7).await;
    let mut u = buyer(&srv, "fan@example.com").await;

    let r = u
        .post(
            "/api/v1/checkout",
            &json!({ "items": [
                {"kind":"product","product_id":hoodie,"qty":2},
                {"kind":"ticket","game_id":game,"qty":3},
                {"kind":"donation","amount_cents":2500}
            ]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    // 2 x $45 + 3 x $15 + $25, worked out by the server from its own prices.
    assert_eq!(r.body["total_cents"], 9000 + 4500 + 2500);
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    assert!(r.body["checkout_url"].as_str().unwrap().starts_with(ORIGIN));
    assert_eq!(stock(&db, hoodie).await, 8, "held while paying");
    assert_eq!(tickets_left(&db, game).await, 97);

    // The page saying "thank you" proves nothing; only Stripe's message does.
    assert_eq!(
        u.get(&format!("/api/v1/orders/{order}")).await.body["status"],
        "pending"
    );

    // Stripe sends the same message 10 times at once: paid exactly once (T3).
    let event = paid(&order, 16000, &evt());
    let srv = Arc::new(srv);
    let mut tasks = Vec::new();
    for _ in 0..10 {
        let srv = srv.clone();
        let event = event.clone();
        tasks.push(tokio::spawn(async move { stripe_says(&srv, &event).await }));
    }
    for t in tasks {
        assert_eq!(t.await.unwrap(), 200);
    }
    assert_eq!(order_status(&db, &order).await, "paid");
    assert_eq!(db.count("SELECT count(*) FROM payment_ledger").await, 1);
    assert_eq!(
        db.count("SELECT sum(amount_cents)::bigint FROM payment_ledger")
            .await,
        16000
    );
    assert_eq!(db.count("SELECT count(*) FROM stripe_events").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM holds WHERE status = 'converted'")
            .await,
        2
    );
    assert_eq!(stock(&db, hoodie).await, 8);

    srv.drain_jobs().await;
    let receipt = srv.token_mail("fan@example.com", "Total paid: $160.00");
    assert!(receipt.contains("2 x Team hoodie  $90.00"), "{receipt}");

    // A paid order is frozen: even the database owner can't change it.
    let change = sqlx::query("UPDATE orders SET total_cents = 1 WHERE id = $1::uuid")
        .bind(&order)
        .execute(&db.owner)
        .await;
    assert!(change.is_err());
    let change = sqlx::query("UPDATE order_lines SET unit_cents = 1")
        .execute(&db.owner)
        .await;
    assert!(change.is_err());
}

#[tokio::test]
async fn stripe_must_take_exactly_our_total() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, None, true).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
        )
        .await;
    let order = r.body["order_id"].as_str().unwrap().to_owned();

    // One cent short.
    assert_eq!(stripe_says(&srv, &paid(&order, 4499, &evt())).await, 200);
    assert_eq!(order_status(&db, &order).await, "needs_review");
    srv.drain_jobs().await;
    srv.token_mail("league@lba.test", "Order number:");
    // The money that really arrived is still on record.
    assert_eq!(
        db.count("SELECT sum(amount_cents)::bigint FROM payment_ledger")
            .await,
        4499
    );

    // Wrong currency.
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
        )
        .await;
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    let mut e = paid(&order, 4500, &evt());
    e["data"]["object"]["currency"] = json!("eur");
    assert_eq!(stripe_says(&srv, &e).await, 200);
    assert_eq!(order_status(&db, &order).await, "needs_review");
}

#[tokio::test]
async fn unsigned_or_forged_messages_are_refused() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, None, true).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
        )
        .await;
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    let body = paid(&order, 4500, &evt()).to_string();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();

    for sig in [
        String::new(),
        api::payments::sign(body.as_bytes(), "whsec_wrong", now),
        api::payments::sign(body.as_bytes(), WEBHOOK_SECRET, now - 600),
        api::payments::sign(b"{}", WEBHOOK_SECRET, now),
    ] {
        let r = srv
            .post_raw(
                "/api/v1/stripe/webhook",
                &body,
                &[("stripe-signature", &sig)],
            )
            .await;
        assert_eq!(r.status, 400, "{sig}");
    }
    assert_eq!(order_status(&db, &order).await, "pending");
    assert_eq!(db.count("SELECT count(*) FROM stripe_events").await, 0);
}

#[tokio::test]
async fn unpaid_orders_give_stock_back_exactly_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, Some(3), true).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":2}]}),
        )
        .await;
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    assert_eq!(stock(&db, hoodie).await, 1);

    // Stripe's "expired" message twice, the buyer cancelling, and the worker's
    // sweep: stock comes back once.
    assert_eq!(stripe_says(&srv, &expired(&order, &evt())).await, 200);
    assert_eq!(stripe_says(&srv, &expired(&order, &evt())).await, 200);
    assert_eq!(
        u.post(&format!("/api/v1/orders/{order}/cancel"), &json!({}))
            .await
            .status,
        200
    );
    srv.worker.sweep().await.unwrap();
    assert_eq!(order_status(&db, &order).await, "expired");
    assert_eq!(stock(&db, hoodie).await, 3);

    // A payment that arrives late still works if the stock is there...
    assert_eq!(stripe_says(&srv, &paid(&order, 9000, &evt())).await, 200);
    assert_eq!(order_status(&db, &order).await, "paid");
    assert_eq!(stock(&db, hoodie).await, 1);

    // ...and is refunded if someone else bought it in the meantime.
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
        )
        .await;
    let late = r.body["order_id"].as_str().unwrap().to_owned();
    sqlx::query(
        "UPDATE orders SET holds_expire_at = now() - interval '1 minute' WHERE id = $1::uuid",
    )
    .bind(&late)
    .execute(&db.owner)
    .await
    .unwrap();
    srv.worker.sweep().await.unwrap();
    assert_eq!(order_status(&db, &late).await, "expired");
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(stock(&db, hoodie).await, 0);
    assert_eq!(stripe_says(&srv, &paid(&late, 4500, &evt())).await, 200);
    assert_eq!(order_status(&db, &late).await, "needs_review");
    assert_eq!(stock(&db, hoodie).await, 0, "never below zero");
    assert_eq!(
        db.count("SELECT count(*) FROM jobs WHERE kind = 'refund_order'")
            .await,
        1
    );
}

#[tokio::test]
async fn a_fee_can_only_be_paid_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let reg = fee_due(&db, "player@example.com", None).await;
    let mut player = buyer(&srv, "player@example.com").await;
    let item = json!({"items":[{"kind":"registration_fee","registration_id":reg}]});

    let first = player.post("/api/v1/checkout", &item).await;
    assert_eq!(first.status, 201, "{}", first.body);
    let second = player.post("/api/v1/checkout", &item).await;
    assert_eq!(second.status, 409, "a second payment can't start");
    // Cancelling the first lets them start again.
    let order = first.body["order_id"].as_str().unwrap().to_owned();
    player
        .post(&format!("/api/v1/orders/{order}/cancel"), &json!({}))
        .await;
    let again = player.post("/api/v1/checkout", &item).await;
    assert_eq!(again.status, 201);
    let order = again.body["order_id"].as_str().unwrap().to_owned();

    let r = player
        .post(
            "/api/v1/dev/test-pay",
            &json!({"order_id": order, "outcome":"pay"}),
        )
        .await;
    assert_eq!(r.body["status"], "paid", "{}", r.body);
    let status: String = sqlx::query_scalar("SELECT status::text FROM registrations WHERE id = $1")
        .bind(reg)
        .fetch_one(&db.owner)
        .await
        .unwrap();
    assert_eq!(status, "confirmed");
    assert_eq!(
        player.post("/api/v1/checkout", &item).await.status,
        404,
        "nothing left to pay"
    );
}

#[tokio::test]
async fn things_not_for_sale_cant_be_bought() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hidden = product(&db, 4500, None, false).await;
    let free = product(&db, 0, None, true).await;
    let started = ticket_game(&db, 100, 4, 1500, -1).await;
    let game = ticket_game(&db, 100, 4, 1500, 7).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    for item in [
        json!({"kind":"product","product_id":hidden,"qty":1}),
        json!({"kind":"product","product_id":free,"qty":1}),
        json!({"kind":"product","product_id":Uuid::now_v7(),"qty":1}),
        json!({"kind":"ticket","game_id":started,"qty":1}),
        json!({"kind":"ticket","game_id":game,"qty":5}),
    ] {
        let r = u
            .post("/api/v1/checkout", &json!({ "items": [item] }))
            .await;
        assert_eq!(r.status, 422, "{item} -> {}", r.body);
    }
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"ticket","game_id":game,"qty":5}]}),
        )
        .await;
    assert!(
        r.body["error"]["fields"][0]["message"]
            .as_str()
            .unwrap()
            .contains("at most 4")
    );
    // The same thing twice in one cart.
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"ticket","game_id":game,"qty":1},{"kind":"ticket","game_id":game,"qty":1}]}),
        )
        .await;
    assert_eq!(r.status, 422);
    assert_eq!(db.count("SELECT count(*) FROM orders").await, 0);
    assert_eq!(tickets_left(&db, game).await, 100);

    // The public lists show only what's really for sale.
    let (shop, _) = srv.get("/api/v1/shop").await;
    assert_eq!(shop.body["products"].as_array().unwrap().len(), 0);
    let (tickets, _) = srv.get("/api/v1/tickets").await;
    assert_eq!(tickets.body["games"].as_array().unwrap().len(), 1);
}

/// 200 buyers at the same moment, on two servers, for 5 hoodies (design T3).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn two_hundred_buyers_for_five_hoodies() {
    let db = TestDb::new().await;
    let servers = Arc::new([server(&db, "server-a").await, server(&db, "server-b").await]);
    let hoodie = product(&db, 4500, Some(5), true).await;

    // 200 confirmed accounts (made directly, to keep the test about buying),
    // then everyone signs in.
    let hash = api::crypto::hash_password(PASSWORD).unwrap();
    for i in 0..200 {
        sqlx::query(
            "INSERT INTO accounts (id, email, password_hash, email_verified_at) VALUES ($1, $2, $3, now())",
        )
        .bind(Uuid::now_v7())
        .bind(format!("buyer{i}@example.com"))
        .bind(&hash)
        .execute(&db.owner)
        .await
        .unwrap();
    }
    let mut logins = Vec::new();
    for i in 0..200 {
        let servers = servers.clone();
        logins.push(tokio::spawn(async move {
            let s = &servers[i % 2];
            let (r, u) = s.login(&format!("buyer{i}@example.com"), PASSWORD).await;
            let u = u.unwrap_or_else(|| panic!("login failed: {}", r.body));
            (u.cookie.clone(), u.csrf.clone())
        }));
    }
    let mut sessions = Vec::new();
    for l in logins {
        sessions.push(l.await.unwrap());
    }

    let mut tasks = Vec::new();
    for (i, (cookie, csrf)) in sessions.into_iter().enumerate() {
        let servers = servers.clone();
        tasks.push(tokio::spawn(async move {
            let s = &servers[i % 2];
            let k = key().to_string();
            loop {
                let r = s
                    .client
                    .post(format!("{}/api/v1/checkout", s.base))
                    .header("origin", ORIGIN)
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("idempotency-key", &k)
                    .json(&json!({"items":[{"kind":"product","product_id":hoodie,"qty":1}]}))
                    .send()
                    .await
                    .unwrap();
                let status = r.status().as_u16();
                if status != 503 {
                    return status;
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        }));
    }
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(t.await.unwrap());
    }
    let bought = statuses.iter().filter(|s| **s == 201).count();
    let sold_out = statuses.iter().filter(|s| **s == 422).count();
    assert_eq!(bought, 5, "exactly five: {statuses:?}");
    assert_eq!(sold_out, 195);
    assert_eq!(stock(&db, hoodie).await, 0);
    assert_eq!(db.count("SELECT count(*) FROM orders").await, 5);
}

#[tokio::test]
async fn refunds_are_recorded_and_capped() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, None, true).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({"items":[{"kind":"product","product_id":hoodie,"qty":2}]}),
        )
        .await;
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    stripe_says(&srv, &paid(&order, 9000, &evt())).await;
    let pi = format!("pi_test_{}", order.replace('-', ""));
    let refund = |total: i64| {
        json!({
            "id": evt(),
            "type": "charge.refunded",
            "data": {"object": {"payment_intent": pi, "amount_refunded": total, "currency": "usd"}}
        })
    };
    assert_eq!(stripe_says(&srv, &refund(4500)).await, 200);
    assert_eq!(
        stripe_says(&srv, &refund(4500)).await,
        200,
        "same running total: nothing new"
    );
    assert_eq!(stripe_says(&srv, &refund(9000)).await, 200);
    let r = u.get(&format!("/api/v1/orders/{order}")).await;
    assert_eq!(r.body["refunded_cents"], 9000);
    assert_eq!(r.body["status"], "paid");
    // The ledger itself refuses refunds beyond what was paid.
    let over = sqlx::query(
        "INSERT INTO payment_ledger (id, order_id, kind, amount_cents, stripe_ref)
         VALUES ($1, $2::uuid, 'refund', 1, 'manual')",
    )
    .bind(Uuid::now_v7())
    .bind(&order)
    .execute(&db.owner)
    .await;
    assert!(over.is_err());
}

/// Unpaid orders hold stock, so one account only gets a few.
#[tokio::test]
async fn only_three_unfinished_orders_at_a_time() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let hoodie = product(&db, 4500, Some(10), true).await;
    let mut u = buyer(&srv, "fan@example.com").await;
    let cart = json!({ "items": [{"kind":"product","product_id":hoodie,"qty":1}] });
    for n in 1..=3 {
        let r = u.post("/api/v1/checkout", &cart).await;
        assert_eq!(r.status, 201, "order {n}: {}", r.body);
    }
    let r = u.post("/api/v1/checkout", &cart).await;
    assert_eq!(r.status, 409, "{}", r.body);
    assert_eq!(stock(&db, hoodie).await, 7);
}
