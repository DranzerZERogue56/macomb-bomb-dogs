//! League schedule tools, end to end (design §13e): only the league changes
//! the schedule, teams ask; cancelled games refund tickets once; only the
//! league fixes points after a game, with a reason; the season builder.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use uuid::Uuid;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";

/// Bomb Dogs (home) vs Falcons in `days` days, with tickets on sale at $15.
async fn game(db: &TestDb, days: i32) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 day'), 'Macomb Sports Center')",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .bind(days)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ticket_inventory (game_id, capacity, available, max_per_order, price_cents)
         VALUES ($1, 100, 100, 10, 1500)",
    )
    .bind(id)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

/// A player on a team: (roster entry, email).
async fn player_on(
    db: &TestDb,
    team: &str,
    name: &str,
    email: &str,
    number: i16,
    dob: &str,
) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, $3, '+15865550123', $4::date, now())",
    )
    .bind(person)
    .bind(email)
    .bind(name)
    .bind(dob)
    .execute(&db.owner)
    .await
    .unwrap();
    let entry = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number)
         VALUES ($1, $2::uuid, $3::uuid, $4, $5)",
    )
    .bind(entry)
    .bind(team)
    .bind(PROGRAM)
    .bind(person)
    .bind(number)
    .execute(&db.owner)
    .await
    .unwrap();
    entry
}

/// Casey is 15 and plays for the Bomb Dogs; their parent is on record.
async fn minor_with_guardian(db: &TestDb) {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, 'casey@example.com', 'Casey Lane', '+15865550123', '2011-01-01', now())",
    )
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number)
         VALUES ($1, $2::uuid, $3::uuid, $4, 11)",
    )
    .bind(Uuid::now_v7())
    .bind(BOMB_DOGS)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    let reg = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO registrations (id, program_id, person_id, status, email, full_name, phone, date_of_birth,
                                    is_minor, emergency_name, emergency_phone, fee_cents)
         VALUES ($1, $2::uuid, $3, 'confirmed', 'casey@example.com', 'Casey Lane', '+15865550123', '2011-01-01',
                 true, 'Pat Lane', '+15865550123', 0)",
    )
    .bind(reg)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO registration_guardians (registration_id, full_name, email, phone, relationship, consented_at)
         VALUES ($1, 'Pat Lane', 'pat@example.com', '+15865550123', 'parent', now())",
    )
    .bind(reg)
    .execute(&db.owner)
    .await
    .unwrap();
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

/// Buys `qty` tickets plus a $25 donation, and pays. Returns the order ID.
async fn buy_tickets(srv: &TestServer, u: &mut User<'_>, game: Uuid, qty: i64) -> String {
    let r = u
        .post(
            "/api/v1/checkout",
            &json!({ "items": [
                {"kind":"ticket","game_id":game,"qty":qty},
                {"kind":"donation","amount_cents":2500}
            ]}),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let order = r.body["order_id"].as_str().unwrap().to_owned();
    let total = r.body["total_cents"].as_i64().unwrap();
    let event = json!({
        "id": format!("evt_{}", Uuid::now_v7().simple()),
        "type": "checkout.session.completed",
        "data": { "object": {
            "id": format!("cs_test_fake_{}", order.replace('-', "")),
            "client_reference_id": order,
            "amount_total": total,
            "currency": "usd",
            "payment_status": "paid",
            "payment_intent": format!("pi_test_{}", order.replace('-', "")),
        }}
    });
    assert_eq!(stripe_says(srv, &event).await, 200);
    order
}

async fn starts_at(db: &TestDb, game: Uuid) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT to_char(starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM games WHERE id = $1",
    )
    .bind(game)
    .fetch_one(&db.owner)
    .await
    .unwrap()
}

async fn status(db: &TestDb, game: Uuid) -> String {
    sqlx::query_scalar("SELECT status::text FROM games WHERE id = $1")
        .bind(game)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

fn mails_to(srv: &TestServer, to: &str, marker: &str) -> usize {
    srv.mail
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.to == to && (m.subject.contains(marker) || m.body.contains(marker)))
        .count()
}

#[tokio::test]
async fn teams_ask_and_the_league_decides() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let g = game(&db, 5).await;
    player_on(
        &db,
        BOMB_DOGS,
        "Jordan Rivers",
        "jordan@example.com",
        23,
        "1990-05-01",
    )
    .await;
    player_on(
        &db,
        FALCONS,
        "Sam Okafor",
        "sam@example.com",
        7,
        "1992-02-02",
    )
    .await;
    minor_with_guardian(&db).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut gary = admin_user(&srv, &db, "gary@example.com", Some("gary-bulldogs")).await;
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    sqlx::query("UPDATE games SET starts_at = date_trunc('minute', starts_at) WHERE id = $1")
        .bind(g)
        .execute(&db.owner)
        .await
        .unwrap();
    let when = starts_at(&db, g).await;

    // Team admins can't add or change games any more, not even their own.
    let add = json!({ "program_id": PROGRAM, "home_team_id": BOMB_DOGS, "away_team_id": FALCONS,
                      "starts_at": "2027-03-01T19:00:00-05:00", "venue": "Gym" });
    assert_eq!(coach.post("/api/v1/admin/games", &add).await.status, 403);
    let edit = json!({ "away_team_id": FALCONS, "starts_at": "2027-03-01T19:00:00-05:00",
                       "venue": "Gym", "status": "scheduled", "home_score": null, "away_score": null });
    assert_eq!(
        coach
            .put(&format!("/api/v1/admin/games/{g}"), &edit)
            .await
            .status,
        403
    );
    // ...and the database refuses it too, even if the server had a bug.
    let app = sqlx::PgPool::connect(&db.app_url).await.unwrap();
    let mut tx = app.begin().await.unwrap();
    sqlx::query("SELECT set_config('lba.mfa', 'true', true), set_config('lba.role', 'team_admin', true), set_config('lba.team_ids', $1, true)")
        .bind(BOMB_DOGS)
        .execute(&mut *tx)
        .await
        .unwrap();
    let n = sqlx::query("UPDATE games SET venue = 'Elsewhere' WHERE id = $1")
        .bind(g)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(
        n, 0,
        "row security hides the game from team admins for changes"
    );
    drop(tx);

    // The coach asks to move it. A reason is required.
    let ask = format!("/api/v1/admin/games/{g}/requests");
    // A "move" to the time and place it already has is refused.
    let r = coach
        .post(&ask, &json!({ "team_id": BOMB_DOGS, "kind": "move", "new_starts_at": when, "note": "Same time please." }))
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = coach
        .post(&ask, &json!({ "team_id": BOMB_DOGS, "kind": "move", "new_starts_at": "2027-03-02T19:00:00-05:00",
                              "new_venue": "Western Hall", "note": "" }))
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = coach
        .post(&ask, &json!({ "team_id": BOMB_DOGS, "kind": "move", "new_starts_at": "2027-03-02T19:00:00-05:00",
                              "new_venue": "Western Hall", "note": "Our gym is booked that night." }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let req = r.body["id"].as_str().unwrap().to_owned();
    // One waiting request per team per game.
    let r = coach
        .post(
            &ask,
            &json!({ "team_id": BOMB_DOGS, "kind": "cancel", "note": "Never mind, cancel it." }),
        )
        .await;
    assert_eq!(r.status, 409, "{}", r.body);
    // Gary's admin can't ask about a game Gary isn't in, or pretend to be the Bomb Dogs.
    for team in ["01940000-0000-7000-8000-000000000003", BOMB_DOGS] {
        let r = gary
            .post(
                &ask,
                &json!({ "team_id": team, "kind": "postpone", "note": "Please move it." }),
            )
            .await;
        assert_eq!(r.status, 404, "{}", r.body);
    }

    // Each side sees only its own requests; the coach can't answer.
    assert_eq!(
        coach.get("/api/v1/admin/schedule/requests").await.body["requests"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        gary.get("/api/v1/admin/schedule/requests").await.body["requests"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let answer = format!("/api/v1/admin/schedule/requests/{req}");
    assert_eq!(
        coach
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        403
    );
    assert_eq!(starts_at(&db, g).await, when, "nothing moved yet");

    // The league approves: the game moves and everyone involved hears about it.
    let r = league
        .post(&answer, &json!({ "approve": true, "answer": "Done." }))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(starts_at(&db, g).await, "2027-03-03T00:00:00Z");
    assert_eq!(
        league
            .post(&answer, &json!({ "approve": false }))
            .await
            .status,
        409,
        "answered once"
    );
    srv.drain_jobs().await;
    for to in [
        "jordan@example.com",
        "sam@example.com",
        "casey@example.com",
        "pat@example.com",
    ] {
        assert_eq!(mails_to(&srv, to, "Game moved"), 1, "{to}");
    }
    assert!(
        srv.token_mail("pat@example.com", "Western Hall")
            .contains("New time")
    );
    let r = coach.get("/api/v1/admin/schedule/requests").await;
    assert_eq!(r.body["requests"][0]["status"], "approved");
    assert_eq!(r.body["requests"][0]["answer"], "Done.");

    // A league admin postpones a whole night in one go.
    let r = league
        .post(
            "/api/v1/admin/schedule/postpone",
            &json!({ "from": "2027-03-02T05:00:00Z", "to": "2027-03-03T05:00:00Z" }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["postponed"], 1);
    assert_eq!(status(&db, g).await, "postponed");
    srv.drain_jobs().await;
    assert_eq!(mails_to(&srv, "jordan@example.com", "Game postponed"), 1);
    // A night longer than two days is refused.
    let r = league
        .post(
            "/api/v1/admin/schedule/postpone",
            &json!({ "from": "2027-03-01T05:00:00Z", "to": "2027-03-09T05:00:00Z" }),
        )
        .await;
    assert_eq!(r.status, 422);
}

#[tokio::test]
async fn cancelled_games_refund_their_tickets_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let g = game(&db, 5).await;
    let kept = game(&db, 9).await;
    let mut fan = {
        srv.verified_account("fan@example.com").await;
        srv.login("fan@example.com", PASSWORD).await.1.unwrap()
    };
    // Three $15 tickets and a $25 donation: only the $45 of tickets comes back.
    let order = buy_tickets(&srv, &mut fan, g, 3).await;
    let other = buy_tickets(&srv, &mut fan, kept, 2).await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let when = starts_at(&db, g).await;
    let cancel = json!({ "away_team_id": FALCONS, "starts_at": when, "venue": "Macomb Sports Center",
                         "status": "cancelled", "home_score": null, "away_score": null });
    let r = league
        .put(&format!("/api/v1/admin/games/{g}"), &cancel)
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    srv.drain_jobs().await;
    let refunded = |o: &str| {
        let o = o.to_owned();
        let db = &db;
        async move {
            db.count(&format!(
                "SELECT coalesce(sum(amount_cents), 0)::bigint FROM payment_ledger WHERE order_id = '{o}' AND kind = 'refund'"
            ))
            .await
        }
    };
    assert_eq!(refunded(&order).await, 4500);
    assert_eq!(refunded(&other).await, 0, "other games' tickets stay");
    assert!(
        srv.token_mail("fan@example.com", "refunded")
            .contains("has been cancelled")
    );

    // The refund job running again (a retry) refunds nothing more.
    sqlx::query("INSERT INTO jobs (id, kind, payload) VALUES ($1, 'refund_game_tickets', $2)")
        .bind(Uuid::now_v7())
        .bind(json!({ "game_id": g }))
        .execute(&db.owner)
        .await
        .unwrap();
    srv.drain_jobs().await;
    assert_eq!(refunded(&order).await, 4500);
    assert_eq!(db.count("SELECT count(*) FROM game_refunds").await, 1);

    // A cancelled game stays cancelled, and can't sell tickets.
    let back = json!({ "away_team_id": FALCONS, "starts_at": when, "venue": "Macomb Sports Center",
                       "status": "scheduled", "home_score": null, "away_score": null });
    assert_eq!(
        league
            .put(&format!("/api/v1/admin/games/{g}"), &back)
            .await
            .status,
        409
    );
    let r = fan
        .post(
            "/api/v1/checkout",
            &json!({ "items": [{"kind":"ticket","game_id":g,"qty":1}] }),
        )
        .await;
    assert_ne!(r.status, 201);

    // Moving the other game keeps its tickets and says so.
    let moved = json!({ "away_team_id": FALCONS, "starts_at": "2027-04-01T23:00:00Z", "venue": "Western Hall",
                        "status": "scheduled", "home_score": null, "away_score": null });
    assert_eq!(
        league
            .put(&format!("/api/v1/admin/games/{kept}"), &moved)
            .await
            .status,
        200
    );
    srv.drain_jobs().await;
    assert!(
        srv.token_mail("fan@example.com", "still good")
            .contains("has moved")
    );
    assert_eq!(refunded(&other).await, 0);
}

#[tokio::test]
async fn only_the_league_fixes_points_and_always_with_a_reason() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let g = game(&db, 0).await; // starting now
    let jordan = player_on(
        &db,
        BOMB_DOGS,
        "Jordan Rivers",
        "jordan@example.com",
        23,
        "1990-05-01",
    )
    .await;
    let riley = player_on(
        &db,
        BOMB_DOGS,
        "Riley Stone",
        "riley@example.com",
        4,
        "1991-05-01",
    )
    .await;
    let sam = player_on(
        &db,
        FALCONS,
        "Sam Okafor",
        "sam@example.com",
        7,
        "1992-02-02",
    )
    .await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let clock = format!("/api/v1/games/{g}/clock");
    let add = format!("/api/v1/games/{g}/baskets");
    assert_eq!(
        coach
            .post(&clock, &json!({ "action": "start" }))
            .await
            .status,
        200
    );
    let r = coach
        .post(
            &add,
            &json!({ "side": "home", "roster_id": jordan, "points": 2 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(
        coach
            .post(
                &add,
                &json!({ "side": "away", "roster_id": sam, "points": 3 })
            )
            .await
            .status,
        201
    );
    assert_eq!(
        coach.post(&clock, &json!({ "action": "end" })).await.status,
        200
    );

    let hist = format!("/api/v1/admin/games/{g}/history");
    let fix = format!("/api/v1/admin/games/{g}/corrections");
    let r = coach.get(&hist).await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["can_fix"], false);
    let basket = r.body["baskets"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(r.body["baskets"][0]["player"], "Jordan Rivers");

    // The coach can't fix a finished game; the league can't without a reason.
    let to_riley = json!({ "basket_id": basket, "remove": false, "team_id": BOMB_DOGS, "roster_id": riley,
                           "points": 2, "period": 1, "reason": "Riley scored it, not Jordan." });
    assert_eq!(coach.post(&fix, &to_riley).await.status, 403);
    let mut no_reason = to_riley.clone();
    no_reason["reason"] = json!("  ");
    assert_eq!(league.post(&fix, &no_reason).await.status, 422);
    // Quarters that weren't played, and players from the other team, are refused.
    let mut q9 = to_riley.clone();
    q9["period"] = json!(5);
    assert_eq!(league.post(&fix, &q9).await.status, 422);
    let mut wrong_team = to_riley.clone();
    wrong_team["roster_id"] = json!(sam);
    assert_eq!(league.post(&fix, &wrong_team).await.status, 422);

    // Move the basket to Riley: the score stays 2-3.
    let r = league.post(&fix, &to_riley).await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(
        (r.body["home_score"].as_i64(), r.body["away_score"].as_i64()),
        (Some(2), Some(3))
    );
    // Fixing the same basket again finds it already changed.
    let r = league.post(&fix, &to_riley).await;
    assert_eq!(r.status, 409, "{}", r.body);

    // Sam's three was really a two; then a missed free throw for Jordan.
    let r = league.get(&hist).await;
    let sams = r.body["baskets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["points"] == 3)
        .unwrap()["id"]
        .clone();
    let r = league
        .post(
            &fix,
            &json!({ "basket_id": sams, "remove": false, "team_id": FALCONS, "roster_id": sam,
                              "points": 2, "period": 1, "reason": "Foot was on the line." }),
        )
        .await;
    assert_eq!(
        (r.body["home_score"].as_i64(), r.body["away_score"].as_i64()),
        (Some(2), Some(2))
    );
    let r = league
        .post(
            &fix,
            &json!({ "basket_id": null, "remove": false, "team_id": BOMB_DOGS, "roster_id": jordan,
                              "points": 1, "period": 1, "reason": "Scorer missed a free throw." }),
        )
        .await;
    assert_eq!(
        (r.body["home_score"].as_i64(), r.body["away_score"].as_i64()),
        (Some(3), Some(2))
    );

    // The full history keeps every basket, who undid it, and why.
    let r = league.get(&hist).await;
    assert_eq!(r.body["baskets"].as_array().unwrap().len(), 5);
    let voided = r.body["baskets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| !b["voided_at"].is_null())
        .count();
    assert_eq!(voided, 2);
    let reasons: Vec<&str> = r.body["corrections"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["reason"].as_str().unwrap())
        .collect();
    assert_eq!(
        reasons,
        [
            "Riley scored it, not Jordan.",
            "Foot was on the line.",
            "Scorer missed a free throw."
        ]
    );
    let (pub_game, _) = srv.get(&format!("/api/v1/games/{g}")).await;
    assert_eq!(pub_game.body["game"]["home"]["score"], 3);

    // The database refuses a team admin's points on a finished game, even
    // when the "fixing" switch is set by hand.
    let coach_id: Uuid =
        sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'coach@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let app = sqlx::PgPool::connect(&db.app_url).await.unwrap();
    let mut tx = app.begin().await.unwrap();
    sqlx::query("SELECT set_config('lba.correcting', 'true', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = sqlx::query(
        "INSERT INTO score_events (id, game_id, team_id, points, period, created_by) VALUES ($1, $2, $3::uuid, 3, 1, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(g)
    .bind(BOMB_DOGS)
    .bind(coach_id)
    .execute(&mut *tx)
    .await;
    assert!(err.is_err(), "team admins can't add points after the game");
    drop(tx);
    // And corrections can never be edited or deleted.
    for sql in [
        "UPDATE score_corrections SET reason = 'nothing'",
        "DELETE FROM score_corrections",
    ] {
        assert!(sqlx::query(sql).execute(&db.owner).await.is_err(), "{sql}");
    }
}

#[tokio::test]
async fn the_season_builder_pairs_everyone_and_flags_clashes() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    db.forget_used_codes().await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let teams: Vec<String> = sqlx::query_scalar("SELECT id::text FROM teams ORDER BY slug LIMIT 4")
        .fetch_all(&db.owner)
        .await
        .unwrap();
    assert_eq!(teams.len(), 4, "seed has at least four teams");
    // An existing game in Gym A on the first night, to clash with.
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, '2027-01-06T00:30:00Z', 'gym a')",
    )
    .bind(Uuid::now_v7())
    .bind(PROGRAM)
    .bind(&teams[0])
    .execute(&db.owner)
    .await
    .unwrap();
    // Three Tuesdays, two games a night at 7 and 8:30 PM.
    let nights: Vec<Value> = ["05", "12", "19"]
        .iter()
        .map(|d| {
            json!([
                { "starts_at": format!("2027-01-{d}T19:00:00-05:00"), "venue": "Gym A" },
                { "starts_at": format!("2027-01-{d}T20:30:00-05:00"), "venue": "Gym A" },
            ])
        })
        .collect();
    let body = json!({ "program_id": PROGRAM, "team_ids": teams, "nights": nights });
    assert_eq!(
        coach
            .post("/api/v1/admin/schedule/preview", &body)
            .await
            .status,
        403
    );
    let r = league.post("/api/v1/admin/schedule/preview", &body).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let games = r.body["games"].as_array().unwrap().clone();
    assert_eq!(
        games.len(),
        6,
        "4 teams, 3 nights: everyone plays everyone once"
    );
    let pairs: HashSet<(String, String)> = games
        .iter()
        .map(|g| {
            let (a, b) = (
                g["home_team_id"].as_str().unwrap().to_owned(),
                g["away_team_id"].as_str().unwrap().to_owned(),
            );
            if a < b { (a, b) } else { (b, a) }
        })
        .collect();
    assert_eq!(pairs.len(), 6);
    // The 7 PM game on night 1 shares Gym A with the existing 7:30 PM game.
    let clashes = r.body["clashes"].as_array().unwrap();
    assert!(
        clashes.iter().any(|c| c["kind"] == "gym_busy"),
        "{clashes:?}"
    );

    // Too few game times for a night is an error, not a dropped game.
    let thin = json!({ "program_id": PROGRAM, "team_ids": teams,
                       "nights": [[{ "starts_at": "2027-01-05T19:00:00-05:00", "venue": "Gym A" }]] });
    let r = league.post("/api/v1/admin/schedule/preview", &thin).await;
    assert_eq!(r.status, 422);
    assert!(
        r.body.to_string().contains("needs 2 game times but has 1"),
        "{}",
        r.body
    );

    // Save the schedule: all six or none.
    let new_games: Vec<Value> = games
        .iter()
        .map(|g| {
            json!({ "home_team_id": g["home_team_id"], "away_team_id": g["away_team_id"],
                         "starts_at": g["starts_at"], "venue": g["venue"] })
        })
        .collect();
    let save = json!({ "program_id": PROGRAM, "games": new_games });
    assert_eq!(
        coach
            .post("/api/v1/admin/schedule/games", &save)
            .await
            .status,
        403
    );
    let r = league.post("/api/v1/admin/schedule/games", &save).await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["created"], 6);
    let mut bad = save.clone();
    bad["games"][5]["away_team_id"] = bad["games"][5]["home_team_id"].clone();
    assert_eq!(
        league
            .post("/api/v1/admin/schedule/games", &bad)
            .await
            .status,
        422
    );
    assert_eq!(db.count("SELECT count(*) FROM games WHERE starts_at >= '2027-01-01' AND starts_at < '2027-02-01'").await, 7);

    // Checking the same games again now finds each one already on the schedule.
    let r = league
        .post(
            "/api/v1/admin/schedule/check",
            &json!({ "games": save["games"] }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let found = r.body["clashes"].as_array().unwrap();
    assert!(
        found
            .iter()
            .any(|c| c["second"]["game"].is_string() || c["first"]["game"].is_string())
    );
    assert_eq!(
        coach
            .post(
                "/api/v1/admin/schedule/check",
                &json!({ "games": save["games"] })
            )
            .await
            .status,
        403
    );

    // The calendar shows the month with its clash; the coach sees only their games.
    let month = "/api/v1/admin/calendar?from=2027-01-01T05:00:00Z&to=2027-02-01T05:00:00Z";
    let r = league.get(month).await;
    assert_eq!(r.body["games"].as_array().unwrap().len(), 7);
    assert!(!r.body["clashes"].as_array().unwrap().is_empty());
    let r = coach.get(month).await;
    let mine = r.body["games"].as_array().unwrap();
    assert!(
        mine.iter()
            .all(|g| g["home_team_id"] == BOMB_DOGS || g["away_team_id"] == BOMB_DOGS)
    );
    assert!(
        league
            .get("/api/v1/admin/calendar?from=2027-01-01T05:00:00Z&to=2027-06-01T05:00:00Z")
            .await
            .status
            == 422
    );
}
