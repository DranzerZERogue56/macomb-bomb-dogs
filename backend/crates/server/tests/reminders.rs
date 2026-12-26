//! Day-before reminders, one-tap In / Out, notes and stop links (design §13r).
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

async fn game_in_hours(db: &TestDb, hours: i32) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 hour'), 'Macomb Sports Center')",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .bind(hours)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

async fn player(db: &TestDb, name: &str, email: &str, team: &str) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, $3, '+15865550123', '1990-05-01', now())",
    )
    .bind(person)
    .bind(email)
    .bind(name)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id) VALUES ($1, $2::uuid, $3::uuid, $4)",
    )
    .bind(Uuid::now_v7())
    .bind(team)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    person
}

fn reminders_to(srv: &TestServer, to: &str) -> usize {
    srv.mail
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.to == to && m.subject.starts_with("Game reminder"))
        .count()
}

#[tokio::test]
async fn one_reminder_per_game_with_working_links() {
    let db = TestDb::new().await;
    let srv = server(&db, "remind").await;
    let jordan = player(&db, "Jordan Rivers", "jordan@example.com", BOMB_DOGS).await;
    player(&db, "Sam Okafor", "sam@example.com", FALCONS).await;
    let soon = game_in_hours(&db, 20).await;
    let later = game_in_hours(&db, 72).await;
    // Sam turned reminders off.
    let sam_person: Uuid =
        sqlx::query_scalar("SELECT id FROM people WHERE email = 'sam@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO email_prefs (person_id, reminders, announcements) VALUES ($1, false, true)",
    )
    .bind(sam_person)
    .execute(&db.owner)
    .await
    .unwrap();

    // Two servers sweeping at once still send one reminder.
    let (a, b) = tokio::join!(srv.worker.sweep(), srv.worker.sweep());
    a.unwrap();
    b.unwrap();
    srv.worker.sweep().await.unwrap();
    srv.drain_jobs().await;
    assert_eq!(reminders_to(&srv, "jordan@example.com"), 1);
    assert_eq!(reminders_to(&srv, "sam@example.com"), 0, "turned off");
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM game_reminders WHERE game_id = '{later}'"
        ))
        .await,
        0
    );
    let body = srv.token_mail("jordan@example.com", "game coming up");
    assert!(
        body.contains("Macomb Bomb Dogs vs Midwest Falcons"),
        "{body}"
    );
    assert!(
        body.contains("maps/search/?api=1&query=Macomb%20Sports%20Center"),
        "{body}"
    );
    assert!(body.contains("You haven't said yet"), "{body}");

    // The In / Out link: looking changes nothing.
    let token = srv.token_for("jordan@example.com", "/answer#");
    let r = srv
        .post("/api/v1/answer", &json!({ "token": token }), key())
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["first_name"], "Jordan");
    assert!(r.body["status"].is_null());
    assert_eq!(
        db.count("SELECT count(*) FROM player_availability").await,
        0
    );
    // A plain GET (what email scanners do) changes nothing either.
    let (g, _) = srv
        .get(&format!("/api/v1/answer?token={token}&status=in"))
        .await;
    assert!(g.status == 404 || g.status == 405, "{}", g.status);
    assert_eq!(
        db.count("SELECT count(*) FROM player_availability").await,
        0
    );

    let r = srv
        .post(
            "/api/v1/answer",
            &json!({ "token": token, "status": "in", "note": "Running 10 minutes late" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["status"], "in");
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM player_availability WHERE game_id = '{soon}' AND person_id = '{jordan}' AND status = 'in' AND note = 'Running 10 minutes late'"
        ))
        .await,
        1
    );
    let r = srv
        .post(
            "/api/v1/answer",
            &json!({ "token": token, "status": "out", "note": "x\ny" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let long = "a".repeat(81);
    let r = srv
        .post(
            "/api/v1/answer",
            &json!({ "token": token, "status": "out", "note": long }),
            key(),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = srv
        .post(
            "/api/v1/answer",
            &json!({ "token": "x".repeat(43), "status": "out" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 404, "{}", r.body);

    // At tip-off the link stops working.
    sqlx::query("UPDATE answer_tokens SET expires_at = now() - interval '1 second'")
        .execute(&db.owner)
        .await
        .unwrap();
    let r = srv
        .post(
            "/api/v1/answer",
            &json!({ "token": token, "status": "out" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 404, "{}", r.body);

    // The stop link turns reminders off, and pressing it again is fine.
    let stop = srv.token_for("jordan@example.com", "/unsubscribe#");
    for _ in 0..2 {
        let r = srv
            .post("/api/v1/unsubscribe", &json!({ "token": stop }), key())
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
        assert_eq!(r.body["stopped"], "reminders");
    }
    assert_eq!(
        db.count(&format!("SELECT count(*) FROM email_prefs WHERE person_id = '{jordan}' AND NOT reminders AND announcements")).await,
        1
    );
    // So the next game's reminder skips them.
    sqlx::query("UPDATE games SET starts_at = now() + interval '5 hours' WHERE id = $1")
        .bind(later)
        .execute(&db.owner)
        .await
        .unwrap();
    srv.worker.sweep().await.unwrap();
    srv.drain_jobs().await;
    assert_eq!(reminders_to(&srv, "jordan@example.com"), 1);
}

#[tokio::test]
async fn players_set_their_own_emails_and_notes() {
    let db = TestDb::new().await;
    let srv = server(&db, "prefs").await;
    player(&db, "Jordan Rivers", "jordan@example.com", BOMB_DOGS).await;
    let g = game_in_hours(&db, 48).await;
    srv.verified_account("jordan@example.com").await;
    let mut jordan = srv.login("jordan@example.com", PASSWORD).await.1.unwrap();

    let r = jordan.get("/api/v1/me/email-prefs").await;
    assert_eq!(r.body, json!({ "reminders": true, "announcements": true }));
    let r = jordan
        .put(
            "/api/v1/me/email-prefs",
            &json!({ "reminders": false, "announcements": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = jordan.get("/api/v1/me/email-prefs").await;
    assert_eq!(r.body["reminders"], false);

    let path = format!("/api/v1/games/{g}/availability");
    let r = jordan
        .put(&path, &json!({ "status": "out", "note": "Work trip" }))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["note"], "Work trip");
    let r = jordan
        .put(&path, &json!({ "status": "in", "note": "" }))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert!(r.body["note"].is_null(), "an empty note clears it");
    let r = jordan
        .put(&path, &json!({ "status": "in", "note": "a".repeat(81) }))
        .await;
    assert_eq!(r.status, 422, "{}", r.body);

    // Someone who isn't a player has no email settings to change.
    srv.verified_account("fan@example.com").await;
    let mut fan = srv.login("fan@example.com", PASSWORD).await.1.unwrap();
    assert_eq!(fan.get("/api/v1/me/email-prefs").await.status, 404);
}
