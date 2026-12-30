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
use axum::middleware::{from_fn, from_fn_with_state};
use axum::routing::post;
use common::{
    ORIGIN, PASSWORD, TestDb, admin_user, adult, key, loose_limits, minor, server, server_with,
    test_config,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

fn slots(n: usize) -> Arc<tokio::sync::Semaphore> {
    Arc::new(tokio::sync::Semaphore::new(n))
}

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
        .layer(from_fn_with_state(slots(4), api::middleware::finish_saves));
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

// ---------- phase 2: data coming in ----------

/// An abandoned save still takes up its place until it ends.
#[tokio::test]
async fn abandoned_saves_still_count() {
    let app: Router = Router::new()
        .route(
            "/save",
            post(|| async { tokio::time::sleep(Duration::from_millis(300)).await }),
        )
        .layer(from_fn_with_state(slots(1), api::middleware::finish_saves));
    let req = || Request::post("/save").body(Body::empty()).unwrap();
    let _ = tokio::time::timeout(Duration::from_millis(20), app.clone().oneshot(req())).await;
    let second = app.oneshot(req()).await.unwrap();
    assert_eq!(second.status(), 503);
}

#[tokio::test]
async fn a_save_keeps_its_request_id() {
    let app: Router = Router::new()
        .route("/save", post(|| async { api::error::current_request_id() }))
        .layer(from_fn_with_state(slots(1), api::middleware::finish_saves))
        .layer(from_fn(api::middleware::request_id));
    let req = Request::post("/save").body(Body::empty()).unwrap();
    let res = app.oneshot(req).await.unwrap();
    let header = res.headers()["x-request-id"].to_str().unwrap().to_owned();
    let body = axum::body::to_bytes(res.into_body(), 100).await.unwrap();
    assert_eq!(body, header.as_bytes());
}

#[tokio::test(flavor = "multi_thread")]
async fn login_limit_counts_an_ipv6_network_once() {
    let db = TestDb::new().await;
    let mut limits = loose_limits();
    limits.login_per_ip_per_15_min = 3;
    let mut config = test_config("six", limits);
    config.trust_cf_connecting_ip = true;
    let state = server::state(
        db.pools().await,
        config,
        api::turnstile::Turnstile::AlwaysPass,
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(server::serve(listener, state, std::future::pending()));
    let client = reqwest::Client::new();
    let mut last = 0;
    for i in 1..=4 {
        last = client
            .post(format!("{base}/api/v1/session"))
            .header("origin", ORIGIN)
            .header("cf-connecting-ip", format!("2001:db8:1:2::{i}"))
            .json(
                &serde_json::json!({ "email": format!("n{i}@example.com"), "password": PASSWORD }),
            )
            .send()
            .await
            .unwrap()
            .status()
            .as_u16();
    }
    assert_eq!(last, 429);
}

#[tokio::test(flavor = "multi_thread")]
async fn junk_bot_checks_dont_use_up_an_email_allowance() {
    let db = TestDb::new().await;
    let mut limits = loose_limits();
    limits.reset_per_email_per_hour = 2;
    let bad = server_with(
        &db,
        "a",
        api::turnstile::Turnstile::AlwaysFail,
        limits.clone(),
    )
    .await;
    let good = server_with(&db, "b", api::turnstile::Turnstile::AlwaysPass, limits).await;
    let body = serde_json::json!({ "email": "target@example.com", "turnstile_token": "t" });
    for _ in 0..3 {
        let r = bad
            .post("/api/v1/accounts/password-reset", &body, common::key())
            .await;
        assert_eq!(r.status, 403, "{}", r.body);
    }
    let r = good
        .post("/api/v1/accounts/password-reset", &body, common::key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn logging_in_unconfirmed_cant_flood_an_inbox() {
    let db = TestDb::new().await;
    let mut limits = loose_limits();
    limits.reset_per_email_per_hour = 2;
    let srv = server_with(&db, "a", api::turnstile::Turnstile::AlwaysPass, limits).await;
    let email = "victim@example.com";
    let r = srv
        .post(
            "/api/v1/accounts",
            &serde_json::json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" }),
            common::key(),
        )
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    for _ in 0..5 {
        let (r, _) = srv.login(email, PASSWORD).await;
        assert_eq!(r.status, 409, "{}", r.body);
    }
    srv.drain_jobs().await;
    let sent = srv
        .mail
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.to == email)
        .count();
    assert!(sent <= 2, "{sent} emails");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_contact_subject_is_one_line() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let r = srv
        .post(
            "/api/v1/contact",
            &serde_json::json!({ "full_name": "Jo Bloggs", "email": "jo@example.com",
                "subject": "Hi\nBcc: x@example.com", "message": "Hello", "turnstile_token": "t" }),
            common::key(),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn made_up_options_share_one_cached_page() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.get("/api/v1/teams?x=1").await;
    let (_, headers) = srv.get("/api/v1/teams?x=2").await;
    assert_eq!(headers["x-cache"], "hit");
}

#[tokio::test]
async fn a_job_that_kept_dying_gives_up() {
    let db = TestDb::new().await;
    sqlx::query(
        "INSERT INTO jobs (id, kind, payload, status, attempts, locked_at)
         VALUES (gen_random_uuid(), 'notify_contact', '{}', 'running', 5, now() - interval '1 hour')",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    db::jobs::requeue_stale(&db.owner).await.unwrap();
    assert_eq!(
        db.count("SELECT count(*) FROM jobs WHERE status = 'failed'")
            .await,
        1
    );
}

#[test]
fn scripts_hidden_in_a_pdf_are_still_refused() {
    let pdf = b"%PDF-1.4 /J#61vaScript (x) %%EOF";
    assert!(api::media::check_pdf(pdf).is_err());
}

#[test]
fn private_calendar_links_stay_out_of_the_log() {
    let shown = api::middleware::shown_path("/api/v1/calendar/me/secret-token.ics");
    assert!(!shown.contains("secret-token"));
}

// ---------- phase 3: addresses ----------

/// A season still in draft is not announced anywhere public.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_season_stays_hidden() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let game = "01999999-0000-7000-8000-0000000000d1";
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, starts_at, venue)
         SELECT $1::uuid, p.id, t.id, now() + interval '1 day', 'Secret Gym'
         FROM programs p, teams t ORDER BY p.id, t.id LIMIT 1",
    )
    .bind(game)
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("UPDATE programs SET status = 'draft'")
        .execute(&db.owner)
        .await
        .unwrap();
    for path in ["/api/v1/games", "/api/v1/games/next"] {
        let (r, _) = srv.get(path).await;
        assert!(
            !r.body.to_string().contains("Secret Gym"),
            "{path}: {}",
            r.body
        );
    }
    let (_, _, feed) = srv.get_text("/api/v1/calendar/league.ics").await;
    assert!(!feed.contains("Secret Gym"));
    for path in [
        format!("/api/v1/games/{game}"),
        format!("/api/v1/games/{game}/plays"),
    ] {
        let (r, _) = srv.get(&path).await;
        assert_eq!(r.status, 404, "{path}");
    }
}

// ---------- phase 4: admin powers ----------

#[tokio::test(flavor = "multi_thread")]
async fn roles_go_only_to_confirmed_accounts() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let body = serde_json::json!({ "email": "new@example.com", "password": PASSWORD, "turnstile_token": "t" });
    srv.post("/api/v1/accounts", &body, common::key()).await;
    let given = db::admin::bootstrap_grant(&db.owner, "new@example.com", None)
        .await
        .unwrap();
    assert!(given.is_none(), "nobody has confirmed that address yet");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_coach_stops_keeping_score() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let _coach = admin_user(&srv, &db, "coach2@lba.test", Some("macomb-bomb-dogs")).await;
    let mut boss = admin_user(&srv, &db, "boss2@lba.test", None).await;
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, starts_at, venue)
         SELECT gen_random_uuid(), p.id, t.id, now() + interval '1 day', 'Gym'
         FROM programs p, teams t WHERE t.slug = 'macomb-bomb-dogs' LIMIT 1",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO game_scorekeepers (game_id, account_id, added_by)
         SELECT g.id, a.id, a.id FROM games g, accounts a WHERE a.email = 'coach2@lba.test'",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    let role: uuid::Uuid = sqlx::query_scalar(
        "SELECT r.id FROM account_roles r JOIN accounts a ON a.id = r.account_id
         WHERE a.email = 'coach2@lba.test'",
    )
    .fetch_one(&db.owner)
    .await
    .unwrap();
    let r = boss
        .send(
            reqwest::Method::DELETE,
            &format!("/api/v1/admin/admins/{role}"),
            Some(&serde_json::json!({})),
        )
        .await;
    assert_eq!(r.status, 204, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM game_scorekeepers").await, 0);
}

// ---------- Ben's choices after the review ----------

/// Whoever holds the emailed link still has to know the password.
#[tokio::test(flavor = "multi_thread")]
async fn confirming_an_account_needs_its_password() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "new@example.com";
    let body = serde_json::json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" });
    srv.post("/api/v1/accounts", &body, key()).await;
    srv.drain_jobs().await;
    let token = srv.token_for(email, "/account/verify#");
    let wrong = serde_json::json!({ "token": token, "password": "not the right one at all" });
    let r = srv.post("/api/v1/accounts/verify", &wrong, key()).await;
    assert_eq!(r.status, 422, "{}", r.body);
    let right = serde_json::json!({ "token": token, "password": PASSWORD });
    let r = srv.post("/api/v1/accounts/verify", &right, key()).await;
    assert_eq!(r.status, 200, "the link still works: {}", r.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signup_cannot_change_a_birth_date() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES (gen_random_uuid(), 'jordan@example.com', 'Jordan Rivers', '+15865550123',
                 '2011-01-01', now())",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    let r = srv
        .post("/api/v1/registrations", &adult("jordan@example.com"), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    srv.drain_jobs().await;
    let token = srv.token_for("jordan@example.com", "/confirm#");
    let r = srv
        .post(
            "/api/v1/registrations/confirm",
            &serde_json::json!({ "token": token }),
            key(),
        )
        .await;
    assert_eq!(r.status, 409, "{}", r.body);
    let kept = "SELECT count(*) FROM people WHERE date_of_birth = '2011-01-01'";
    assert_eq!(db.count(kept).await, 1);
}

/// A two-step code from long ago is not enough to delete things.
#[tokio::test(flavor = "multi_thread")]
async fn deleting_needs_a_recent_code() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    sqlx::query("UPDATE sessions SET mfa_verified_at = now() - interval '1 hour'")
        .execute(&db.owner)
        .await
        .unwrap();
    let id = uuid::Uuid::now_v7();
    for path in [
        format!("/api/v1/admin/photos/{id}"),
        format!("/api/v1/admin/videos/{id}"),
        format!("/api/v1/admin/files/{id}"),
    ] {
        let r = boss.delete(&path).await;
        assert_eq!(r.status, 403, "{path}: {}", r.body);
        assert!(
            r.body.to_string().contains("two_step"),
            "{path}: {}",
            r.body
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn old_unfinished_signups_are_blanked() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    for (body, email) in [
        (adult("jordan@example.com"), "jordan@example.com"),
        (
            minor("casey@example.com", "pat@example.com"),
            "casey@example.com",
        ),
    ] {
        let r = srv.post("/api/v1/registrations", &body, key()).await;
        assert_eq!(r.status, 202, "{email}: {}", r.body);
    }
    srv.drain_jobs().await;
    // The child's player record exists (waiting for the parent).
    let token = srv.token_for("casey@example.com", "/confirm#");
    let r = srv
        .post(
            "/api/v1/registrations/confirm",
            &serde_json::json!({ "token": token }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    let pool = db.pools().await.write;
    let expire = "UPDATE registrations SET status = 'expired', expires_at = NULL";
    sqlx::query(expire).execute(&db.owner).await.unwrap();
    assert_eq!(
        db::registrations::erase_unfinished(&pool, 30)
            .await
            .unwrap(),
        0,
        "not old enough yet"
    );
    for sql in [
        "ALTER TABLE registrations DISABLE TRIGGER registrations_updated",
        "UPDATE registrations SET updated_at = now() - interval '31 days'",
        "ALTER TABLE registrations ENABLE TRIGGER registrations_updated",
    ] {
        sqlx::query(sql).execute(&db.owner).await.unwrap();
    }
    assert_eq!(
        db::registrations::erase_unfinished(&pool, 30)
            .await
            .unwrap(),
        2
    );
    for table in [
        "registrations",
        "registration_guardians",
        "signatures",
        "people",
    ] {
        let sql = format!(
            "SELECT count(*) FROM {table} t WHERE t::text ~* 'jordan|casey|pat@|5865550|586-555'"
        );
        let left: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&db.owner)
            .await
            .unwrap();
        assert_eq!(left, 0, "{table} still has personal details");
    }
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 2);
    // The website still can't change a signature any other way.
    assert!(
        sqlx::query("UPDATE signatures SET typed_name = 'x'")
            .execute(&db.owner)
            .await
            .is_err()
    );
}
