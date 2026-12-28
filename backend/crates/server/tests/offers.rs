//! The free agent pool and team offers: nobody joins a team until they say
//! yes, players answer only their own offers, and height and weight are public
//! only for adults.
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

/// Signs a player up, confirms them, and returns their registration ID.
async fn free_agent(srv: &TestServer, db: &TestDb, email: &str) -> Uuid {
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

async fn player<'a>(srv: &'a TestServer, email: &str) -> User<'a> {
    srv.verified_account(email).await;
    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.status, 200, "{}", r.body);
    user.unwrap()
}

#[tokio::test]
async fn players_choose_their_team() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let r = league
        .post(
            "/api/v1/admin/teams",
            &json!({ "slug": "detroit-hoopers", "name": "Detroit Hoopers", "accent_hex": null }),
        )
        .await;
    let hoopers = r.body["id"].as_str().unwrap().to_owned();
    let jordan = free_agent(&srv, &db, "jordan@example.com").await;
    let casey = free_agent(&srv, &db, "casey@example.com").await;

    // Both teams want Jordan; the Bomb Dogs also want Casey.
    let ask = |team: &str| format!("/api/v1/admin/teams/{team}/offers");
    let r = coach
        .post(&ask(BOMB_DOGS), &json!({ "registration_id": jordan, "jersey_number": 23, "position": "shooting_guard", "note": "We need a shooter." }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let dogs_offer = r.body["id"].as_str().unwrap().to_owned();
    let r = league
        .post(&ask(&hoopers), &json!({ "registration_id": jordan }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let hoopers_offer = r.body["id"].as_str().unwrap().to_owned();
    let r = coach
        .post(&ask(BOMB_DOGS), &json!({ "registration_id": casey }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let casey_offer = r.body["id"].as_str().unwrap().to_owned();

    // The coach can't send offers for, or see, the Hoopers.
    let r = coach
        .post(&ask(&hoopers), &json!({ "registration_id": casey }))
        .await;
    assert_eq!(r.status, 404);
    let r = coach
        .post(
            &format!("/api/v1/admin/offers/{hoopers_offer}/withdraw"),
            &json!({}),
        )
        .await;
    assert_eq!(r.status, 404);

    // Jordan gets an email and sees both offers; nobody is on a team yet.
    srv.drain_jobs().await;
    let mail = srv.token_mail("jordan@example.com", "Macomb Bomb Dogs would like you");
    assert!(mail.contains("/account"), "{mail}");
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 0);
    let mut jordan_login = player(&srv, "jordan@example.com").await;
    let r = jordan_login.get("/api/v1/me/offers").await;
    assert_eq!(r.body["offers"].as_array().unwrap().len(), 2, "{}", r.body);

    // Jordan can't answer Casey's offer.
    let r = jordan_login
        .post(
            &format!("/api/v1/me/offers/{casey_offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 404);

    // Jordan says yes to the Bomb Dogs: on the roster, and the Hoopers' offer is withdrawn.
    let r = jordan_login
        .post(
            &format!("/api/v1/me/offers/{dogs_offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        db.count(
            "SELECT count(*) FROM roster_entries WHERE jersey_number = 23 AND position = 'shooting_guard'"
        )
        .await,
        1
    );
    assert_eq!(
        db.count("SELECT count(*) FROM team_offers WHERE status = 'withdrawn'")
            .await,
        1
    );
    let r = jordan_login
        .post(
            &format!("/api/v1/me/offers/{hoopers_offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 409, "the other offer is closed");
    let r = jordan_login
        .post(
            &format!("/api/v1/me/offers/{dogs_offer}"),
            &json!({ "accept": false }),
        )
        .await;
    assert_eq!(r.status, 409, "already answered");

    // Jordan has left the pool, so the Hoopers can't ask again.
    let r = league
        .post(&ask(&hoopers), &json!({ "registration_id": jordan }))
        .await;
    assert_eq!(r.status, 409, "{}", r.body);
    let r = coach
        .get(&format!(
            "/api/v1/admin/teams/{BOMB_DOGS}/free-agents?program_id={PROGRAM}"
        ))
        .await;
    let pool = r.body["free_agents"].as_array().unwrap().clone();
    assert_eq!(pool.len(), 1, "{}", r.body);
    assert_eq!(pool[0]["offered"], true, "Casey has our offer");

    // Casey says no; the team may ask again later. Then the coach takes it back.
    let mut casey_login = player(&srv, "casey@example.com").await;
    let r = casey_login
        .post(
            &format!("/api/v1/me/offers/{casey_offer}"),
            &json!({ "accept": false }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = coach
        .post(&ask(BOMB_DOGS), &json!({ "registration_id": casey }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let again = r.body["id"].as_str().unwrap().to_owned();
    let r = coach
        .post(
            &format!("/api/v1/admin/offers/{again}/withdraw"),
            &json!({}),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = casey_login
        .post(
            &format!("/api/v1/me/offers/{again}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 409, "withdrawn offers can't be accepted");
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 1);

    // The old way of adding a player directly is gone.
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/roster"),
            &json!({ "registration_id": casey }),
        )
        .await;
    assert_eq!(r.status, 405);
}

#[tokio::test]
async fn offers_are_checked() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let jordan = free_agent(&srv, &db, "jordan@example.com").await;
    let ask = format!("/api/v1/admin/teams/{BOMB_DOGS}/offers");
    for bad in [
        json!({ "registration_id": jordan, "jersey_number": 100 }),
        json!({ "registration_id": jordan, "jersey_number": -1 }),
        json!({ "registration_id": jordan, "note": "x".repeat(301) }),
        json!({ "registration_id": jordan, "note": "two\nlines" }),
    ] {
        let r = coach.post(&ask, &bad).await;
        assert_eq!(r.status, 422, "{bad} -> {}", r.body);
    }
    let r = coach
        .post(
            &ask,
            &json!({ "registration_id": jordan, "position": "pitcher" }),
        )
        .await;
    assert!(r.status == 400 || r.status == 422, "{}", r.body);
    let r = coach
        .post(&ask, &json!({ "registration_id": Uuid::now_v7() }))
        .await;
    assert_eq!(r.status, 404);
    assert_eq!(db.count("SELECT count(*) FROM team_offers").await, 0);

    // Strangers can't see or answer offers.
    let r = srv
        .post(
            "/api/v1/me/offers/00000000-0000-0000-0000-000000000000",
            &json!({ "accept": true }),
            key(),
        )
        .await;
    assert_eq!(r.status, 401);
}

#[tokio::test]
async fn height_and_weight_are_public_for_adults_only() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let jordan = free_agent(&srv, &db, "jordan@example.com").await;
    let mut me = player(&srv, "jordan@example.com").await;

    // The player sets their own; bad values are refused.
    for bad in [
        json!({ "height_in": 47, "weight_lb": 180 }),
        json!({ "height_in": 97, "weight_lb": 180 }),
        json!({ "height_in": 74, "weight_lb": 59 }),
        json!({ "height_in": 74, "weight_lb": 451 }),
    ] {
        let r = me.put("/api/v1/me/body", &bad).await;
        assert_eq!(r.status, 422, "{bad} -> {}", r.body);
    }
    let r = me
        .put(
            "/api/v1/me/body",
            &json!({ "height_in": 74, "weight_lb": 185 }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = me.get("/api/v1/me/body").await;
    assert_eq!(r.body["height_in"], 74);
    assert_eq!(
        r.body["phone"], "+15865550123",
        "their own phone, for the profile"
    );

    // An account with no sign-up has nothing to set.
    let mut fan = player(&srv, "fan@example.com").await;
    assert_eq!(fan.get("/api/v1/me/body").await.body["player"], false);
    assert!(fan.get("/api/v1/me/body").await.body["phone"].is_null());
    let r = fan
        .put(
            "/api/v1/me/body",
            &json!({ "height_in": 70, "weight_lb": 170 }),
        )
        .await;
    assert_eq!(r.status, 404);

    // Jordan joins; the coach corrects the weight and leaves the height alone.
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/offers"),
            &json!({ "registration_id": jordan }),
        )
        .await;
    let offer = r.body["id"].as_str().unwrap().to_owned();
    let r = me
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    let entry = r.body["roster_entry_id"].as_str().unwrap().to_owned();
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{entry}"),
            &json!({ "jersey_number": 5, "position": "small_forward", "weight_lb": 190 }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{entry}"),
            &json!({ "jersey_number": 5, "position": "small_forward", "height_in": 30 }),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = coach
        .get(&format!(
            "/api/v1/admin/teams/{BOMB_DOGS}/roster?program_id={PROGRAM}"
        ))
        .await;
    assert_eq!(r.body["players"][0]["height_in"], 74, "{}", r.body);
    assert_eq!(r.body["players"][0]["weight_lb"], 190);

    // Guests see it for an adult...
    let (r, _) = srv.get("/api/v1/teams/macomb-bomb-dogs").await;
    let line = &r.body["roster"][0];
    assert_eq!(line["height"], "6' 2\"", "{}", r.body);
    assert_eq!(line["weight_lb"], 190);

    // ...but not for a player under 18.
    sqlx::query("UPDATE people SET date_of_birth = current_date - interval '16 years' WHERE email = 'jordan@example.com'")
        .execute(&db.owner)
        .await
        .unwrap();
    srv.cache.forget_all().await;
    let (r, _) = srv.get("/api/v1/teams/macomb-bomb-dogs").await;
    let line = &r.body["roster"][0];
    assert!(line["height"].is_null(), "{}", r.body);
    assert!(line["weight_lb"].is_null(), "{}", r.body);
}

/// Signs up a player under 18 with Pat as guardian, all the way to confirmed.
async fn minor_free_agent(srv: &TestServer, db: &TestDb, email: &str, guardian: &str) -> Uuid {
    let r = srv
        .post("/api/v1/registrations", &minor(email, guardian), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    srv.drain_jobs().await;
    let t = srv.token_for(email, "/confirm#");
    srv.post(
        "/api/v1/registrations/confirm",
        &json!({ "token": t }),
        key(),
    )
    .await;
    srv.drain_jobs().await;
    let g = srv.token_for(guardian, "/guardian#");
    let good = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "Pat Lane", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT, CONSENT] } });
    let r = srv.post("/api/v1/guardian/consent", &good, key()).await;
    assert_eq!(r.body["status"], "confirmed", "{}", r.body);
    sqlx::query_scalar("SELECT id FROM registrations WHERE email = $1")
        .bind(email)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_guardian_approves_before_a_minor_joins() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let casey = minor_free_agent(&srv, &db, "casey@example.com", "pat@example.com").await;
    let ask = format!("/api/v1/admin/teams/{BOMB_DOGS}/offers");
    let r = coach
        .post(
            &ask,
            &json!({ "registration_id": casey, "jersey_number": 7 }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let offer = r.body["id"].as_str().unwrap().to_owned();
    srv.drain_jobs().await;
    let mail = srv.token_mail("casey@example.com", "would like you on their team");
    assert!(mail.contains("parent or guardian will be asked"), "{mail}");

    let mut pat = player(&srv, "pat@example.com").await;
    // Pat can't approve before Casey says yes.
    let approve = format!("/api/v1/me/guardian-offers/{offer}");
    assert_eq!(
        pat.post(&approve, &json!({ "approve": true })).await.status,
        409
    );

    // Casey says yes: not on the team yet, waiting for Pat, who gets an email.
    let mut me = player(&srv, "casey@example.com").await;
    let r = me
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["waiting_for_guardian"], true);
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 0);
    let r = me.get("/api/v1/me/offers").await;
    assert_eq!(
        r.body["offers"][0]["waiting_for_guardian"], true,
        "{}",
        r.body
    );
    let r = me
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 409, "can't say yes twice");
    srv.drain_jobs().await;
    let mail = srv.token_mail("pat@example.com", "join only once you approve");
    assert!(mail.contains("Casey Lane"), "{mail}");

    // Casey can't approve for themselves, and a stranger can't either.
    assert_eq!(
        me.post(&approve, &json!({ "approve": true })).await.status,
        404
    );
    let mut stranger = player(&srv, "stranger@example.com").await;
    assert_eq!(
        stranger
            .post(&approve, &json!({ "approve": true }))
            .await
            .status,
        404
    );
    assert!(
        stranger.get("/api/v1/me/guardian-offers").await.body["offers"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Pat sees it and approves: Casey joins with #7.
    let r = pat.get("/api/v1/me/guardian-offers").await;
    assert_eq!(r.body["offers"][0]["player_said_yes"], true, "{}", r.body);
    let r = pat.post(&approve, &json!({ "approve": true })).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        db.count("SELECT count(*) FROM roster_entries WHERE jersey_number = 7")
            .await,
        1
    );
    assert_eq!(
        pat.post(&approve, &json!({ "approve": false }))
            .await
            .status,
        409
    );
}

#[tokio::test]
async fn a_guardian_can_say_no() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let casey = minor_free_agent(&srv, &db, "casey@example.com", "pat@example.com").await;
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/offers"),
            &json!({ "registration_id": casey }),
        )
        .await;
    let offer = r.body["id"].as_str().unwrap().to_owned();
    let mut me = player(&srv, "casey@example.com").await;
    me.post(
        &format!("/api/v1/me/offers/{offer}"),
        &json!({ "accept": true }),
    )
    .await;
    let mut pat = player(&srv, "pat@example.com").await;
    let r = pat
        .post(
            &format!("/api/v1/me/guardian-offers/{offer}"),
            &json!({ "approve": false }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM roster_entries").await, 0);
    assert_eq!(
        db.count("SELECT count(*) FROM team_offers WHERE status = 'declined'")
            .await,
        1
    );
    // Casey is still a free agent; the team may ask again.
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/offers"),
            &json!({ "registration_id": casey }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
}
