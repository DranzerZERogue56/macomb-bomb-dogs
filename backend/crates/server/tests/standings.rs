//! The standings, end to end (design §13g): only final games count, the
//! table is best first, and each team page shows its record and place.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::Value;
use uuid::Uuid;

const BOMB_DOGS_ID: &str = "01940000-0000-7000-8000-000000000001";
const FALCONS: &str = "01940000-0000-7000-8000-000000000002";
const GARY: &str = "01940000-0000-7000-8000-000000000003";

async fn played(db: &TestDb, home: &str, away: &str, scores: (i32, i32), status: &str, days: i32) {
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue,
                            status, home_score, away_score, period)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 day'),
                 'Macomb Sports Center', $6::game_status,
                 CASE WHEN $6 = 'scheduled' THEN NULL ELSE $7 END,
                 CASE WHEN $6 = 'scheduled' THEN NULL ELSE $8 END,
                 CASE WHEN $6 = 'scheduled' THEN NULL ELSE 4 END)",
    )
    .bind(Uuid::now_v7())
    .bind(PROGRAM)
    .bind(home)
    .bind(away)
    .bind(days)
    .bind(status)
    .bind(scores.0)
    .bind(scores.1)
    .execute(&db.owner)
    .await
    .unwrap();
}

fn line<'a>(table: &'a Value, slug: &str) -> &'a Value {
    table["standings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["slug"] == slug)
        .unwrap_or_else(|| panic!("{slug} missing"))
}

#[tokio::test]
async fn only_final_games_count_and_the_best_team_is_first() {
    let db = TestDb::new().await;
    let srv = server(&db, "standings").await;

    // Bomb Dogs 2-0, Gary 1-1, Falcons 0-2.
    played(&db, BOMB_DOGS_ID, FALCONS, (60, 50), "final", -7).await;
    played(&db, GARY, BOMB_DOGS_ID, (61, 70), "final", -6).await;
    played(&db, GARY, FALCONS, (55, 54), "final", -5).await;
    // Not finished: these must not count.
    played(&db, FALCONS, GARY, (40, 10), "live", 0).await;
    played(&db, FALCONS, BOMB_DOGS_ID, (0, 0), "scheduled", 3).await;

    let (r, headers) = srv.get("/api/v1/standings").await;
    assert_eq!(r.status, 200);
    assert!(headers.get("cache-control").is_some());
    assert_eq!(r.body["program"]["slug"], "spring-2027");
    let order: Vec<&str> = r.body["standings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["slug"].as_str().unwrap())
        .collect();
    assert_eq!(
        order,
        vec!["macomb-bomb-dogs", "gary-bulldogs", "midwest-falcons"]
    );

    let dogs = line(&r.body, "macomb-bomb-dogs");
    assert_eq!(
        (
            dogs["rank"].as_u64(),
            dogs["wins"].as_u64(),
            dogs["losses"].as_u64()
        ),
        (Some(1), Some(2), Some(0))
    );
    assert_eq!(
        (dogs["points_for"].as_u64(), dogs["points_against"].as_u64()),
        (Some(130), Some(111))
    );
    assert_eq!(dogs["pct"], 1000);
    assert_eq!(dogs["behind_halves"], 0);
    // The next game is the scheduled one, not a finished one.
    assert_eq!(dogs["next_game"]["status"], "scheduled");

    let falcons = line(&r.body, "midwest-falcons");
    assert_eq!(
        (falcons["wins"].as_u64(), falcons["losses"].as_u64()),
        (Some(0), Some(2))
    );
    assert_eq!(falcons["behind_halves"], 4);
    assert_eq!(falcons["next_game"]["status"], "live");

    // The team page shows the same record and place.
    let (page, _) = srv.get("/api/v1/teams/gary-bulldogs").await;
    assert_eq!(page.status, 200);
    let s = &page.body["standing"];
    assert_eq!((s["rank"].as_u64(), s["of"].as_u64()), (Some(2), Some(3)));
    assert_eq!(
        (s["wins"].as_u64(), s["losses"].as_u64()),
        (Some(1), Some(1))
    );
    assert_eq!(s["pct"], 500);
}

#[tokio::test]
async fn before_any_final_every_team_is_even() {
    let db = TestDb::new().await;
    let srv = server(&db, "standings-empty").await;
    let (r, _) = srv.get("/api/v1/standings").await;
    assert_eq!(r.status, 200);
    let rows = r.body["standings"].as_array().unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        assert_eq!(row["rank"], 1);
        assert_eq!(row["wins"], 0);
        assert!(row["pct"].is_null());
    }
}
