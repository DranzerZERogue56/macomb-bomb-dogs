//! Coaches add players by hand (design §13k): a signed-up adult joins at once,
//! a player under 18 waits for their parent or guardian, and a walk-on is added
//! by name only.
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

async fn confirmed(srv: &TestServer, db: &TestDb, email: &str) -> Uuid {
    let r = srv
        .post("/api/v1/registrations", &adult(email), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    srv.drain_jobs().await;
    let t = srv.token_for(email, "/confirm#");
    let r = srv
        .post(
            "/api/v1/registrations/confirm",
            &json!({ "token": t }),
            key(),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    sqlx::query_scalar("SELECT id FROM registrations WHERE email = $1")
        .bind(email)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_coach_adds_a_signed_up_adult_and_a_walk_on() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let hoopers = league
        .post(
            "/api/v1/admin/teams",
            &json!({ "slug": "detroit-hoopers", "name": "Detroit Hoopers", "accent_hex": null }),
        )
        .await
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let jordan = confirmed(&srv, &db, "jordan@example.com").await;
    let casey = confirmed(&srv, &db, "casey@example.com").await;
    let add = |team: &str| format!("/api/v1/admin/teams/{team}/players");

    // The Hoopers had an offer out to Jordan; the coach adds Jordan directly.
    let r = league
        .post(
            &format!("/api/v1/admin/teams/{hoopers}/offers"),
            &json!({ "registration_id": jordan }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let r = coach
        .post(
            &add(BOMB_DOGS),
            &json!({ "registration_id": jordan, "jersey_number": 23, "position": "point_guard" }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["status"], "added");
    assert_eq!(
        db.count("SELECT count(*) FROM roster_entries WHERE jersey_number = 23")
            .await,
        1
    );
    assert_eq!(
        db.count("SELECT count(*) FROM team_offers WHERE status = 'pending'")
            .await,
        0,
        "the other team's open offer is closed"
    );
    srv.drain_jobs().await;
    let mail = srv.token_mail("jordan@example.com", "added you to their team");
    assert!(mail.contains("/profile"), "{mail}");

    // Not twice, not by another team, not with a taken number, not someone unknown.
    let again = coach
        .post(&add(BOMB_DOGS), &json!({ "registration_id": jordan }))
        .await;
    assert_eq!(again.status, 409, "{}", again.body);
    let other = league
        .post(&add(&hoopers), &json!({ "registration_id": jordan }))
        .await;
    assert_eq!(other.status, 409, "{}", other.body);
    let taken = coach
        .post(
            &add(BOMB_DOGS),
            &json!({ "registration_id": casey, "jersey_number": 23 }),
        )
        .await;
    assert_eq!(taken.status, 422, "{}", taken.body);
    assert_eq!(taken.body["error"]["fields"][0]["field"], "jersey_number");
    let nobody = coach
        .post(
            &add(BOMB_DOGS),
            &json!({ "registration_id": Uuid::now_v7() }),
        )
        .await;
    assert_eq!(nobody.status, 404, "{}", nobody.body);
    let not_mine = coach
        .post(&add(&hoopers), &json!({ "registration_id": casey }))
        .await;
    assert!(not_mine.status >= 400, "{}", not_mine.body);
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 1);

    // Walk-ons: a name, adults only.
    let walk = format!("/api/v1/admin/teams/{BOMB_DOGS}/walk-ons");
    let r = coach
        .post(
            &walk,
            &json!({ "program_id": PROGRAM, "full_name": "Sam Walker", "adult": false }),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(r.body["error"]["fields"][0]["field"], "adult");
    let r = coach
        .post(
            &walk,
            &json!({ "program_id": PROGRAM, "full_name": "  ", "adult": true }),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = coach
        .post(
            &walk,
            &json!({ "program_id": PROGRAM, "full_name": "Sam Walker", "adult": true, "jersey_number": 23 }),
        )
        .await;
    assert_eq!(r.status, 422, "number taken: {}", r.body);
    let r = coach
        .post(
            &walk,
            &json!({ "program_id": PROGRAM, "full_name": "Sam Walker", "adult": true, "jersey_number": 5, "position": "center" }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let entry = r.body["roster_entry_id"].as_str().unwrap().to_owned();
    let r = coach
        .get(&format!(
            "/api/v1/admin/teams/{BOMB_DOGS}/roster?program_id={PROGRAM}"
        ))
        .await;
    let players = r.body["players"].as_array().unwrap();
    let sam = players
        .iter()
        .find(|p| p["full_name"] == "Sam Walker")
        .unwrap();
    assert_eq!(sam["walk_on"], true);
    assert!(sam["email"].is_null() && sam["phone"].is_null());
    assert_eq!(
        coach
            .post(
                &format!("/api/v1/admin/teams/{hoopers}/walk-ons"),
                &json!({ "program_id": PROGRAM, "full_name": "Sneaky", "adult": true }),
            )
            .await
            .status,
        404,
        "only their own team"
    );

    // The database refuses a walk-on with contact details, or a sign-up without them.
    let bad = sqlx::query("INSERT INTO people (id, full_name, walk_on, added_by_team, email) VALUES ($1, 'X Y', true, $2, 'x@example.com')")
        .bind(Uuid::now_v7())
        .bind(Uuid::parse_str(BOMB_DOGS).unwrap())
        .execute(&db.owner)
        .await;
    assert!(bad.is_err());
    let bad = sqlx::query("INSERT INTO people (id, full_name) VALUES ($1, 'X Y')")
        .bind(Uuid::now_v7())
        .execute(&db.owner)
        .await;
    assert!(bad.is_err());

    // Removing a walk-on works like anyone else.
    let r = coach.delete(&format!("/api/v1/admin/roster/{entry}")).await;
    assert!(r.status < 300, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 1);
}

#[tokio::test]
async fn adding_a_minor_waits_for_their_guardian() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let r = srv
        .post(
            "/api/v1/registrations",
            &minor("casey@example.com", "pat@example.com"),
            key(),
        )
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    srv.drain_jobs().await;
    let t = srv.token_for("casey@example.com", "/confirm#");
    srv.post(
        "/api/v1/registrations/confirm",
        &json!({ "token": t }),
        key(),
    )
    .await;
    srv.drain_jobs().await;
    let g = srv.token_for("pat@example.com", "/guardian#");
    let consent = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "Pat Lane", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT, CONSENT] } });
    let r = srv.post("/api/v1/guardian/consent", &consent, key()).await;
    assert_eq!(r.body["status"], "confirmed", "{}", r.body);
    let casey: Uuid =
        sqlx::query_scalar("SELECT id FROM registrations WHERE email = 'casey@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();

    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/players"),
            &json!({ "registration_id": casey, "jersey_number": 7 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["status"], "waiting_for_guardian");
    assert!(r.body["roster_entry_id"].is_null());
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 0);
    srv.drain_jobs().await;
    let mail = srv.token_mail("pat@example.com", "would like to add Casey Lane");
    assert!(mail.contains("join only once you approve"), "{mail}");

    srv.verified_account("pat@example.com").await;
    let (_, pat) = srv.login("pat@example.com", PASSWORD).await;
    let mut pat = pat.unwrap();
    let r = pat.get("/api/v1/me/guardian-offers").await;
    let offer = r.body["offers"][0]["id"].as_str().unwrap().to_owned();
    let r = pat
        .post(
            &format!("/api/v1/me/guardian-offers/{offer}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        db.count("SELECT count(*) FROM roster_entries WHERE jersey_number = 7")
            .await,
        1
    );
}
