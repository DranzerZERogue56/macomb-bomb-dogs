//! Calendar feeds (design §13n): public league and team feeds, and a player's
//! private feed behind a secret link that can be replaced.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use uuid::Uuid;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";
const GARY: &str = "01940000-0000-7000-8000-000000000003";

async fn game(db: &TestDb, home: &str, away: &str, days: i32, venue: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 day'), $6)",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(home)
    .bind(away)
    .bind(days)
    .bind(venue)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn public_feeds_list_games_and_mark_changes() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let ours = game(&db, BOMB_DOGS, FALCONS, 3, "Macomb Sports Center, Gym 2").await;
    let other = game(&db, FALCONS, GARY, 4, "Gary Hall").await;
    let old = game(&db, BOMB_DOGS, GARY, -60, "Old Gym").await;
    sqlx::query("UPDATE games SET status = 'cancelled' WHERE id = $1")
        .bind(other)
        .execute(&db.owner)
        .await
        .unwrap();

    let (status, kind, ics) = srv.get_text("/api/v1/calendar/league.ics").await;
    assert_eq!(status, 200);
    assert!(kind.starts_with("text/calendar"), "{kind}");
    assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
    assert!(ics.contains(&format!("UID:game-{ours}@lba")));
    assert!(ics.contains("LOCATION:Macomb Sports Center\\, Gym 2"));
    assert!(ics.contains(&format!("UID:game-{other}@lba")));
    assert!(ics.contains("STATUS:CANCELLED"));
    assert!(ics.contains("(cancelled)"));
    assert!(
        !ics.contains(&old.to_string()),
        "games over 30 days old are left off"
    );

    let (status, _, team) = srv
        .get_text("/api/v1/calendar/teams/macomb-bomb-dogs.ics")
        .await;
    assert_eq!(status, 200);
    assert!(team.contains("X-WR-CALNAME:Macomb Bomb Dogs games (LBA)"));
    assert!(team.contains(&ours.to_string()));
    assert!(!team.contains(&other.to_string()), "only this team's games");

    for bad in [
        "/api/v1/calendar/teams/no-such-team.ics",
        "/api/v1/calendar/teams/macomb-bomb-dogs",
        "/api/v1/calendar/teams/..%2Fetc.ics",
        "/api/v1/calendar/me/not-a-token.ics",
    ] {
        assert_eq!(srv.get_text(bad).await.0, 404, "{bad}");
    }
}

#[tokio::test]
async fn private_feed_follows_the_player_and_can_be_replaced() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let ours = game(&db, BOMB_DOGS, FALCONS, 3, "Macomb Sports Center").await;
    let other = game(&db, FALCONS, GARY, 4, "Gary Hall").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;

    let first = coach
        .post("/api/v1/me/calendar", &serde_json::json!({}))
        .await;
    assert_eq!(first.status, 200, "{}", first.body);
    let path = first.body["path"].as_str().unwrap().to_owned();
    let (status, _, ics) = srv.get_text(&path).await;
    assert_eq!(status, 200);
    assert!(ics.contains("X-WR-CALNAME:My LBA games"));
    assert!(ics.contains(&ours.to_string()));
    assert!(!ics.contains(&other.to_string()));
    assert_eq!(
        db.count("SELECT count(*) FROM calendar_tokens").await,
        1,
        "only a fingerprint is kept"
    );

    // A new link replaces the old one.
    let second = coach
        .post("/api/v1/me/calendar", &serde_json::json!({}))
        .await;
    let path2 = second.body["path"].as_str().unwrap().to_owned();
    assert_ne!(path, path2);
    assert_eq!(srv.get_text(&path).await.0, 404);
    assert_eq!(srv.get_text(&path2).await.0, 200);

    // Logged-out people can't make one.
    let r = srv
        .post("/api/v1/me/calendar", &serde_json::json!({}), key())
        .await;
    assert!(r.status == 401 || r.status == 403, "{}", r.status);
}
