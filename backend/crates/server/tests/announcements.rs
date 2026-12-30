//! League and team announcements (design §13s).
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

async fn player(db: &TestDb, name: &str, email: &str, team: &str, news: Option<bool>) {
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
    if let Some(on) = news {
        sqlx::query(
            "INSERT INTO email_prefs (person_id, reminders, announcements) VALUES ($1, true, $2)",
        )
        .bind(person)
        .bind(on)
        .execute(&db.owner)
        .await
        .unwrap();
    }
}

fn news_to(srv: &TestServer, to: &str) -> Vec<String> {
    srv.mail
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.to == to && !m.subject.starts_with("Game reminder"))
        .map(|m| format!("{}\n{}", m.subject, m.body))
        .collect()
}

#[tokio::test]
async fn coaches_post_only_to_their_team_and_league_posts_reach_everyone() {
    let db = TestDb::new().await;
    let srv = server(&db, "news").await;
    player(&db, "Jordan Rivers", "jordan@example.com", BOMB_DOGS, None).await;
    player(&db, "Sam Okafor", "sam@example.com", FALCONS, None).await;
    player(
        &db,
        "Quiet Quinn",
        "quinn@example.com",
        BOMB_DOGS,
        Some(false),
    )
    .await;
    let mut coach = admin_user(&srv, &db, "coach@lba.test", Some("macomb-bomb-dogs")).await;

    // A coach can't post league-wide or to another team; nothing is saved.
    let r = coach
        .post(
            "/api/v1/admin/announcements",
            &json!({ "team_id": null, "title": "Hi all", "body": "x", "email": true }),
        )
        .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = coach
        .post(
            "/api/v1/admin/announcements",
            &json!({ "team_id": FALCONS, "title": "Hi Falcons", "body": "x", "email": true }),
        )
        .await;
    assert_eq!(r.status, 404, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM announcements").await, 0);

    // Bad input is turned away field by field.
    let r = coach
        .post(
            "/api/v1/admin/announcements",
            &json!({ "team_id": BOMB_DOGS, "title": "", "body": "", "email": false }),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);

    // Their own team works; the email goes to opted-in teammates only.
    let r = coach
        .post(
            "/api/v1/admin/announcements",
            &json!({ "team_id": BOMB_DOGS, "title": "Practice moved", "body": "Thursday at 7 instead.", "email": true }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let team_post = r.body["id"].as_str().unwrap().to_owned();
    srv.drain_jobs().await;
    let jordan = news_to(&srv, "jordan@example.com");
    assert_eq!(jordan.len(), 1);
    assert!(
        jordan[0].contains("Macomb Bomb Dogs: Practice moved"),
        "{}",
        jordan[0]
    );
    assert!(
        jordan[0].contains("Thursday at 7 instead."),
        "{}",
        jordan[0]
    );
    assert!(jordan[0].contains("/unsubscribe#"), "{}", jordan[0]);
    assert!(news_to(&srv, "sam@example.com").is_empty(), "other team");
    assert!(news_to(&srv, "quinn@example.com").is_empty(), "turned off");

    // The stop link turns news off for Jordan.
    let token = srv.token_for("jordan@example.com", "/unsubscribe#");
    let r = srv
        .post("/api/v1/unsubscribe", &json!({ "token": token }), key())
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // The league posts to everyone; Jordan has stopped news now.
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    let r = boss
        .post(
            "/api/v1/admin/announcements",
            &json!({ "team_id": null, "title": "Finals night", "body": "All teams, Saturday.", "email": true }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    srv.drain_jobs().await;
    assert_eq!(news_to(&srv, "jordan@example.com").len(), 1, "stopped");
    let sam = news_to(&srv, "sam@example.com");
    assert_eq!(sam.len(), 1);
    assert!(sam[0].contains("The LBA: Finals night"), "{}", sam[0]);

    // Public lists: home shows league posts; a team page shows both.
    let (home, _) = srv.get("/api/v1/announcements").await;
    let titles: Vec<&str> = home.body["announcements"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["Finals night"]);
    let (team, _) = srv.get("/api/v1/announcements?team=macomb-bomb-dogs").await;
    assert_eq!(team.body["announcements"].as_array().unwrap().len(), 2);
    let (falcons, _) = srv.get("/api/v1/announcements?team=midwest-falcons").await;
    assert_eq!(falcons.body["announcements"].as_array().unwrap().len(), 1);
    let (nope, _) = srv.get("/api/v1/announcements?team=no-such-team").await;
    assert_eq!(nope.status, 404);

    // The coach sees only their team's post, and can't take down the league's.
    let mine = coach.get("/api/v1/admin/announcements").await;
    assert_eq!(mine.body["announcements"].as_array().unwrap().len(), 1);
    let league_post: String =
        sqlx::query_scalar("SELECT id::text FROM announcements WHERE team_id IS NULL")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let r = coach
        .delete(&format!("/api/v1/admin/announcements/{league_post}"))
        .await;
    assert_eq!(r.status, 404, "{}", r.body);

    // Taking their own post down hides it everywhere, and only works once.
    let r = coach
        .delete(&format!("/api/v1/admin/announcements/{team_post}"))
        .await;
    assert_eq!(r.status, 204, "{}", r.body);
    let r = coach
        .delete(&format!("/api/v1/admin/announcements/{team_post}"))
        .await;
    assert_eq!(r.status, 404, "{}", r.body);
    let (team, _) = srv.get("/api/v1/announcements?team=macomb-bomb-dogs").await;
    assert_eq!(team.body["announcements"].as_array().unwrap().len(), 1);
    assert_eq!(
        db.count("SELECT count(*) FROM audit_events WHERE action LIKE 'announcement.%'")
            .await,
        3
    );
}

#[tokio::test]
async fn the_database_refuses_edits_and_deletes() {
    let db = TestDb::new().await;
    let pools = db.pools().await;
    let srv = server(&db, "news-db").await;
    srv.verified_account("poster@lba.test").await;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO announcements (id, team_id, title, body, email, posted_by) SELECT $1, NULL, 'Hello', 'World', false, id FROM accounts LIMIT 1",
    )
    .bind(id)
    .execute(&db.owner)
    .await
    .unwrap();
    // Changing the words after posting is refused, even for the owner login.
    let r = sqlx::query("UPDATE announcements SET title = 'Changed' WHERE id = $1")
        .bind(id)
        .execute(&db.owner)
        .await;
    assert!(r.is_err());
    // The app login can't delete at all.
    let r = sqlx::query("DELETE FROM announcements WHERE id = $1")
        .bind(id)
        .execute(&pools.write)
        .await;
    assert!(r.is_err());
    // Titles that are too long are refused.
    let r = sqlx::query(
        "INSERT INTO announcements (id, team_id, title, body, email, posted_by) SELECT $1, NULL, repeat('a', 121), 'x', false, id FROM accounts LIMIT 1",
    )
    .bind(Uuid::now_v7())
    .execute(&db.owner)
    .await;
    assert!(r.is_err());
}
