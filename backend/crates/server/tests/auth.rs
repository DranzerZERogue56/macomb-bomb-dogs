//! Accounts, logins and two-step login, end to end against a real database.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use api::Limits;
use api::turnstile::Turnstile;
use common::*;
use serde_json::json;

#[tokio::test]
async fn account_life_cycle() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "jordan@example.com";

    let r = srv
        .post(
            "/api/v1/accounts",
            &json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 202);

    // Can't log in before confirming; a fresh link is sent.
    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.status, 409);
    assert!(user.is_none());
    srv.drain_jobs().await;
    let token = srv.token_for(email, "/account/verify#");
    let r = srv
        .post(
            "/api/v1/accounts/verify",
            &json!({ "token": token, "password": PASSWORD }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = srv
        .post(
            "/api/v1/accounts/verify",
            &json!({ "token": token, "password": PASSWORD }),
            key(),
        )
        .await;
    assert_eq!(r.status, 404, "links work once");

    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["two_step"], "none");
    let mut user = user.unwrap();
    let me = user.get("/api/v1/me").await;
    assert_eq!(me.status, 200);
    assert_eq!(me.body["email"], email);
    assert_eq!(me.body["is_admin"], false);

    // The database holds a fingerprint of the session ID, never the ID.
    let cookie_value = user.cookie.split_once('=').unwrap().1.to_owned();
    let raw = db
        .count(&format!(
            "SELECT count(*) FROM sessions WHERE id_sha256 = convert_to('{cookie_value}', 'UTF8')"
        ))
        .await;
    assert_eq!(raw, 0);
    assert_eq!(db.count("SELECT count(*) FROM sessions").await, 1);

    let r = user.post("/api/v1/session/end", &json!({})).await;
    assert_eq!(r.status, 204);
    assert_eq!(user.get("/api/v1/me").await.status, 401);
    assert_eq!(db.count("SELECT count(*) FROM sessions").await, 0);
}

#[tokio::test]
async fn cookie_is_locked_down() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.verified_account("c@example.com").await;
    let r = srv
        .client
        .post(format!("{}/api/v1/session", srv.base))
        .header("origin", ORIGIN)
        .json(&json!({ "email": "c@example.com", "password": PASSWORD }))
        .send()
        .await
        .unwrap();
    let cookie = r.headers()["set-cookie"].to_str().unwrap().to_owned();
    for part in [
        "__Host-lba_session=",
        "Path=/",
        "Secure",
        "HttpOnly",
        "SameSite=Lax",
    ] {
        assert!(cookie.contains(part), "{cookie} lacks {part}");
    }
    assert!(
        !cookie.contains("Domain="),
        "__Host- cookies have no Domain"
    );
}

#[tokio::test]
async fn sign_up_never_reveals_who_has_an_account() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.verified_account("taken@example.com").await;
    let again = srv
        .post("/api/v1/accounts", &json!({ "email": "taken@example.com", "password": "another long passphrase", "turnstile_token": "t" }), key())
        .await;
    let fresh = srv
        .post("/api/v1/accounts", &json!({ "email": "new@example.com", "password": "another long passphrase", "turnstile_token": "t" }), key())
        .await;
    assert_eq!(again.status, fresh.status);
    assert_eq!(again.body["message"], fresh.body["message"]);
    assert_eq!(db.count("SELECT count(*) FROM accounts").await, 2);
    // The owner hears about it by email instead.
    srv.drain_jobs().await;
    let warned = {
        let mail = srv.mail.lock().unwrap();
        mail.iter()
            .any(|m| m.to == "taken@example.com" && m.subject.contains("already have"))
    };
    assert!(warned);
    // The old password still works: nothing about the account changed.
    assert_eq!(srv.login("taken@example.com", PASSWORD).await.0.status, 200);

    // Wrong password and unknown email look the same.
    let wrong = srv
        .login("taken@example.com", "not the right password")
        .await
        .0;
    let nobody = srv
        .login("nobody@example.com", "not the right password")
        .await
        .0;
    assert_eq!(wrong.status, 403);
    assert_eq!(wrong.body["error"], nobody.body["error"]);
}

#[tokio::test]
async fn weak_passwords_are_refused() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    for pw in ["short", "password1234", "aaaaaaaaaaaaaaaa"] {
        let r = srv
            .post(
                "/api/v1/accounts",
                &json!({ "email": "w@example.com", "password": pw, "turnstile_token": "t" }),
                key(),
            )
            .await;
        assert_eq!(r.status, 422, "{pw}");
        assert_eq!(r.body["error"]["fields"][0]["field"], "password");
    }
    assert_eq!(db.count("SELECT count(*) FROM accounts").await, 0);
}

#[tokio::test]
async fn saves_need_the_form_token() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.verified_account("f@example.com").await;
    let (_, user) = srv.login("f@example.com", PASSWORD).await;
    let mut user = user.unwrap();
    let real = user.csrf.clone();
    user.csrf = "x".repeat(43);
    assert_eq!(
        user.post("/api/v1/session/end", &json!({})).await.status,
        403
    );
    user.csrf = real;
    assert_eq!(
        user.post("/api/v1/session/end", &json!({})).await.status,
        204
    );
}

#[tokio::test]
async fn password_reset_ends_every_session() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "reset@example.com";
    srv.verified_account(email).await;
    let (_, phone) = srv.login(email, PASSWORD).await;
    let (_, laptop) = srv.login(email, PASSWORD).await;
    let (mut phone, mut laptop) = (phone.unwrap(), laptop.unwrap());

    let unknown = srv
        .post(
            "/api/v1/accounts/password-reset",
            &json!({ "email": "ghost@example.com", "turnstile_token": "t" }),
            key(),
        )
        .await;
    let known = srv
        .post(
            "/api/v1/accounts/password-reset",
            &json!({ "email": email, "turnstile_token": "t" }),
            key(),
        )
        .await;
    assert_eq!((unknown.status, known.status), (202, 202));
    assert_eq!(unknown.body, known.body);
    srv.drain_jobs().await;
    let token = srv.token_for(email, "/account/reset#");

    // A password containing the email name is refused, and the link survives.
    let r = srv
        .post(
            "/api/v1/accounts/password-reset/confirm",
            &json!({ "token": token, "password": "reset-is-my-name-2027" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = srv
        .post(
            "/api/v1/accounts/password-reset/confirm",
            &json!({ "token": token, "password": "a brand new passphrase" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = srv
        .post(
            "/api/v1/accounts/password-reset/confirm",
            &json!({ "token": token, "password": "a brand new passphrase" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 404, "reset links work once");

    assert_eq!(phone.get("/api/v1/me").await.status, 401);
    assert_eq!(laptop.get("/api/v1/me").await.status, 401);
    assert_eq!(srv.login(email, PASSWORD).await.0.status, 403);
    assert_eq!(
        srv.login(email, "a brand new passphrase").await.0.status,
        200
    );
}

#[tokio::test]
async fn two_step_login() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "two@example.com";
    srv.verified_account(email).await;
    let (_, user) = srv.login(email, PASSWORD).await;
    let mut user = user.unwrap();

    // A wrong first code doesn't switch it on.
    let r = user.post("/api/v1/me/two-step/setup", &json!({})).await;
    assert_eq!(r.status, 200);
    let r = user
        .post("/api/v1/me/two-step/enable", &json!({ "code": "000000" }))
        .await;
    assert_eq!(r.status, 422);
    assert_eq!(
        db.count("SELECT count(*) FROM mfa_totp WHERE enabled_at IS NOT NULL")
            .await,
        0
    );

    let codes = user.enable_two_step().await;
    assert_eq!(codes.len(), 10);
    // The secret is stored encrypted, the recovery codes as fingerprints.
    let secret = user.totp_secret.clone().unwrap();
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_ciphertext FROM mfa_totp")
        .fetch_one(&db.owner)
        .await
        .unwrap();
    assert!(!stored.windows(secret.len()).any(|w| w == secret.as_slice()));
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM recovery_codes WHERE code_sha256 = convert_to('{}', 'UTF8')",
            codes[0]
        ))
        .await,
        0
    );
    user.post("/api/v1/session/end", &json!({})).await;

    // Logging in now stops halfway until the code is entered.
    let (r, half) = srv.login(email, PASSWORD).await;
    assert_eq!(r.body["two_step"], "required");
    let mut half = half.unwrap();
    half.totp_secret = Some(secret);
    let me = half.get("/api/v1/me").await;
    assert_eq!(me.body["two_step_needed"], true);
    let r = half.post("/api/v1/me/two-step/setup", &json!({})).await;
    assert_eq!(r.status, 401);
    assert_eq!(r.body["error"]["code"], "two_step_required");

    let before = half.cookie.clone();
    let code = half.code(1);
    let r = half
        .post("/api/v1/session/two-step", &json!({ "code": code }))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_ne!(
        half.cookie, before,
        "the session gets a new ID after the code"
    );
    assert_eq!(half.get("/api/v1/me").await.body["two_step_needed"], false);

    // The ID from before the code is now useless (no session fixation).
    let mut stale = User {
        srv: &srv,
        cookie: before,
        csrf: half.csrf.clone(),
        totp_secret: None,
    };
    assert_eq!(stale.get("/api/v1/me").await.status, 401);

    // The same code can't be used twice.
    let r = half
        .post("/api/v1/session/two-step", &json!({ "code": code }))
        .await;
    assert_eq!(r.status, 422);

    // A recovery code works once.
    let (_, other) = srv.login(email, PASSWORD).await;
    let mut other = other.unwrap();
    let r = other
        .post(
            "/api/v1/session/two-step",
            &json!({ "recovery_code": codes[3].to_uppercase() }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["recovery_codes_left"], 9);
    let (_, third) = srv.login(email, PASSWORD).await;
    let mut third = third.unwrap();
    let r = third
        .post(
            "/api/v1/session/two-step",
            &json!({ "recovery_code": codes[3] }),
        )
        .await;
    assert_eq!(r.status, 422);
}

#[tokio::test]
async fn login_attempts_are_limited() {
    let db = TestDb::new().await;
    let srv = server_with(
        &db,
        "a",
        Turnstile::AlwaysPass,
        Limits {
            per_ip_per_second: 1000,
            per_ip_burst: 1000,
            ..Limits::default()
        },
    )
    .await;
    srv.verified_account("limit@example.com").await;
    let mut statuses = Vec::new();
    for _ in 0..11 {
        statuses.push(
            srv.login("limit@example.com", "wrong password here")
                .await
                .0
                .status,
        );
    }
    assert!(statuses[..10].iter().all(|s| *s == 403), "{statuses:?}");
    assert_eq!(statuses[10], 429);
    // Even the right password waits out the limit.
    assert_eq!(srv.login("limit@example.com", PASSWORD).await.0.status, 429);
}

#[tokio::test]
async fn admins_must_turn_on_two_step_first() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.verified_account("boss@example.com").await;
    db.grant("boss@example.com", None).await;
    let (r, user) = srv.login("boss@example.com", PASSWORD).await;
    assert_eq!(r.body["two_step"], "setup_required");
    let mut user = user.unwrap();
    let r = user.get("/api/v1/admin/overview").await;
    assert_eq!(r.status, 403);
    assert_eq!(r.body["error"]["code"], "two_step_setup_required");
    user.enable_two_step().await;
    let r = user.get("/api/v1/admin/overview").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["is_league_admin"], true);

    // Non-admins can't even tell the admin area exists.
    srv.verified_account("fan@example.com").await;
    let (_, fan) = srv.login("fan@example.com", PASSWORD).await;
    assert_eq!(fan.unwrap().get("/api/v1/admin/overview").await.status, 404);
}

#[tokio::test]
async fn bad_cookies_are_just_signed_out() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    for cookie in [
        "__Host-lba_session=abc",
        "__Host-lba_session=' OR 1=1 --",
        "other=1",
    ] {
        let r = srv
            .client
            .get(format!("{}/api/v1/me", srv.base))
            .header("cookie", cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status().as_u16(), 401, "{cookie}");
    }
}

#[tokio::test]
async fn one_code_sent_twenty_times_at_once_works_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "race@example.com";
    srv.verified_account(email).await;
    let (_, user) = srv.login(email, PASSWORD).await;
    let mut user = user.unwrap();
    user.enable_two_step().await;
    let secret = user.totp_secret.clone().unwrap();
    // Twenty half-logged-in sessions, all sending the same code together.
    let mut sessions = Vec::new();
    for _ in 0..20 {
        let (_, s) = srv.login(email, PASSWORD).await;
        let mut s = s.unwrap();
        s.totp_secret = Some(secret.clone());
        sessions.push(s);
    }
    let code = sessions[0].code(1);
    let tasks = sessions.iter_mut().map(|s| {
        let code = code.clone();
        async move {
            s.post("/api/v1/session/two-step", &json!({ "code": code }))
                .await
                .status
        }
    });
    let statuses = futures_join_all(tasks).await;
    assert_eq!(
        statuses.iter().filter(|s| **s == 200).count(),
        1,
        "{statuses:?}"
    );
}

#[tokio::test]
async fn one_reset_link_clicked_twenty_times_at_once_works_once() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let email = "click@example.com";
    srv.verified_account(email).await;
    srv.post(
        "/api/v1/accounts/password-reset",
        &json!({ "email": email, "turnstile_token": "t" }),
        key(),
    )
    .await;
    srv.drain_jobs().await;
    let token = srv.token_for(email, "/account/reset#");
    let tasks = (0..20).map(|i| {
        let body = json!({ "token": token, "password": format!("new passphrase number {i}") });
        let srv = &srv;
        async move {
            srv.post("/api/v1/accounts/password-reset/confirm", &body, key())
                .await
                .status
        }
    });
    let statuses = futures_join_all(tasks).await;
    assert_eq!(
        statuses.iter().filter(|s| **s == 200).count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses.iter().filter(|s| **s == 404).count(),
        19,
        "{statuses:?}"
    );
}

/// Runs futures together on this task (enough to make them race at the database).
async fn futures_join_all<F: std::future::Future>(
    futs: impl IntoIterator<Item = F>,
) -> Vec<F::Output> {
    let mut set = Vec::new();
    for f in futs {
        set.push(Box::pin(f));
    }
    let mut out: Vec<Option<F::Output>> = (0..set.len()).map(|_| None).collect();
    std::future::poll_fn(|cx| {
        let mut pending = false;
        for (i, f) in set.iter_mut().enumerate() {
            if out[i].is_none() {
                match f.as_mut().poll(cx) {
                    std::task::Poll::Ready(v) => out[i] = Some(v),
                    std::task::Poll::Pending => pending = true,
                }
            }
        }
        if pending {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    out.into_iter().map(Option::unwrap).collect()
}
