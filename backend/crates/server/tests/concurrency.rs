//! Many people at once, spread across two servers that share one database
//! (design T3 and §15: proof that a second server is safe to switch on).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::json;
use std::sync::Arc;

async fn two_servers(db: &TestDb) -> Arc<[TestServer; 2]> {
    Arc::new([server(db, "server-a").await, server(db, "server-b").await])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn two_hundred_people_for_five_spots() {
    let db = TestDb::new().await;
    sqlx::query("UPDATE programs SET capacity = 5, spots_left = 5")
        .execute(&db.owner)
        .await
        .unwrap();
    let servers = two_servers(&db).await;
    let mut tasks = Vec::new();
    for i in 0..200 {
        let servers = servers.clone();
        tasks.push(tokio::spawn(async move {
            let s = &servers[i % 2];
            s.post(
                "/api/v1/registrations",
                &adult(&format!("p{i}@example.com")),
                key(),
            )
            .await
            .status
        }));
    }
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(t.await.unwrap());
    }
    let accepted = statuses.iter().filter(|s| **s == 202).count();
    let full = statuses.iter().filter(|s| **s == 409).count();
    assert_eq!(accepted, 5, "exactly five get in: {statuses:?}");
    assert_eq!(full, 195);
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 5);
    assert_eq!(db.count("SELECT spots_left::bigint FROM programs").await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn fifty_copies_of_one_submit_make_one_row() {
    let db = TestDb::new().await;
    let servers = two_servers(&db).await;
    let k = key();
    let mut tasks = Vec::new();
    for i in 0..50 {
        let servers = servers.clone();
        tasks.push(tokio::spawn(async move {
            servers[i % 2]
                .post("/api/v1/registrations", &adult("same@example.com"), k)
                .await
                .status
        }));
    }
    for t in tasks {
        let status = t.await.unwrap();
        assert!(
            status == 202 || status == 409,
            "202 done, or 409 still working: got {status}"
        );
    }
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM jobs").await, 1);
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        119
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn same_person_from_two_phones_at_once() {
    let db = TestDb::new().await;
    let servers = two_servers(&db).await;
    let mut tasks = Vec::new();
    for i in 0..20 {
        let servers = servers.clone();
        // Different keys: as if typed separately on several devices.
        tasks.push(tokio::spawn(async move {
            servers[i % 2]
                .post("/api/v1/registrations", &adult("twice@example.com"), key())
                .await
                .status
        }));
    }
    for t in tasks {
        assert_eq!(t.await.unwrap(), 202);
    }
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 1);
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        119
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn double_clicking_a_link_on_two_servers_works_once() {
    let db = TestDb::new().await;
    let servers = two_servers(&db).await;
    servers[0]
        .post("/api/v1/registrations", &adult("click@example.com"), key())
        .await;
    servers[0].drain_jobs().await;
    let token = servers[0].token_for("click@example.com", "/confirm#");
    let mut tasks = Vec::new();
    for i in 0..10 {
        let servers = servers.clone();
        let token = token.clone();
        tasks.push(tokio::spawn(async move {
            servers[i % 2]
                .post(
                    "/api/v1/registrations/confirm",
                    &json!({ "token": token }),
                    key(),
                )
                .await
                .status
        }));
    }
    let mut ok = 0;
    for t in tasks {
        let s = t.await.unwrap();
        assert!(s == 200 || s == 404, "{s}");
        if s == 200 {
            ok += 1;
        }
    }
    assert_eq!(ok, 1);
    assert_eq!(db.count("SELECT count(*) FROM people").await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn workers_on_both_servers_never_send_an_email_twice() {
    let db = TestDb::new().await;
    let servers = two_servers(&db).await;
    for i in 0..30 {
        servers[i % 2]
            .post(
                "/api/v1/registrations",
                &adult(&format!("w{i}@example.com")),
                key(),
            )
            .await;
    }
    let (a, b) = (servers.clone(), servers.clone());
    let (ra, rb) = tokio::join!(
        tokio::spawn(async move { a[0].drain_jobs().await }),
        tokio::spawn(async move { b[1].drain_jobs().await })
    );
    ra.unwrap();
    rb.unwrap();
    let sent = servers[0].mail.lock().unwrap().len() + servers[1].mail.lock().unwrap().len();
    assert_eq!(sent, 30);
    assert_eq!(
        db.count("SELECT count(*) FROM jobs WHERE status = 'done'")
            .await,
        30
    );
    assert_eq!(db.count("SELECT count(*) FROM email_links").await, 30);
}
