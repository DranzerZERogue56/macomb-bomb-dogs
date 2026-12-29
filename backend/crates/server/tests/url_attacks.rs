//! Every URL attack from Ben's checklist, tried against the real server.
//! IDOR, forced browsing, path traversal, parameter tampering, injection,
//! open redirect / link poisoning, and SSRF.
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

fn png() -> Vec<u8> {
    let img =
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(40, 30, image::Rgb([1, 2, 3])));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// IDOR: changing an ID in the address to reach another team's things.
#[tokio::test]
async fn idor_other_teams_things_cant_be_touched() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let r = league
        .post(
            "/api/v1/admin/teams",
            &json!({ "slug": "detroit-hoopers", "name": "Detroit Hoopers", "accent_hex": null }),
        )
        .await;
    let hoopers = r.body["id"].as_str().unwrap().to_owned();

    // The league sets up a game, a photo and a player for the Hoopers.
    let r = league
        .post("/api/v1/admin/games", &json!({ "program_id": PROGRAM, "home_team_id": hoopers, "away_team_id": null, "starts_at": "2027-05-01T23:00:00Z", "venue": "Hoopers Gym" }))
        .await;
    let game = r.body["id"].as_str().unwrap().to_owned();
    let r = league
        .send_with(
            reqwest::Method::POST,
            &format!("/api/v1/admin/teams/{hoopers}/photos?alt_text=Hoopers"),
            Some(png()),
            "image/png",
            &[],
        )
        .await;
    let photo = processed(&srv, &mut league, &r).await["result_id"]
        .as_str()
        .unwrap()
        .to_owned();
    srv.post("/api/v1/registrations", &adult("jordan@example.com"), key())
        .await;
    srv.drain_jobs().await;
    let t = srv.token_for("jordan@example.com", "/confirm#");
    srv.post(
        "/api/v1/registrations/confirm",
        &json!({ "token": t }),
        key(),
    )
    .await;
    let reg: Uuid = sqlx::query_scalar("SELECT id FROM registrations")
        .fetch_one(&db.owner)
        .await
        .unwrap();
    // Players join only by accepting an offer; put one on the Hoopers directly.
    let r = league
        .post(
            &format!("/api/v1/admin/teams/{hoopers}/offers"),
            &json!({ "registration_id": reg, "jersey_number": 7 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    srv.verified_account("jordan@example.com").await;
    let (_, player) = srv.login("jordan@example.com", PASSWORD).await;
    let mut player = player.unwrap();
    let offer = r.body["id"].as_str().unwrap().to_owned();
    let r = player
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let entry = r.body["roster_entry_id"].as_str().unwrap().to_owned();

    // The Bomb Dogs' admin swaps in the Hoopers' IDs.
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let game_body = json!({ "away_team_id": null, "starts_at": "2027-05-01T23:00:00Z", "venue": "Moved", "status": "cancelled", "home_score": null, "away_score": null });
    let attempts = [
        coach.put(&format!("/api/v1/admin/games/{game}"), &game_body).await.status,
        coach.put(&format!("/api/v1/admin/games/{game}/tickets"), &json!({ "capacity": 1, "max_per_order": 1, "price_cents": 0 })).await.status,
        coach.delete(&format!("/api/v1/admin/roster/{entry}")).await.status,
        coach.delete(&format!("/api/v1/admin/photos/{photo}")).await.status,
        coach.get(&format!("/api/v1/admin/teams/{hoopers}/roster?program_id={PROGRAM}")).await.status,
        coach.put(&format!("/api/v1/admin/teams/{hoopers}"), &json!({ "name": "Owned", "accent_hex": null })).await.status,
        coach.post(&format!("/api/v1/admin/teams/{hoopers}/offers"), &json!({ "registration_id": reg, "jersey_number": 1 })).await.status,
        coach.send_with(reqwest::Method::POST, &format!("/api/v1/admin/teams/{hoopers}/photos?alt_text=x"), Some(png()), "image/png", &[]).await.status,
        coach.post("/api/v1/admin/games", &json!({ "program_id": PROGRAM, "home_team_id": hoopers, "away_team_id": null, "starts_at": "2027-05-02T23:00:00Z", "venue": "x" })).await.status,
    ];
    // Game changes are league-only and tickets are the home team's, so those
    // three say 403 (the games themselves are public).
    assert_eq!(attempts[0], 403, "{attempts:?}");
    assert_eq!(attempts[8], 403, "{attempts:?}");
    assert_eq!(attempts[1], 403, "{attempts:?}");
    assert!(attempts[2..8].iter().all(|s| *s == 404), "{attempts:?}");
    // Nothing changed.
    assert_eq!(
        db.count("SELECT count(*) FROM games WHERE venue = 'Hoopers Gym' AND status = 'scheduled'")
            .await,
        1
    );
    assert_eq!(db.count("SELECT count(*) FROM ticket_inventory").await, 0);
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 1);
    assert_eq!(db.count("SELECT count(*) FROM photos").await, 1);
    assert_eq!(
        db.count("SELECT count(*) FROM teams WHERE name = 'Owned'")
            .await,
        0
    );
    // The game list only shows the coach's own games.
    let list = coach.get("/api/v1/admin/games").await;
    assert!(
        list.body["games"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| g["home_team_id"] == BOMB_DOGS || g["away_team_id"] == BOMB_DOGS)
    );
}

/// Forced browsing: guessing hidden addresses.
#[tokio::test]
async fn forced_browsing_finds_nothing() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    for path in [
        "/admin",
        "/backup.zip",
        "/.env",
        "/.git/config",
        "/api/v1/admin",
        "/api/v1/debug",
        "/api/v2/teams",
        "/media/",
        "/target/debug/lba-server",
    ] {
        let (r, _) = srv.get(path).await;
        assert_eq!(r.status, 404, "{path}");
    }
    // Admin data needs a login; a logged-in non-admin can't tell it exists.
    let (r, _) = srv.get("/api/v1/admin/overview").await;
    assert_eq!(r.status, 401);
    srv.verified_account("fan@example.com").await;
    let (_, fan) = srv.login("fan@example.com", PASSWORD).await;
    let mut fan = fan.unwrap();
    for path in [
        "/api/v1/admin/overview",
        "/api/v1/admin/games",
        "/api/v1/admin/admins",
        "/api/v1/admin/products",
    ] {
        assert_eq!(fan.get(path).await.status, 404, "{path}");
    }
}

/// Path traversal: `../` and its disguises in the photo address.
#[tokio::test]
async fn path_traversal_is_refused() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    for path in [
        "/media/..%2F..%2Fetc%2Fpasswd",
        "/media/%2e%2e%2f%2e%2e%2fetc%2fpasswd",
        "/media/..%5C..%5Cwindows%5Cwin.ini",
        "/media/....%2F%2F....%2F%2Fetc%2Fpasswd",
        "/media/%2Fetc%2Fpasswd",
        "/media/0123456789abcdef0123456789abcdef.jpg%00.png",
        "/media/0123456789abcdef0123456789abcdef.jpg",
    ] {
        let (r, _) = srv.get(path).await;
        assert_eq!(r.status, 404, "{path}");
    }
}

/// Parameter tampering: extra or changed fields the server must not trust.
#[tokio::test]
async fn tampered_fields_are_refused() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;

    // Sign-ups can't set their own fee, status, age group or spot.
    for (field, value) in [
        ("fee_cents", json!(0)),
        ("status", json!("confirmed")),
        ("is_minor", json!(false)),
        ("took_spot", json!(true)),
        ("person_id", json!(Uuid::now_v7())),
    ] {
        let mut body = adult("t@example.com");
        body[field] = value;
        let r = srv.post("/api/v1/registrations", &body, key()).await;
        assert_eq!(r.status, 422, "{field}");
    }
    let mut body = adult("t@example.com");
    body["player"]["role"] = json!("league_admin");
    assert_eq!(
        srv.post("/api/v1/registrations", &body, key()).await.status,
        422
    );
    assert_eq!(db.count("SELECT count(*) FROM registrations").await, 0);

    // Logging in can't ask for a role or skip the two-step check.
    srv.verified_account("t@example.com").await;
    let r = srv
        .post_raw(
            "/api/v1/session",
            &json!({ "email": "t@example.com", "password": PASSWORD, "role": "league_admin" })
                .to_string(),
            &[("origin", ORIGIN), ("content-type", "application/json")],
        )
        .await;
    assert_eq!(r.status, 422);
    let r = srv
        .post_raw(
            "/api/v1/session",
            &json!({ "email": "t@example.com", "password": PASSWORD, "two_step": "none" })
                .to_string(),
            &[("origin", ORIGIN), ("content-type", "application/json")],
        )
        .await;
    assert_eq!(r.status, 422);

    // A team admin can't make themselves league admin, or invent a role.
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let r = coach
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "coach@example.com", "role": "league_admin", "team_id": null }),
        )
        .await;
    assert_eq!(r.status, 403);
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let r = league
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "t@example.com", "role": "superuser", "team_id": null }),
        )
        .await;
    assert_eq!(r.status, 422);
    assert_eq!(db.count("SELECT count(*) FROM account_roles").await, 2);

    // Numbers out of range, or the wrong type.
    let game = "01940000-0000-7000-8000-000000000030";
    for body in [
        json!({ "capacity": -1, "max_per_order": 1, "price_cents": 0 }),
        json!({ "capacity": 10, "max_per_order": 1, "price_cents": -500 }),
        json!({ "capacity": "10", "max_per_order": 1, "price_cents": 0 }),
        json!({ "capacity": 1e12, "max_per_order": 1, "price_cents": 0 }),
        json!({ "capacity": 10, "max_per_order": 1, "price_cents": 0, "available": 99999 }),
    ] {
        let r = coach
            .put(&format!("/api/v1/admin/games/{game}/tickets"), &body)
            .await;
        assert_eq!(r.status, 422, "{body}");
    }
    // Unknown address settings are refused, not ignored.
    let (r, _) = srv
        .get("/api/v1/games?program=spring-2027&admin=true")
        .await;
    assert_eq!(r.status, 422);
}

/// Injection: SQL and script text in every kind of input.
#[tokio::test]
async fn injection_is_harmless() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let sql = "Robert'); DROP TABLE teams;--";

    let mut body = adult("i@example.com");
    body["player"]["full_name"] = json!(sql);
    let r = srv.post("/api/v1/registrations", &body, key()).await;
    assert_eq!(r.status, 422);
    assert!(
        !r.body.to_string().contains("DROP"),
        "replies never repeat what was sent"
    );

    for email in ["' OR '1'='1", "a@b.co' --", "x@y.com;DELETE FROM accounts"] {
        let r = srv
            .post(
                "/api/v1/accounts",
                &json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" }),
                key(),
            )
            .await;
        assert_eq!(r.status, 422, "{email}");
        assert_eq!(srv.login(email, PASSWORD).await.0.status, 403);
    }
    let (r, _) = srv.get("/api/v1/games?program=%27%20OR%201%3D1--").await;
    assert_eq!(r.status, 422);
    let (r, _) = srv.get("/api/v1/programs/1%20OR%201=1/documents").await;
    assert_eq!(r.status, 404);

    // Script text is stored as plain text and never served as a page.
    let xss = "<script>alert(document.cookie)</script>";
    let r = srv
        .post("/api/v1/contact", &json!({ "full_name": "Pat Lane", "email": "p@example.com", "subject": xss, "message": xss, "turnstile_token": "t" }), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    let stored: String = sqlx::query_scalar("SELECT body FROM contact_messages")
        .fetch_one(&db.owner)
        .await
        .unwrap();
    assert_eq!(stored, xss);
    let res = srv
        .client
        .get(format!("{}/api/v1/games?program=%3Cscript%3E", srv.base))
        .send()
        .await
        .unwrap();
    assert_eq!(res.headers()["content-type"], "application/json");
    assert!(
        res.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("default-src 'none'")
    );
    assert!(!res.text().await.unwrap().contains("<script>"));

    assert_eq!(
        db.count("SELECT count(*) FROM teams").await,
        6,
        "tables still there"
    );
}

/// Open redirect and link poisoning: emailed links always point at our own
/// site, whatever the request claims its address is. No route redirects.
#[tokio::test]
async fn emailed_links_cant_be_pointed_elsewhere() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    srv.verified_account("v@example.com").await;
    let r = srv
        .client
        .post(format!("{}/api/v1/accounts/password-reset", srv.base))
        .header("origin", ORIGIN)
        .header("host", "evil.example")
        .header("x-forwarded-host", "evil.example")
        .header("forwarded", "host=evil.example")
        .json(&json!({ "email": "v@example.com", "turnstile_token": "t" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status().as_u16(), 202);
    assert!(r.headers().get("location").is_none());
    srv.drain_jobs().await;
    let reset = {
        let mail = srv.mail.lock().unwrap();
        mail.iter()
            .rev()
            .find(|m| m.to == "v@example.com")
            .unwrap()
            .body
            .clone()
    };
    assert!(
        reset.contains(&format!("{ORIGIN}/account/reset#")),
        "{}",
        reset
    );
    assert!(!reset.contains("evil"));
    // Tokens travel after `#`, so they never reach server logs or other sites.
    assert!(!reset.contains("?token="));

    // Saves from another site are refused outright.
    let r = srv
        .post_raw(
            "/api/v1/session",
            &json!({ "email": "v@example.com", "password": PASSWORD }).to_string(),
            &[
                ("origin", "https://lba.test.evil.example"),
                ("content-type", "application/json"),
            ],
        )
        .await;
    assert_eq!(r.status, 403);
    let r = srv
        .post_raw(
            "/api/v1/session",
            &json!({ "email": "v@example.com", "password": PASSWORD }).to_string(),
            &[
                ("origin", "http://lba.test@evil.example"),
                ("content-type", "application/json"),
            ],
        )
        .await;
    assert_eq!(r.status, 403);
}

/// SSRF: no route takes a URL to fetch. A URL sent as a "photo" is just bad bytes.
#[tokio::test]
async fn urls_are_never_fetched() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    for url in [
        "http://169.254.169.254/latest/meta-data/",
        "file:///etc/passwd",
        "http://localhost:5432/",
    ] {
        let r = coach
            .send_with(
                reqwest::Method::POST,
                &format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=x"),
                Some(url.as_bytes().to_vec()),
                "image/png",
                &[],
            )
            .await;
        assert_eq!(r.status, 422, "{url}");
    }
    // Lookalike-letter emails (homograph attack) are refused: only plain ASCII.
    let r = srv
        .post(
            "/api/v1/accounts",
            &json!({ "email": "league@lb\u{0430}.org", "password": PASSWORD, "turnstile_token": "t" }),
            key(),
        )
        .await;
    assert_eq!(r.status, 422);
}
