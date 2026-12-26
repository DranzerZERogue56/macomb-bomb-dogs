//! End-to-end tests against real servers and a real Postgres (design T2).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use api::turnstile::Turnstile;
use common::*;
use serde_json::json;

#[tokio::test]
async fn health_and_public_reads() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;

    let (r, h) = s.get("/readyz").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["server"], "server-a");
    assert!(h.get("x-request-id").is_some());
    assert_eq!(h["x-content-type-options"], "nosniff");

    let (r, h) = s.get("/api/v1/teams").await;
    assert_eq!(r.status, 200);
    let teams = r.body["teams"].as_array().unwrap();
    assert_eq!(teams.len(), 6);
    assert_eq!(teams[0]["name"], "Gary Bulldogs", "teams are listed A to Z");
    assert!(
        teams
            .iter()
            .any(|t| t["slug"] == "macomb-bomb-dogs" && t["accent_hex"] == "#1E6FD9")
    );
    assert_eq!(h["cache-control"], "public, max-age=60, s-maxage=60");

    let (r, _) = s.get("/api/v1/games/next").await;
    assert_eq!(r.body["game"]["home_team"], "Macomb Bomb Dogs");
    assert!(r.body["game"]["away_team"].is_null());

    let (r, _) = s.get("/api/v1/games?program=spring-2027&limit=1").await;
    assert_eq!(r.body["games"].as_array().unwrap().len(), 1);
    let first = &r.body["games"][0];
    let next = format!(
        "/api/v1/games?after_starts_at={}&after_id={}",
        first["starts_at"].as_str().unwrap().replace('+', "%2B"),
        first["id"].as_str().unwrap()
    );
    let (r2, _) = s.get(&next).await;
    assert_eq!(r2.status, 200);
    assert_ne!(r2.body["games"][0]["id"], first["id"]);

    let (r, _) = s.get("/api/v1/programs").await;
    assert_eq!(r.body["programs"][0]["slug"], "spring-2027");

    let (r, _) = s
        .get(&format!("/api/v1/programs/{PROGRAM}/documents"))
        .await;
    let kinds: Vec<&str> = r.body["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.len(), 2);
    assert!(kinds.contains(&"waiver") && kinds.contains(&"code_of_conduct"));

    // Bad addresses and settings
    assert_eq!(
        s.get("/api/v1/programs/not-a-uuid/documents")
            .await
            .0
            .status,
        404
    );
    assert_eq!(s.get("/api/v1/nope").await.0.status, 404);
    assert_eq!(s.get("/api/v1/games?program=../etc").await.0.status, 422);
    assert_eq!(s.get("/api/v1/games?sort=name").await.0.status, 422);
    assert_eq!(
        s.get("/api/v1/games?after_id=01940000-0000-7000-8000-000000000030")
            .await
            .0
            .status,
        422
    );
}

#[tokio::test]
async fn adult_signs_up_confirms_and_is_confirmed() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;

    let r = s
        .post("/api/v1/registrations", &adult("jordan@example.com"), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    assert_eq!(r.body["message"], "Check your email to finish signing up.");
    assert_eq!(
        db.count("SELECT count(*) FROM signatures WHERE signer_role = 'self'")
            .await,
        2
    );
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        119
    );
    assert_eq!(
        db.count("SELECT count(*) FROM people").await,
        0,
        "no person until the email is proven"
    );

    s.drain_jobs().await;
    let token = s.token_for("jordan@example.com", "/confirm#");
    let r = s
        .post(
            "/api/v1/registrations/confirm",
            &json!({ "token": token }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["status"], "confirmed"); // the sample season is free
    assert_eq!(db.count("SELECT count(*) FROM people WHERE email = 'jordan@example.com' AND phone = '+15865550123'").await, 1);

    // The link works once.
    let r = s
        .post(
            "/api/v1/registrations/confirm",
            &json!({ "token": token }),
            key(),
        )
        .await;
    assert_eq!(r.status, 404);
    assert!(db.count("SELECT count(*) FROM audit_events").await >= 2);
}

#[tokio::test]
async fn duplicate_signup_gets_the_same_reply_and_changes_nothing() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let first = s
        .post("/api/v1/registrations", &adult("dup@example.com"), key())
        .await;
    let mut other = adult("DUP@Example.com");
    other["player"]["phone"] = json!("(313) 555-0100");
    let second = s.post("/api/v1/registrations", &other, key()).await;
    assert_eq!(first.status, 202);
    assert_eq!(second.status, 202);
    assert_eq!(first.body["message"], second.body["message"]);
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM registrations WHERE phone = '+13135550100'")
            .await,
        0
    );
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        119,
        "a duplicate never uses a spot"
    );
}

#[tokio::test]
async fn minor_needs_guardian_consent_and_signature() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let r = s
        .post(
            "/api/v1/registrations",
            &minor("casey@example.com", "pat@example.com"),
            key(),
        )
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    s.drain_jobs().await;
    let token = s.token_for("casey@example.com", "/confirm#");
    let r = s
        .post(
            "/api/v1/registrations/confirm",
            &json!({ "token": token }),
            key(),
        )
        .await;
    assert_eq!(r.body["status"], "awaiting_guardian");

    s.drain_jobs().await;
    let g = s.token_for("pat@example.com", "/guardian#");
    let r = s
        .post("/api/v1/guardian/view", &json!({ "token": g }), key())
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["player_name"], "Casey Lane");
    assert_eq!(
        r.body["documents"].as_array().unwrap().len(),
        3,
        "waiver, conduct and guardian consent"
    );

    // Wrong typed name: refused, and the link still works afterwards.
    let bad = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "Someone Else", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT, CONSENT] } });
    assert_eq!(
        s.post("/api/v1/guardian/consent", &bad, key()).await.status,
        422
    );
    // Missing the consent form: refused.
    let missing = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "Pat Lane", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT] } });
    assert_eq!(
        s.post("/api/v1/guardian/consent", &missing, key())
            .await
            .status,
        422
    );

    let good = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "PAT LANE", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT, CONSENT] } });
    let r = s.post("/api/v1/guardian/consent", &good, key()).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["status"], "confirmed");
    assert_eq!(
        db.count("SELECT count(*) FROM signatures WHERE signer_role = 'guardian'")
            .await,
        3
    );
    assert_eq!(
        db.count("SELECT count(*) FROM registration_guardians WHERE consented_at IS NOT NULL")
            .await,
        1
    );
    assert_eq!(
        s.post("/api/v1/guardian/consent", &good, key())
            .await
            .status,
        404,
        "used up"
    );
}

#[tokio::test]
async fn age_rules() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let mut young = adult("young@example.com");
    young["player"]["date_of_birth"] = json!("2016-01-01");
    let r = s.post("/api/v1/registrations", &young, key()).await;
    assert_eq!(r.status, 422);
    assert_eq!(
        r.body["error"]["fields"][0]["field"],
        "player.date_of_birth"
    );

    // A minor signing their own forms, or without a guardian: refused.
    let mut m = minor("m@example.com", "g@example.com");
    m["signature"] = json!({ "typed_name": "Casey Lane", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT] });
    assert_eq!(s.post("/api/v1/registrations", &m, key()).await.status, 422);
    let mut m = minor("m@example.com", "g@example.com");
    m["guardian"] = json!(null);
    assert_eq!(s.post("/api/v1/registrations", &m, key()).await.status, 422);
    // Guardian can't share the player's email.
    assert_eq!(
        s.post(
            "/api/v1/registrations",
            &minor("same@example.com", "same@example.com"),
            key()
        )
        .await
        .status,
        422
    );
    // An adult with an out-of-date or partial set of forms: refused.
    let mut a = adult("a@example.com");
    a["signature"]["document_ids"] = json!([WAIVER]);
    assert_eq!(s.post("/api/v1/registrations", &a, key()).await.status, 422);
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 0);
}

#[tokio::test]
async fn attacks_are_refused() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let ok_body = adult("x@example.com").to_string();
    let json_headers = [
        ("origin", ORIGIN),
        ("content-type", "application/json"),
        ("idempotency-key", "01940000-0000-7000-8000-0000000000aa"),
    ];

    // Extra fields such as a price or admin flag.
    for extra in [
        json!({"price": 1}),
        json!({"is_admin": true}),
        json!({"status": "confirmed"}),
    ] {
        let mut b = adult("x@example.com");
        b.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 422);
    }
    let mut b = adult("x@example.com");
    b["player"]["is_admin"] = json!(true);
    assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 422);

    // SQL-looking and script text.
    let mut b = adult("x@example.com");
    b["player"]["full_name"] = json!("Robert'); DROP TABLE registrations;--");
    let r = s.post("/api/v1/registrations", &b, key()).await;
    assert_eq!(r.status, 422);
    assert!(
        !r.body.to_string().contains("DROP TABLE"),
        "never echo input"
    );
    let mut b = adult("x' OR '1'='1@example.com");
    b["player"]["email"] = json!("x' OR '1'='1@example.com");
    assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 422);
    let mut b = adult("x@example.com");
    b["emergency_contact"]["full_name"] = json!("<script>alert(1)</script>");
    assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 422);

    // Wrong types and broken JSON.
    let mut b = adult("x@example.com");
    b["program_id"] = json!("1 OR 1=1");
    assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 422);
    assert_eq!(
        s.post_raw("/api/v1/registrations", "{not json", &json_headers)
            .await
            .status,
        422
    );

    // A huge body.
    let huge = format!("{{\"x\":\"{}\"}}", "a".repeat(64 * 1024));
    assert_eq!(
        s.post_raw("/api/v1/registrations", &huge, &json_headers)
            .await
            .status,
        413
    );

    // Not from our site, or not JSON, or no idempotency key.
    assert_eq!(
        s.post_raw(
            "/api/v1/registrations",
            &ok_body,
            &[("content-type", "application/json")]
        )
        .await
        .status,
        403
    );
    assert_eq!(
        s.post_raw(
            "/api/v1/registrations",
            &ok_body,
            &[
                ("origin", "https://evil.example"),
                ("content-type", "application/json")
            ]
        )
        .await
        .status,
        403
    );
    assert_eq!(
        s.post_raw(
            "/api/v1/registrations",
            &ok_body,
            &[("origin", ORIGIN), ("content-type", "text/plain")]
        )
        .await
        .status,
        415
    );
    assert_eq!(
        s.post_raw(
            "/api/v1/registrations",
            &ok_body,
            &[("origin", ORIGIN), ("content-type", "application/json")]
        )
        .await
        .status,
        400
    );

    // Made-up or malformed links.
    assert_eq!(
        s.post(
            "/api/v1/registrations/confirm",
            &json!({"token": "a".repeat(43)}),
            key()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.post(
            "/api/v1/registrations/confirm",
            &json!({"token": "'; DROP TABLE email_links;--"}),
            key()
        )
        .await
        .status,
        404
    );
    assert_eq!(
        s.post("/api/v1/guardian/view", &json!({"token": "x"}), key())
            .await
            .status,
        404
    );

    // A program that doesn't exist or isn't open.
    let mut b = adult("x@example.com");
    b["program_id"] = json!("01940000-0000-7000-8000-0000000000ff");
    assert_eq!(s.post("/api/v1/registrations", &b, key()).await.status, 409);

    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 0);
}

#[tokio::test]
async fn idempotency_key_replays_and_refuses_a_different_body() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let k = key();
    let a = s
        .post("/api/v1/registrations", &adult("idem@example.com"), k)
        .await;
    let b = s
        .post("/api/v1/registrations", &adult("idem@example.com"), k)
        .await;
    assert_eq!(a.status, 202);
    assert_eq!(b.status, 202);
    assert_eq!(a.body, b.body, "same stored reply, request_id included");
    let mut changed = adult("idem@example.com");
    changed["player"]["phone"] = json!("313-555-0100");
    assert_eq!(
        s.post("/api/v1/registrations", &changed, k).await.status,
        422
    );
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM jobs").await, 1);
}

#[tokio::test]
async fn failed_bot_check_lets_the_visitor_retry() {
    let db = TestDb::new().await;
    let blocked = server_with(&db, "server-a", Turnstile::AlwaysFail, loose_limits()).await;
    let k = key();
    let r = blocked
        .post("/api/v1/registrations", &adult("bot@example.com"), k)
        .await;
    assert_eq!(r.status, 403);
    // Same key, new bot-check token, on a server whose check passes: works.
    let open = server(&db, "server-b").await;
    let mut retry = adult("bot@example.com");
    retry["turnstile_token"] = json!("fresh-token");
    assert_eq!(
        open.post("/api/v1/registrations", &retry, k).await.status,
        202
    );
}

#[tokio::test]
async fn rate_limits_are_shared_and_counted_in_postgres() {
    let db = TestDb::new().await;
    let limits = api::Limits {
        signup_per_email_per_hour: 3,
        ..loose_limits()
    };
    let a = server_with(&db, "server-a", Turnstile::AlwaysPass, limits.clone()).await;
    let b = server_with(&db, "server-b", Turnstile::AlwaysPass, limits).await;
    let mut statuses = Vec::new();
    for i in 0..5 {
        let s = if i % 2 == 0 { &a } else { &b };
        statuses.push(
            s.post("/api/v1/registrations", &adult("limit@example.com"), key())
                .await
                .status,
        );
    }
    assert_eq!(
        statuses,
        vec![202, 202, 202, 429, 429],
        "the count is shared across servers"
    );
}

#[tokio::test]
async fn contact_form_saves_and_emails_the_league() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    let body = json!({ "full_name": "Alex Doe", "email": "alex@example.com", "subject": "Tryouts",
                       "message": "When are tryouts?\nThanks!", "turnstile_token": "t" });
    let r = s.post("/api/v1/contact", &body, key()).await;
    assert_eq!(r.status, 202, "{}", r.body);
    s.drain_jobs().await;
    let league_got_it = {
        let mail = s.mail.lock().unwrap();
        mail.iter()
            .any(|m| m.to == "league@lba.test" && m.body.contains("When are tryouts?"))
    };
    assert!(league_got_it);
    let mut bad = body.clone();
    bad["message"] = json!("hi\u{0007}");
    assert_eq!(s.post("/api/v1/contact", &bad, key()).await.status, 422);
}

#[tokio::test]
async fn expired_signups_return_their_spot_exactly_once() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    s.post("/api/v1/registrations", &adult("late@example.com"), key())
        .await;
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        119
    );
    sqlx::query("UPDATE registrations SET expires_at = now() - interval '1 minute'")
        .execute(&db.owner)
        .await
        .unwrap();
    // Two sweeps at the same moment (as if on two servers).
    let (a, b) = tokio::join!(s.worker.sweep(), s.worker.sweep());
    a.unwrap();
    b.unwrap();
    s.worker.sweep().await.unwrap();
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        120
    );
    assert_eq!(
        db.count("SELECT count(*) FROM registrations WHERE status = 'expired'")
            .await,
        1
    );
    // And they may sign up again.
    assert_eq!(
        s.post("/api/v1/registrations", &adult("late@example.com"), key())
            .await
            .status,
        202
    );
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 2);
}

#[tokio::test]
async fn database_guards_hold_even_against_buggy_code() {
    let db = TestDb::new().await;
    let s = server(&db, "server-a").await;
    s.post("/api/v1/registrations", &adult("guard@example.com"), key())
        .await;
    let app = db.pools().await;

    let denied = |r: Result<sqlx::postgres::PgQueryResult, sqlx::Error>| match r {
        Err(sqlx::Error::Database(e)) => e.code().map(|c| c.to_string()),
        other => panic!("expected a database refusal, got {other:?}"),
    };
    // Add-only tables can't be changed, even by the app login.
    assert_eq!(
        denied(
            sqlx::query("UPDATE signatures SET typed_name = 'x'")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        denied(
            sqlx::query("DELETE FROM audit_events")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        denied(
            sqlx::query("DELETE FROM registrations")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("42501")
    );
    assert_eq!(
        denied(sqlx::query("DROP TABLE teams").execute(&app.write).await).as_deref(),
        Some("42501")
    );
    // Forms can't be rewritten even by the table owner.
    assert_eq!(
        denied(
            sqlx::query("UPDATE documents SET body_text = 'x'")
                .execute(&db.owner)
                .await
        )
        .as_deref(),
        Some("42501")
    );
    // The read login can't write.
    assert!(
        sqlx::query("INSERT INTO teams (id, slug, name) VALUES (gen_random_uuid(), 'x', 'X')")
            .execute(&app.read)
            .await
            .is_err()
    );
    // Status can't move backwards; spots can't go negative; money can't be negative.
    sqlx::query("UPDATE registrations SET status = 'expired', expires_at = NULL")
        .execute(&app.write)
        .await
        .unwrap();
    assert_eq!(
        denied(
            sqlx::query("UPDATE registrations SET status = 'unconfirmed', expires_at = now()")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        denied(
            sqlx::query("UPDATE programs SET spots_left = -1")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        denied(
            sqlx::query("UPDATE programs SET fee_cents = -100")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("23514")
    );
    assert_eq!(
        denied(
            sqlx::query("UPDATE programs SET spots_left = capacity + 1")
                .execute(&app.write)
                .await
        )
        .as_deref(),
        Some("23514")
    );
}
