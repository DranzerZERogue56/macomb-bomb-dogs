//! Regression tests for the security review (design §22).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::middleware::from_fn;
use axum::routing::post;
use common::{TestDb, loose_limits, test_config};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

/// A visitor who leaves (or a timeout) must not cut a save off half way.
#[tokio::test]
async fn a_save_finishes_even_if_the_visitor_leaves() {
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let app: Router = Router::new()
        .route(
            "/save",
            post(move || async move {
                tokio::time::sleep(Duration::from_millis(100)).await;
                flag.store(true, Ordering::SeqCst);
            }),
        )
        .layer(from_fn(api::middleware::finish_saves));
    let req = Request::post("/save").body(Body::empty()).unwrap();
    let gave_up = tokio::time::timeout(Duration::from_millis(20), app.oneshot(req)).await;
    assert!(gave_up.is_err(), "the visitor left first");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(done.load(Ordering::SeqCst), "the save was cut off");
}

/// Cancelling while a transaction is starting must not leave it open (sqlx).
#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_begin_leaves_no_open_transaction() {
    let db = TestDb::new().await;
    let pool = db::connect(&db.app_url, 1).await.unwrap();
    let slow = pool.begin_with("BEGIN; SELECT pg_sleep(1)");
    assert!(
        tokio::time::timeout(Duration::from_millis(200), slow)
            .await
            .is_err()
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    // The next user of the connection must not be inside the old transaction:
    // there, now() stays at the moment that transaction started.
    let fresh: bool =
        sqlx::query_scalar("SELECT now() > statement_timestamp() - interval '500 ms'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(fresh, "the connection still has a transaction open");
}

#[test]
fn one_network_is_one_visitor() {
    let key = |s: &str| api::extract::limit_key(s.parse().unwrap()).to_string();
    assert_eq!(key("2001:db8:1:2:aaaa::1"), key("2001:db8:1:2:bbbb::9"));
    assert_ne!(key("2001:db8:1:2::1"), key("2001:db8:1:3::1"));
    assert_ne!(key("203.0.113.1"), key("203.0.113.2"));
    assert_eq!(key("::ffff:203.0.113.1"), "203.0.113.1");
}

/// A connection that never finishes its headers is closed.
#[tokio::test(flavor = "multi_thread")]
async fn slow_senders_are_cut_off() {
    let db = TestDb::new().await;
    let state = server::state(
        db.pools().await,
        test_config("slow", loose_limits()),
        api::turnstile::Turnstile::AlwaysPass,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(server::serve_with(
        listener,
        state,
        std::future::pending(),
        Duration::from_millis(500),
    ));
    let mut s = tokio::net::TcpStream::connect(addr).await.unwrap();
    s.write_all(b"GET /healthz HTTP/1.1\r\nHost: x\r\n")
        .await
        .unwrap();
    let mut buf = Vec::new();
    let closed = tokio::time::timeout(Duration::from_secs(5), s.read_to_end(&mut buf)).await;
    assert!(closed.is_ok(), "the connection was left open");
}

#[tokio::test]
async fn a_dead_worker_is_noticed() {
    let mut dead = tokio::spawn(async { panic!("boom") });
    assert!(server::stop_or_worker_ended(std::future::pending(), Some(&mut dead)).await);
    let mut alive = tokio::spawn(std::future::pending::<()>());
    assert!(!server::stop_or_worker_ended(async {}, Some(&mut alive)).await);
    alive.abort();
}
