//! "Your next game" and "I'm here" check-in (design §13t).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::json;
use uuid::Uuid;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";
const GARY: &str = "01940000-0000-7000-8000-000000000003";

/// A game starting `minutes` from now (negative: already due).
async fn game(db: &TestDb, minutes: i32, status: &str) -> Uuid {
    let id = Uuid::now_v7();
    let period: Option<i16> = if status == "live" || status == "final" {
        Some(2)
    } else {
        None
    };
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, period)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 minute'), 'Macomb Sports Center', $6::game_status, $7)",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .bind(minutes)
    .bind(status)
    .bind(period)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

async fn player(db: &TestDb, srv: &TestServer, email: &str, team: &str) -> Uuid {
    srv.verified_account(email).await;
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, 'Jordan Rivers', '+15865550123', '1990-05-01', now())",
    )
    .bind(person)
    .bind(email)
    .execute(&db.owner)
    .await
    .unwrap();
    let roster = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id) VALUES ($1, $2::uuid, $3::uuid, $4)",
    )
    .bind(roster)
    .bind(team)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    roster
}

#[tokio::test]
async fn next_game_prefers_live_and_check_in_follows_the_window() {
    let db = TestDb::new().await;
    let srv = server(&db, "checkin").await;

    // Guests aren't told anything.
    let (r, _) = srv.get("/api/v1/me/next-game").await;
    assert_eq!(r.status, 401, "{}", r.body);

    let roster = player(&db, &srv, "jordan@example.com", BOMB_DOGS).await;
    let mut jordan = srv.login("jordan@example.com", PASSWORD).await.1.unwrap();
    let r = jordan.get("/api/v1/me/next-game").await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Window edges.
    let too_early = game(&db, 61, "scheduled").await;
    let r = jordan.get("/api/v1/me/next-game").await;
    assert_eq!(r.body["game"]["id"], too_early.to_string());
    assert_eq!(r.body["game"]["can_check_in"], false);
    assert_eq!(r.body["game"]["can_answer"], true);
    assert_eq!(r.body["game"]["my_slug"], "macomb-bomb-dogs");
    let r = jordan
        .post(&format!("/api/v1/games/{too_early}/checkin"), &json!({}))
        .await;
    assert_eq!(r.status, 409, "{}", r.body);

    let soon = game(&db, 59, "scheduled").await;
    let r = jordan.get("/api/v1/me/next-game").await;
    assert_eq!(r.body["game"]["id"], soon.to_string(), "the earlier game");
    assert_eq!(r.body["game"]["can_check_in"], true);

    let overdue = game(&db, -179, "scheduled").await;
    let r = jordan
        .post(&format!("/api/v1/games/{overdue}/checkin"), &json!({}))
        .await;
    assert_eq!(r.status, 200, "still open just under 3 hours: {}", r.body);
    let stale = game(&db, -181, "scheduled").await;
    let r = jordan
        .post(&format!("/api/v1/games/{stale}/checkin"), &json!({}))
        .await;
    assert_eq!(r.status, 409, "closed after 3 hours: {}", r.body);
    let done = game(&db, -30, "final").await;
    let r = jordan
        .post(&format!("/api/v1/games/{done}/checkin"), &json!({}))
        .await;
    assert_eq!(r.status, 409, "closed once final: {}", r.body);

    // A live game comes first, even though another starts sooner on paper.
    let live = game(&db, -200, "live").await;
    let r = jordan.get("/api/v1/me/next-game").await;
    let g = &r.body["game"];
    assert_eq!(g["id"], live.to_string(), "{}", r.body);
    assert_eq!(g["status"], "live");
    assert!(g["period_label"].is_string(), "{g}");
    assert_eq!(g["can_check_in"], true);
    assert_eq!(g["can_answer"], false, "too late to answer");

    // Tapping twice keeps one check-in.
    for _ in 0..2 {
        let r = jordan
            .post(&format!("/api/v1/games/{live}/checkin"), &json!({}))
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
    }
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM game_checkins WHERE game_id = '{live}'"
        ))
        .await,
        1
    );
    let r = jordan.get("/api/v1/me/next-game").await;
    assert_eq!(r.body["game"]["checked_in"], true);
    assert_eq!(r.body["game"]["can_check_in"], false);

    // The scorebook marks who has arrived.
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    let r = boss.get(&format!("/api/v1/games/{live}/scorebook")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["arrived"], json!([roster.to_string()]));

    // Someone on neither team: the game might as well not exist.
    player(&db, &srv, "gary@example.com", GARY).await;
    let mut gary = srv.login("gary@example.com", PASSWORD).await.1.unwrap();
    let r = gary
        .post(&format!("/api/v1/games/{live}/checkin"), &json!({}))
        .await;
    assert_eq!(r.status, 404, "{}", r.body);
    let r = gary.get("/api/v1/me/next-game").await;
    assert!(r.body["game"].is_null(), "{}", r.body);
}

#[tokio::test]
async fn the_database_keeps_check_ins_honest() {
    let db = TestDb::new().await;
    let srv = server(&db, "checkin-db").await;
    player(&db, &srv, "jordan@example.com", BOMB_DOGS).await;
    let person: Uuid =
        sqlx::query_scalar("SELECT id FROM people WHERE email = 'jordan@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let pools = db.pools().await;
    let later = game(&db, 300, "scheduled").await;
    let now = game(&db, 10, "scheduled").await;
    let insert = |g: Uuid| {
        sqlx::query("INSERT INTO game_checkins (game_id, person_id) VALUES ($1, $2)")
            .bind(g)
            .bind(person)
    };
    assert!(
        insert(later).execute(&pools.write).await.is_err(),
        "window closed"
    );
    insert(now).execute(&pools.write).await.unwrap();
    let r = sqlx::query("DELETE FROM game_checkins WHERE game_id = $1")
        .bind(now)
        .execute(&pools.write)
        .await;
    assert!(r.is_err(), "app can't remove");
    let r = sqlx::query(
        "UPDATE game_checkins SET checked_in_at = now() - interval '1 day' WHERE game_id = $1",
    )
    .bind(now)
    .execute(&db.owner)
    .await;
    assert!(r.is_err(), "nobody can change");
}
