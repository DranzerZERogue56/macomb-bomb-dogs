//! The shared page cache in Redis (design §17). Skipped when no test Redis
//! is set (`TEST_REDIS_URL`).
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

fn has_redis() -> bool {
    std::env::var("TEST_REDIS_URL").is_ok_and(|v| !v.is_empty())
}

async fn live_game(db: &TestDb) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, period)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now(), 'Gym', 'live', 1)",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

fn how(headers: &reqwest::header::HeaderMap) -> &str {
    headers.get("x-cache").map_or("", |v| v.to_str().unwrap())
}

#[tokio::test]
async fn many_watchers_cost_one_database_read_and_scoring_shows_at_once() {
    if !has_redis() {
        return;
    }
    let db = TestDb::new().await;
    let srv = server(&db, "cache").await;
    let game = live_game(&db).await;
    let path = format!("/api/v1/games/{game}");

    let (first, h) = srv.get(&path).await;
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(how(&h), "miss");
    // Change the database behind the cache's back: watchers keep the copy.
    sqlx::query("UPDATE games SET venue = 'Changed' WHERE id = $1")
        .bind(game)
        .execute(&db.owner)
        .await
        .unwrap();
    let many = futures(&srv, &path, 200).await;
    assert!(
        many.iter()
            .all(|(how, venue)| how == "hit" && venue == "Gym"),
        "{many:?}"
    );

    // A basket deletes the copy, so the next look is fresh.
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    let r = boss
        .post(
            &format!("/api/v1/games/{game}/baskets"),
            &json!({ "side": "home", "roster_id": null, "points": 3 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let (after, h) = srv.get(&path).await;
    assert_eq!(how(&h), "miss");
    assert_eq!(after.body["game"]["home"]["score"], 3, "{}", after.body);
    assert_eq!(after.body["game"]["venue"], "Changed");
}

/// `n` looks at once: (x-cache, venue) for each.
async fn futures(srv: &TestServer, path: &str, n: usize) -> Vec<(String, String)> {
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..n {
        let (client, url) = (srv.client.clone(), format!("{}{path}", srv.base));
        set.spawn(async move {
            let r = client.get(url).send().await.unwrap();
            let how = r.headers()["x-cache"].to_str().unwrap().to_owned();
            let v: serde_json::Value = r.json().await.unwrap();
            (how, v["game"]["venue"].as_str().unwrap().to_owned())
        });
    }
    set.join_all().await
}

#[tokio::test]
async fn a_rush_on_a_missing_page_builds_it_once() {
    if !has_redis() {
        return;
    }
    let db = TestDb::new().await;
    let srv = server(&db, "cache-rush").await;
    let game = live_game(&db).await;
    let all = futures(&srv, &format!("/api/v1/games/{game}"), 100).await;
    let built = all.iter().filter(|(how, _)| how == "miss").count();
    assert!(built <= 3, "{built} of 100 built the page themselves");
}

#[tokio::test]
async fn private_pages_and_errors_are_never_saved() {
    if !has_redis() {
        return;
    }
    let db = TestDb::new().await;
    let srv = server(&db, "cache-private").await;
    // Logged-in routes aren't behind the cache at all.
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    let r = boss.get("/api/v1/me").await;
    assert_eq!(r.status, 200);
    let (_, h) = srv.get("/api/v1/me").await;
    assert_eq!(how(&h), "");
    // A missing game is asked for again each time.
    let gone = format!("/api/v1/games/{}", Uuid::now_v7());
    for _ in 0..2 {
        let (r, h) = srv.get(&gone).await;
        assert_eq!(r.status, 404);
        assert_eq!(how(&h), "miss");
    }
}

#[tokio::test]
async fn the_site_works_with_redis_down() {
    let cache = api::cache::Cache::redis("redis://127.0.0.1:1", "down").unwrap();
    // Forgetting with no Redis is quietly ignored.
    cache.forget(&["/api/v1/games/next".into()]).await;
    let stats = cache.stats().unwrap();
    assert_eq!(stats.errors.load(std::sync::atomic::Ordering::Relaxed), 1);

    let db = TestDb::new().await;
    let pools = db.pools().await;
    let srv = server_with_cache(pools, cache).await;
    for _ in 0..3 {
        let r = reqwest::get(format!("{srv}/api/v1/teams")).await.unwrap();
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["x-cache"], "off");
    }
}

/// A server whose Redis can't be reached; returns its address.
async fn server_with_cache(pools: db::Pools, cache: api::cache::Cache) -> String {
    let config = test_config("cache-down", loose_limits());
    let state =
        server::state(pools, config, api::turnstile::Turnstile::AlwaysPass).with_cache(cache);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(server::serve(listener, state, std::future::pending()));
    url
}
