//! The admin area, end to end, plus the database's own second lock.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use domain::ids::TeamId;
use serde_json::{Value, json};
use uuid::Uuid;

async fn second_team(league: &mut User<'_>) -> String {
    let r = league
        .post("/api/v1/admin/teams", &json!({ "slug": "detroit-hoopers", "name": "Detroit Hoopers", "accent_hex": "#1d428a" }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    r.body["id"].as_str().unwrap().to_owned()
}

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        w,
        h,
        image::Rgb([200, 150, 20]),
    ));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test]
async fn team_admins_only_touch_their_own_team() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let hoopers = second_team(&mut league).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;

    let r = coach.get("/api/v1/admin/overview").await;
    assert_eq!(r.body["is_league_admin"], false);
    assert_eq!(r.body["teams"].as_array().unwrap().len(), 1);

    let own = coach
        .put(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}"),
            &json!({ "name": "Macomb Bomb Dogs", "accent_hex": "#c8102e" }),
        )
        .await;
    assert_eq!(own.status, 200, "{}", own.body);
    let other = coach
        .put(
            &format!("/api/v1/admin/teams/{hoopers}"),
            &json!({ "name": "Taken Over", "accent_hex": null }),
        )
        .await;
    assert_eq!(other.status, 404);
    let roster = coach
        .get(&format!(
            "/api/v1/admin/teams/{hoopers}/roster?program_id={PROGRAM}"
        ))
        .await;
    assert_eq!(roster.status, 404);
    // League-only work.
    assert_eq!(
        coach
            .post(
                "/api/v1/admin/teams",
                &json!({ "slug": "x", "name": "X", "accent_hex": null })
            )
            .await
            .status,
        403
    );
    assert_eq!(coach.get("/api/v1/admin/products").await.status, 403);
    assert_eq!(
        db.count("SELECT count(*) FROM teams WHERE name = 'Taken Over'")
            .await,
        0
    );
}

/// Even if the server's own permission check had a bug, the database refuses.
#[tokio::test]
async fn the_database_is_a_second_lock() {
    let db = TestDb::new().await;
    let pools = db.pools().await;
    let other = Uuid::now_v7();
    sqlx::query("INSERT INTO teams (id, slug, name) VALUES ($1, 'other-team', 'Other Team')")
        .bind(other)
        .execute(&db.owner)
        .await
        .unwrap();
    let bomb_dogs = Uuid::parse_str(BOMB_DOGS).unwrap();

    // A team admin's transaction can't change another team.
    let scope = db::admin::Scope {
        league: false,
        team_ids: vec![bomb_dogs],
        mfa: true,
    };
    let mut tx = db::admin::begin(&pools.write, &scope).await.unwrap();
    assert!(
        !db::admin::update_team(&mut tx, TeamId::from_uuid(other), "Hacked", None)
            .await
            .unwrap()
    );
    assert!(
        db::admin::update_team(
            &mut tx,
            TeamId::from_uuid(bomb_dogs),
            "Macomb Bomb Dogs",
            None
        )
        .await
        .unwrap()
    );
    tx.commit().await.unwrap();

    // Without the two-step flag, nothing at all.
    let no_mfa = db::admin::Scope {
        league: true,
        team_ids: vec![],
        mfa: false,
    };
    let mut tx = db::admin::begin(&pools.write, &no_mfa).await.unwrap();
    assert!(
        !db::admin::update_team(&mut tx, TeamId::from_uuid(bomb_dogs), "Hacked", None)
            .await
            .unwrap()
    );
    let err = db::admin::create_team(&mut tx, "sneaky", "Sneaky", None)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("row-level security"), "{err}");
    drop(tx);

    // A plain connection (no admin settings) can't write admin tables either.
    let changed = sqlx::query("UPDATE teams SET name = 'Hacked'")
        .execute(&pools.write)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(changed, 0);
    let changed = sqlx::query("DELETE FROM roster_entries")
        .execute(&pools.write)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(changed, 0);
    // Settings last one transaction only, so a reused connection is clean.
    let mut tx = db::admin::begin(
        &pools.write,
        &db::admin::Scope {
            league: true,
            team_ids: vec![],
            mfa: true,
        },
    )
    .await
    .unwrap();
    db::admin::update_team(&mut tx, TeamId::from_uuid(other), "Renamed", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for _ in 0..20 {
        let changed = sqlx::query("UPDATE teams SET name = 'Hacked'")
            .execute(&pools.write)
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(changed, 0);
    }
    // The read-only login can't write anything.
    assert!(
        sqlx::query("UPDATE teams SET name = 'Hacked'")
            .execute(&pools.read)
            .await
            .is_err()
    );
    assert_eq!(
        db.count("SELECT count(*) FROM teams WHERE name = 'Hacked'")
            .await,
        0
    );
}

#[tokio::test]
async fn ticket_caps_never_drop_below_tickets_sold() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let game = "01940000-0000-7000-8000-000000000030";
    let path = format!("/api/v1/admin/games/{game}/tickets");
    let r = coach
        .put(
            &path,
            &json!({ "capacity": 100, "max_per_order": 8, "price_cents": 1000 }),
        )
        .await;
    assert_eq!(
        (r.status, r.body["available"].as_i64()),
        (200, Some(100)),
        "{}",
        r.body
    );

    // 60 sold (sales arrive in Phase 4; simulated here).
    sqlx::query("UPDATE ticket_inventory SET available = 40")
        .execute(&db.owner)
        .await
        .unwrap();
    let r = coach
        .put(
            &path,
            &json!({ "capacity": 50, "max_per_order": 8, "price_cents": 1000 }),
        )
        .await;
    assert_eq!(r.status, 409);
    let r = coach
        .put(
            &path,
            &json!({ "capacity": 80, "max_per_order": 8, "price_cents": 1000 }),
        )
        .await;
    assert_eq!((r.status, r.body["available"].as_i64()), (200, Some(20)));
    let r = coach
        .put(
            &path,
            &json!({ "capacity": 80, "max_per_order": 81, "price_cents": 1000 }),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .put(
            &path,
            &json!({ "capacity": 80, "max_per_order": 8, "price_cents": -1 }),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .put(
            &format!("/api/v1/admin/games/{}/tickets", Uuid::now_v7()),
            &json!({ "capacity": 10, "max_per_order": 1, "price_cents": 0 }),
        )
        .await;
    assert_eq!(r.status, 404);
}

#[tokio::test]
async fn rosters_take_confirmed_players_who_accept() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;

    // Jordan signs up and confirms; Riley signs up but doesn't confirm.
    assert_eq!(
        srv.post("/api/v1/registrations", &adult("jordan@example.com"), key())
            .await
            .status,
        202
    );
    assert_eq!(
        srv.post("/api/v1/registrations", &adult("riley@example.com"), key())
            .await
            .status,
        202
    );
    srv.drain_jobs().await;
    let t = srv.token_for("jordan@example.com", "/confirm#");
    assert_eq!(
        srv.post(
            "/api/v1/registrations/confirm",
            &json!({ "token": t }),
            key()
        )
        .await
        .status,
        200
    );

    let pool = format!("/api/v1/admin/teams/{BOMB_DOGS}/free-agents?program_id={PROGRAM}");
    let r = coach.get(&pool).await;
    let agents = r.body["free_agents"].as_array().unwrap().clone();
    assert_eq!(agents.len(), 1, "{}", r.body);
    assert!(
        agents[0].get("email").is_none(),
        "the pool shows names only"
    );
    let confirmed = agents[0]["registration_id"].as_str().unwrap().to_owned();
    let unconfirmed: Uuid =
        sqlx::query_scalar("SELECT id FROM registrations WHERE email = 'riley@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();

    let offers = format!("/api/v1/admin/teams/{BOMB_DOGS}/offers");
    let r = coach
        .post(
            &offers,
            &json!({ "registration_id": unconfirmed, "jersey_number": 4 }),
        )
        .await;
    assert_eq!(r.status, 404);
    let r = coach
        .post(
            &offers,
            &json!({ "registration_id": confirmed, "jersey_number": 23 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let offer = r.body["id"].as_str().unwrap().to_owned();
    let r = coach
        .post(
            &offers,
            &json!({ "registration_id": confirmed, "jersey_number": 24 }),
        )
        .await;
    assert_eq!(r.status, 409, "one open offer per team");
    assert_eq!(
        db.count("SELECT count(*) FROM roster_entries").await,
        0,
        "not on the team yet"
    );

    srv.verified_account("jordan@example.com").await;
    let (_, player) = srv.login("jordan@example.com", PASSWORD).await;
    let mut player = player.unwrap();
    let r = player
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let entry = r.body["roster_entry_id"].as_str().unwrap().to_owned();

    let path = format!("/api/v1/admin/teams/{BOMB_DOGS}/roster?program_id={PROGRAM}");
    let r = coach.get(&path).await;
    assert_eq!(
        r.body["players"][0]["email"], "jordan@example.com",
        "own roster shows contacts"
    );
    assert_eq!(r.body["players"][0]["jersey_number"], 23);
    assert_eq!(
        coach
            .delete(&format!("/api/v1/admin/roster/{entry}"))
            .await
            .status,
        204
    );
    assert_eq!(
        coach
            .delete(&format!("/api/v1/admin/roster/{entry}"))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn forms_need_a_fresh_code_and_new_versions_must_be_signed() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let form = json!({ "kind": "waiver", "title": "Player waiver (2027)", "body_text": "The real waiver text.\n\nSecond paragraph." });

    // The code is older than 15 minutes: ask again.
    sqlx::query("UPDATE sessions SET mfa_verified_at = now() - interval '20 minutes'")
        .execute(&db.owner)
        .await
        .unwrap();
    let r = league.post("/api/v1/admin/documents", &form).await;
    assert_eq!(r.status, 403);
    assert_eq!(r.body["error"]["code"], "two_step_again");
    db.forget_used_codes().await;
    let code = league.code(0);
    assert_eq!(
        league
            .post("/api/v1/session/two-step", &json!({ "code": code }))
            .await
            .status,
        200
    );
    let r = league.post("/api/v1/admin/documents", &form).await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["version"], 2);
    let new_waiver = r.body["id"].as_str().unwrap().to_owned();

    // Signing the old version is refused now; the new one works.
    let r = srv
        .post("/api/v1/registrations", &adult("p@example.com"), key())
        .await;
    assert_eq!(r.status, 422);
    let mut body = adult("p@example.com");
    body["signature"]["document_ids"] = json!([new_waiver, CONDUCT]);
    assert_eq!(
        srv.post("/api/v1/registrations", &body, key()).await.status,
        202
    );
    // The old version is kept exactly, because people signed it.
    assert_eq!(
        db.count("SELECT count(*) FROM documents WHERE kind = 'waiver'")
            .await,
        2
    );
}

#[tokio::test]
async fn granting_and_removing_admins() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    srv.verified_account("helper@example.com").await;

    let r = league
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "ghost@example.com", "role": "league_admin", "team_id": null }),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = league
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "helper@example.com", "role": "team_admin", "team_id": null }),
        )
        .await;
    assert_eq!(r.status, 422, "team admins need a team");
    let r = league
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "helper@example.com", "role": "team_admin", "team_id": BOMB_DOGS }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let r = league
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "helper@example.com", "role": "team_admin", "team_id": BOMB_DOGS }),
        )
        .await;
    assert_eq!(r.body["changed"], false);

    let list = league.get("/api/v1/admin/admins").await;
    let rows = list.body["admins"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let own_role = rows
        .iter()
        .find(|a| a["email"] == "league@example.com")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let helper_role = rows
        .iter()
        .find(|a| a["email"] == "helper@example.com")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The last league admin can't be removed.
    let r = league
        .delete(&format!("/api/v1/admin/admins/{own_role}"))
        .await;
    assert_eq!(r.status, 409);
    assert_eq!(
        league
            .delete(&format!("/api/v1/admin/admins/{helper_role}"))
            .await
            .status,
        204
    );
    assert_eq!(db.count("SELECT count(*) FROM account_roles").await, 1);
    assert!(
        db.count(
            "SELECT count(*) FROM audit_events WHERE action IN ('role.granted', 'role.revoked')"
        )
        .await
            >= 3
    );
}

#[tokio::test]
async fn photos_are_checked_and_cleaned() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let upload =
        format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=Team%20photo%20at%20practice");

    let r = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(png(2400, 1200)),
            "image/png",
            &[],
        )
        .await;
    // Saved and answered straight away; nothing is public until it's processed.
    assert_eq!(db.count("SELECT count(*) FROM photos").await, 0);
    let done = processed(&srv, &mut coach, &r).await;
    assert_eq!(done["status"], "ready", "{done}");
    assert_eq!(
        (done["width"].as_i64(), done["height"].as_i64()),
        (Some(1600), Some(800))
    );
    let url = done["url"].as_str().unwrap().to_owned();
    let photo_id = done["result_id"].as_str().unwrap().to_owned();
    let file = srv
        .client
        .get(format!("{}{}", srv.base, url))
        .send()
        .await
        .unwrap();
    assert_eq!(file.headers()["content-type"], "image/jpeg");
    assert_eq!(file.headers()["x-content-type-options"], "nosniff");
    // Short, so a photo that is taken down stops opening soon.
    assert_eq!(file.headers()["cache-control"], "public, max-age=3600");
    assert!(
        file.bytes().await.unwrap().starts_with(&[0xFF, 0xD8, 0xFF]),
        "always saved as a new JPEG"
    );

    let (public, _) = srv.get("/api/v1/teams/macomb-bomb-dogs/photos").await;
    assert_eq!(
        public.body["photos"][0]["alt_text"],
        "Team photo at practice"
    );

    // Not a photo, lying about its type, wrong content type, too big.
    let r = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(b"<svg onload=alert(1)>".to_vec()),
            "image/png",
            &[],
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(png(10, 10)),
            "image/jpeg",
            &[],
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(png(10, 10)),
            "text/html",
            &[],
        )
        .await;
    assert_eq!(r.status, 415);
    let r = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(vec![0u8; 11 * 1024 * 1024]),
            "image/png",
            &[],
        )
        .await;
    assert_eq!(r.status, 413);
    let no_alt = format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=");
    assert_eq!(
        coach
            .send_with(
                reqwest::Method::POST,
                &no_alt,
                Some(png(10, 10)),
                "image/png",
                &[]
            )
            .await
            .status,
        422
    );
    // Paths can't be smuggled in as file names.
    let (r, _) = srv.get("/media/..%2F..%2Fetc%2Fpasswd").await;
    assert_eq!(r.status, 404);
    assert_eq!(db.count("SELECT count(*) FROM photos").await, 1);

    assert_eq!(
        coach
            .delete(&format!("/api/v1/admin/photos/{photo_id}"))
            .await
            .status,
        204
    );
    let (r, _) = srv.get(&url).await;
    assert_eq!(r.status, 404);
}

#[tokio::test]
async fn program_spots_and_products() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let program = |capacity: Value| {
        json!({
            "kind": null, "slug": null, "name": "Spring 2027 season", "status": "open",
            "starts_on": "2027-04-05", "registration_opens_at": "2026-12-01T00:00:00Z",
            "registration_closes_at": "2027-03-30T00:00:00Z", "fee_cents": 0, "capacity": capacity
        })
    };
    // 20 spots taken.
    sqlx::query("UPDATE programs SET spots_left = 100")
        .execute(&db.owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO registrations (id, program_id, status, email, full_name, phone, date_of_birth, is_minor, emergency_name, emergency_phone, fee_cents, expires_at) VALUES ($1, $2, 'unconfirmed', 'x@example.com', 'X Y', '+15865550123', '1990-01-01', false, 'Z', '+15865550124', 0, now() + interval '1 day')")
        .bind(Uuid::now_v7())
        .bind(Uuid::parse_str(PROGRAM).unwrap())
        .execute(&db.owner)
        .await
        .unwrap();
    let path = format!("/api/v1/admin/programs/{PROGRAM}");
    assert_eq!(league.put(&path, &program(json!(10))).await.status, 409);
    assert_eq!(
        league.put(&path, &program(Value::Null)).await.status,
        409,
        "can't drop the limit after sign-ups"
    );
    assert_eq!(league.put(&path, &program(json!(50))).await.status, 200);
    assert_eq!(
        db.count("SELECT spots_left::bigint FROM programs").await,
        30
    );

    let product = json!({ "slug": "home-jersey", "name": "Home jersey", "description": "Black and gold.", "price_cents": 4500, "active": true, "stock": 40 });
    assert_eq!(
        league.post("/api/v1/admin/products", &product).await.status,
        201
    );
    assert_eq!(
        league.post("/api/v1/admin/products", &product).await.status,
        409,
        "slug taken"
    );
    let mut bad = product.clone();
    bad["slug"] = json!("Bad Slug!");
    bad["price_cents"] = json!(-5);
    let r = league.post("/api/v1/admin/products", &bad).await;
    assert_eq!(r.status, 422);
    assert_eq!(r.body["error"]["fields"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn creating_twice_with_one_key_makes_one_game() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let league = admin_user(&srv, &db, "league@example.com", None).await;
    let body = json!({ "program_id": PROGRAM, "home_team_id": BOMB_DOGS, "away_team_id": null, "starts_at": "2027-05-01T23:00:00Z", "venue": "Macomb Sports Center" });
    let idem = key().to_string();
    let mut statuses = Vec::new();
    for _ in 0..3 {
        let r = srv
            .client
            .post(format!("{}/api/v1/admin/games", srv.base))
            .header("origin", ORIGIN)
            .header("cookie", &league.cookie)
            .header("x-csrf-token", &league.csrf)
            .header("idempotency-key", &idem)
            .json(&body)
            .send()
            .await
            .unwrap();
        statuses.push(r.status().as_u16());
    }
    assert_eq!(statuses, vec![201, 201, 201]);
    assert_eq!(
        db.count("SELECT count(*) FROM games WHERE venue = 'Macomb Sports Center'")
            .await,
        1
    );
}
