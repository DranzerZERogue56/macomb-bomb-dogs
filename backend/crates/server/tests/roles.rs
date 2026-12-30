//! Who can do what, set in stone (design §13o):
//! IT admin > league admin > team admin, and a team admin stays inside
//! their own team.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;

use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";
const GARY: &str = "01940000-0000-7000-8000-000000000003";

async fn role_id(user: &mut User<'_>, email: &str, role: &str) -> String {
    let r = user.get("/api/v1/admin/admins").await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body["admins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["email"] == email && a["role"] == role)
        .unwrap_or_else(|| panic!("{email} has no {role} role: {}", r.body))["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn nobody_in_the_website_can_remove_the_it_admin() {
    let db = TestDb::new().await;
    let srv = server(&db, "roles-it").await;
    srv.verified_account("it@lba.test").await;
    db.grant_it("it@lba.test").await;
    let (_, it) = srv.login("it@lba.test", PASSWORD).await;
    let mut it = it.unwrap();
    it.enable_two_step().await;
    let mut boss = admin_user(&srv, &db, "boss@lba.test", None).await;
    srv.verified_account("other@lba.test").await;

    let o = it.get("/api/v1/admin/overview").await;
    assert_eq!(o.body["is_it_admin"], true, "{}", o.body);
    assert_eq!(o.body["is_league_admin"], true);
    let o = boss.get("/api/v1/admin/overview").await;
    assert_eq!(o.body["is_it_admin"], false);

    // The list says who the IT admin is.
    let list = boss.get("/api/v1/admin/admins").await;
    let it_row = list.body["admins"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["email"] == "it@lba.test")
        .unwrap()
        .clone();
    assert_eq!(it_row["it_admin"], true);

    // The league owner can't take away the IT admin's access.
    let id = role_id(&mut boss, "it@lba.test", "league_admin").await;
    let r = boss.delete(&format!("/api/v1/admin/admins/{id}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    // Nor can the IT admin by mistake, from the website.
    let r = it.delete(&format!("/api/v1/admin/admins/{id}")).await;
    assert_eq!(r.status, 403, "{}", r.body);
    assert_eq!(
        db.count("SELECT count(*) FROM account_roles r JOIN accounts a ON a.id = r.account_id WHERE a.email = 'it@lba.test' AND r.role = 'league_admin'").await,
        1
    );

    // A team role given to the IT admin: only the IT admin can drop it.
    let r = boss
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "it@lba.test", "role": "team_admin", "team_id": BOMB_DOGS }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let team_role = role_id(&mut boss, "it@lba.test", "team_admin").await;
    let r = boss
        .delete(&format!("/api/v1/admin/admins/{team_role}"))
        .await;
    assert_eq!(r.status, 403, "{}", r.body);
    let r = it
        .delete(&format!("/api/v1/admin/admins/{team_role}"))
        .await;
    assert_eq!(r.status, 204, "{}", r.body);

    // League admins still run everything else: add and remove league admins.
    let r = boss
        .post(
            "/api/v1/admin/admins",
            &json!({ "email": "other@lba.test", "role": "league_admin", "team_id": null }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let other = role_id(&mut boss, "other@lba.test", "league_admin").await;
    let r = boss.delete(&format!("/api/v1/admin/admins/{other}")).await;
    assert_eq!(r.status, 204, "{}", r.body);
    // And the IT admin can remove the league owner if ever needed.
    let boss_role = role_id(&mut it, "boss@lba.test", "league_admin").await;
    let r = it
        .delete(&format!("/api/v1/admin/admins/{boss_role}"))
        .await;
    assert_eq!(r.status, 204, "{}", r.body);
}

#[tokio::test]
async fn the_database_refuses_too() {
    let db = TestDb::new().await;
    let srv = server(&db, "roles-db").await;
    srv.verified_account("it@lba.test").await;
    db.grant_it("it@lba.test").await;
    let role: Uuid = sqlx::query_scalar(
        "SELECT r.id FROM account_roles r JOIN accounts a ON a.id = r.account_id
         WHERE a.email = 'it@lba.test' AND r.role = 'league_admin'",
    )
    .fetch_one(&db.owner)
    .await
    .unwrap();
    let pools = db.pools().await;
    let scope = db::admin::Scope {
        league: true,
        team_ids: vec![],
        mfa: true,
    };

    // Even a league admin's own database session can't remove or change it.
    let mut tx = db::admin::begin(&pools.write, &scope).await.unwrap();
    let e = db::admin::revoke_role(&mut tx, role).await.unwrap_err();
    assert!(e.to_string().contains("IT admin"), "{e}");
    drop(tx);
    let mut tx = db::admin::begin(&pools.write, &scope).await.unwrap();
    let e = sqlx::query(
        "UPDATE account_roles SET role = 'team_admin', team_id = $2::uuid WHERE id = $1",
    )
    .bind(role)
    .bind(BOMB_DOGS)
    .execute(&mut *tx)
    .await
    .unwrap_err();
    assert!(
        e.to_string().contains("IT admin") || e.to_string().contains("permission"),
        "{e}"
    );
    drop(tx);
    // The website's login can't make or unmake IT admins at all.
    let e = sqlx::query("DELETE FROM it_admins")
        .execute(&pools.write)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("permission"), "{e}");
    let e = sqlx::query("INSERT INTO it_admins (account_id) SELECT id FROM accounts LIMIT 1")
        .execute(&pools.write)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("permission"), "{e}");

    // The server command line (the owner login) still can.
    sqlx::query("DELETE FROM it_admins")
        .execute(&db.owner)
        .await
        .unwrap();
    sqlx::query("DELETE FROM account_roles WHERE id = $1")
        .bind(role)
        .execute(&db.owner)
        .await
        .unwrap();
}

async fn falcons_player(db: &TestDb) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, 'falcon@lba.test', 'Fay Falcon', '+15865550123', '1990-05-01', now())",
    )
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    let entry = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number)
         VALUES ($1, $2::uuid, $3::uuid, $4, 9)",
    )
    .bind(entry)
    .bind(FALCONS)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    entry
}

/// Falcons vs Gary: a game the Bomb Dogs coach has nothing to do with.
async fn other_game(db: &TestDb, status: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue, status, period)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() - interval '1 day', 'Gym', $5::game_status, 4)",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(FALCONS)
    .bind(GARY)
    .bind(status)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn a_coach_stays_inside_their_own_team() {
    let db = TestDb::new().await;
    let srv = server(&db, "roles-coach").await;
    let mut coach = admin_user(&srv, &db, "coach@lba.test", Some("macomb-bomb-dogs")).await;
    let entry = falcons_player(&db).await;
    let game = other_game(&db, "final").await;
    let account: Uuid =
        sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'coach@lba.test'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let video = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO videos (id, team_id, kind, youtube_id, title, added_by)
         VALUES ($1, $2::uuid, 'clip', 'dQw4w9WgXcQ', 'Falcons dunks', $3)",
    )
    .bind(video)
    .bind(FALCONS)
    .bind(account)
    .execute(&db.owner)
    .await
    .unwrap();
    let photo = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO photos (id, team_id, storage_key, width, height, bytes, alt_text, uploaded_by)
         VALUES ($1, $2::uuid, '0123456789abcdef0123456789abcdef.jpg', 10, 10, 10, 'Falcons', $3)",
    )
    .bind(photo)
    .bind(FALCONS)
    .bind(account)
    .execute(&db.owner)
    .await
    .unwrap();
    let before = db.count("SELECT (SELECT count(*) FROM roster_entries) + (SELECT count(*) FROM videos) + (SELECT count(*) FROM photos) + (SELECT count(*) FROM games) + (SELECT count(*) FROM account_roles) + (SELECT count(*) FROM teams)").await;

    // League-only work: refused outright.
    let empty = json!({});
    let league_only: Vec<(&str, String)> = vec![
        ("POST", "/api/v1/admin/teams".into()),
        ("POST", "/api/v1/admin/games".into()),
        ("PUT", format!("/api/v1/admin/games/{game}")),
        ("POST", format!("/api/v1/admin/games/{game}/corrections")),
        ("GET", "/api/v1/admin/products".into()),
        ("POST", "/api/v1/admin/products".into()),
        ("GET", "/api/v1/admin/programs".into()),
        ("POST", "/api/v1/admin/programs".into()),
        ("GET", "/api/v1/admin/documents".into()),
        ("POST", "/api/v1/admin/documents".into()),
        ("GET", "/api/v1/admin/admins".into()),
        ("POST", "/api/v1/admin/admins".into()),
        ("GET", "/api/v1/admin/orders".into()),
        ("POST", "/api/v1/admin/schedule/preview".into()),
        ("POST", "/api/v1/admin/schedule/games".into()),
        ("POST", "/api/v1/admin/schedule/postpone".into()),
        (
            "POST",
            format!("/api/v1/admin/schedule/proposals/{}", Uuid::now_v7()),
        ),
        (
            "POST",
            format!("/api/v1/admin/scores/fix-requests/{}", Uuid::now_v7()),
        ),
        (
            "POST",
            format!("/api/v1/admin/schedule/requests/{}", Uuid::now_v7()),
        ),
    ];
    for (method, path) in &league_only {
        let r = call(&mut coach, method, path, &empty).await;
        assert_eq!(r.status, 403, "{method} {path}: {}", r.body);
    }

    // Another team's things: looks like they don't exist.
    let other_team: Vec<(&str, String, Value)> = vec![
        (
            "PUT",
            format!("/api/v1/admin/teams/{FALCONS}"),
            json!({ "name": "Taken", "accent_hex": "#000000" }),
        ),
        (
            "GET",
            format!("/api/v1/admin/teams/{FALCONS}/roster"),
            empty.clone(),
        ),
        (
            "GET",
            format!("/api/v1/admin/teams/{FALCONS}/free-agents"),
            empty.clone(),
        ),
        (
            "POST",
            format!("/api/v1/admin/teams/{FALCONS}/walk-ons"),
            empty.clone(),
        ),
        (
            "GET",
            format!("/api/v1/admin/teams/{FALCONS}/moves"),
            empty.clone(),
        ),
        (
            "GET",
            format!("/api/v1/admin/teams/{FALCONS}/offers"),
            empty.clone(),
        ),
        (
            "POST",
            format!("/api/v1/admin/teams/{FALCONS}/notes"),
            json!({ "body": "hi" }),
        ),
        (
            "POST",
            format!("/api/v1/admin/teams/{FALCONS}/videos"),
            json!({ "url": "https://youtu.be/dQw4w9WgXcQ", "title": "x", "kind": "clip" }),
        ),
        (
            "POST",
            format!("/api/v1/admin/teams/{FALCONS}/game-proposals"),
            empty.clone(),
        ),
        (
            "DELETE",
            format!("/api/v1/admin/roster/{entry}"),
            empty.clone(),
        ),
        (
            "PUT",
            format!("/api/v1/admin/roster/{entry}"),
            json!({ "jersey_number": 1 }),
        ),
        (
            "DELETE",
            format!("/api/v1/admin/videos/{video}"),
            empty.clone(),
        ),
        (
            "DELETE",
            format!("/api/v1/admin/photos/{photo}"),
            empty.clone(),
        ),
        (
            "GET",
            format!("/api/v1/admin/games/{game}/history"),
            empty.clone(),
        ),
        (
            "GET",
            format!("/api/v1/admin/games/{game}/scorekeepers"),
            empty.clone(),
        ),
        (
            "PUT",
            format!("/api/v1/admin/games/{game}/tickets"),
            json!({ "capacity": 10, "max_per_order": 2, "price_cents": 0 }),
        ),
        (
            "POST",
            format!("/api/v1/admin/games/{game}/fix-requests"),
            json!({ "basket_id": null, "remove": false, "team_id": FALCONS, "roster_id": null, "points": 2, "period": 1, "reason": "missed" }),
        ),
    ];
    for (method, path, body) in &other_team {
        let r = call(&mut coach, method, path, body).await;
        assert!(
            r.status == 404 || r.status == 403,
            "{method} {path}: {} {}",
            r.status,
            r.body
        );
    }

    let after = db.count("SELECT (SELECT count(*) FROM roster_entries) + (SELECT count(*) FROM videos) + (SELECT count(*) FROM photos) + (SELECT count(*) FROM games) + (SELECT count(*) FROM account_roles) + (SELECT count(*) FROM teams)").await;
    assert_eq!(before, after, "nothing outside the coach's team changed");
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM ticket_inventory WHERE game_id = '{game}'"
        ))
        .await,
        0
    );

    // Their own team still works.
    let r = coach
        .get(&format!(
            "/api/v1/admin/teams/{BOMB_DOGS}/roster?program_id={PROGRAM}"
        ))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

async fn call(user: &mut User<'_>, method: &str, path: &str, body: &Value) -> Reply {
    match method {
        "GET" => user.get(path).await,
        "POST" => user.post(path, body).await,
        "PUT" => user.put(path, body).await,
        "DELETE" => user.delete(path).await,
        other => panic!("unknown method {other}"),
    }
}
