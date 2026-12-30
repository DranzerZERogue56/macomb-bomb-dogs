//! Players leaving or moving teams (design §13i): every approval is needed,
//! managers answer only for their own team, guardians approve for players
//! under 18, and the player can cancel while it's open.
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

async fn confirm(srv: &TestServer, db: &TestDb, email: &str) -> Uuid {
    srv.drain_jobs().await;
    let t = srv.token_for(email, "/confirm#");
    srv.post(
        "/api/v1/registrations/confirm",
        &json!({ "token": t }),
        key(),
    )
    .await;
    sqlx::query_scalar("SELECT id FROM registrations WHERE email = $1")
        .bind(email)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

async fn free_agent(srv: &TestServer, db: &TestDb, email: &str) -> Uuid {
    let r = srv
        .post("/api/v1/registrations", &adult(email), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    confirm(srv, db, email).await
}

async fn minor_free_agent(srv: &TestServer, db: &TestDb, email: &str, guardian: &str) -> Uuid {
    let r = srv
        .post("/api/v1/registrations", &minor(email, guardian), key())
        .await;
    assert_eq!(r.status, 202, "{}", r.body);
    let id = confirm(srv, db, email).await;
    srv.drain_jobs().await;
    let g = srv.token_for(guardian, "/guardian#");
    let good = json!({ "token": g, "consent": true,
        "signature": { "typed_name": "Pat Lane", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT, CONSENT] } });
    let r = srv.post("/api/v1/guardian/consent", &good, key()).await;
    assert_eq!(r.body["status"], "confirmed", "{}", r.body);
    id
}

async fn player<'a>(srv: &'a TestServer, email: &str) -> User<'a> {
    srv.verified_account(email).await;
    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.status, 200, "{}", r.body);
    user.unwrap()
}

/// The coach offers a spot and the player says yes.
async fn join(coach: &mut User<'_>, me: &mut User<'_>, team: &str, reg: Uuid, number: Option<i16>) {
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{team}/offers"),
            &json!({ "registration_id": reg, "jersey_number": number }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let offer = r.body["id"].as_str().unwrap().to_owned();
    let r = me
        .post(
            &format!("/api/v1/me/offers/{offer}"),
            &json!({ "accept": true }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

async fn team_of(db: &TestDb, email: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT t.slug FROM roster_entries e JOIN people p ON p.id = e.person_id
         JOIN teams t ON t.id = e.team_id WHERE p.email = $1",
    )
    .bind(email)
    .fetch_optional(&db.owner)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_move_needs_both_teams_and_keeps_the_number() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut league = admin_user(&srv, &db, "test-league@example.com", None).await;
    let r = league
        .post(
            "/api/v1/admin/teams",
            &json!({ "slug": "detroit-hoopers", "name": "Detroit Hoopers", "accent_hex": null }),
        )
        .await;
    let hoopers = r.body["id"].as_str().unwrap().to_owned();
    let mut coach = admin_user(
        &srv,
        &db,
        "dogs-coach@example.com",
        Some("macomb-bomb-dogs"),
    )
    .await;
    let mut other = admin_user(
        &srv,
        &db,
        "hoopers-coach@example.com",
        Some("detroit-hoopers"),
    )
    .await;
    let reg = free_agent(&srv, &db, "jordan@example.com").await;
    let mut me = player(&srv, "jordan@example.com").await;

    // Not on a team yet: nothing to leave.
    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    assert_eq!(r.status, 404, "{}", r.body);

    join(&mut coach, &mut me, BOMB_DOGS, reg, Some(23)).await;
    let r = me
        .post(
            "/api/v1/me/moves",
            &json!({ "to_team": "detroit-hoopers", "note": "Closer to home." }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_owned();
    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    assert_eq!(r.status, 409, "one open request at a time");
    let r = me
        .post(
            "/api/v1/me/moves",
            &json!({ "to_team": "macomb-bomb-dogs" }),
        )
        .await;
    assert_eq!(r.status, 409, "can't move to your own team");

    // Both managers hear about it.
    srv.drain_jobs().await;
    let mail = srv.token_mail(
        "dogs-coach@example.com",
        "asked to move from the Macomb Bomb Dogs to the Detroit Hoopers",
    );
    assert!(mail.contains("/admin"), "{mail}");
    srv.token_mail("hoopers-coach@example.com", "asked to move");

    // Each manager sees it, and answers only for their own team.
    let r = other
        .get(&format!("/api/v1/admin/teams/{hoopers}/moves"))
        .await;
    assert_eq!(r.body["moves"][0]["leaving"], false, "{}", r.body);
    let r = other
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/moves/{id}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.status, 404);

    // The old team says yes: still waiting for the new team.
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/moves/{id}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.body["result"], "waiting", "{}", r.body);
    assert_eq!(
        team_of(&db, "jordan@example.com").await.as_deref(),
        Some("macomb-bomb-dogs")
    );
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/moves/{id}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.status, 409, "can't approve twice");

    // The new team says yes: moved, number kept.
    let r = other
        .post(
            &format!("/api/v1/admin/teams/{hoopers}/moves/{id}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.body["result"], "approved", "{}", r.body);
    assert_eq!(
        team_of(&db, "jordan@example.com").await.as_deref(),
        Some("detroit-hoopers")
    );
    assert_eq!(
        db.count("SELECT count(*) FROM roster_entries WHERE jersey_number = 23")
            .await,
        1
    );
    let r = me.get("/api/v1/me/moves").await;
    assert_eq!(r.body["moves"][0]["status"], "approved", "{}", r.body);
    srv.drain_jobs().await;
    srv.token_mail("jordan@example.com", "roster has been updated");
}

#[tokio::test]
async fn leaving_can_be_cancelled_declined_or_approved() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(
        &srv,
        &db,
        "dogs-coach@example.com",
        Some("macomb-bomb-dogs"),
    )
    .await;
    let reg = free_agent(&srv, &db, "casey@example.com").await;
    let mut me = player(&srv, "casey@example.com").await;
    join(&mut coach, &mut me, BOMB_DOGS, reg, None).await;
    let answer = |id: &str| format!("/api/v1/admin/teams/{BOMB_DOGS}/moves/{id}");

    // Ask, then cancel: the coach can't approve a cancelled request; a stranger can't cancel.
    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    let id = r.body["id"].as_str().unwrap().to_owned();
    let mut stranger = player(&srv, "stranger@example.com").await;
    let r = stranger
        .post(&format!("/api/v1/me/moves/{id}/cancel"), &json!({}))
        .await;
    assert_eq!(r.status, 404);
    let r = me
        .post(&format!("/api/v1/me/moves/{id}/cancel"), &json!({}))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let r = coach.post(&answer(&id), &json!({ "approve": true })).await;
    assert_eq!(r.status, 409);

    // Ask again, and the coach says no: still on the team.
    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    let id = r.body["id"].as_str().unwrap().to_owned();
    let r = coach.post(&answer(&id), &json!({ "approve": false })).await;
    assert_eq!(r.body["result"], "declined", "{}", r.body);
    assert_eq!(
        team_of(&db, "casey@example.com").await.as_deref(),
        Some("macomb-bomb-dogs")
    );

    // Ask once more, and the coach says yes: off the team, back in the free agent pool.
    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    let id = r.body["id"].as_str().unwrap().to_owned();
    let r = coach.post(&answer(&id), &json!({ "approve": true })).await;
    assert_eq!(r.body["result"], "approved", "{}", r.body);
    assert_eq!(team_of(&db, "casey@example.com").await, None);
    let r = coach
        .get(&format!(
            "/api/v1/admin/teams/{BOMB_DOGS}/free-agents?program_id={PROGRAM}"
        ))
        .await;
    assert_eq!(
        r.body["free_agents"].as_array().unwrap().len(),
        1,
        "{}",
        r.body
    );
    let r = me.get("/api/v1/me/moves").await;
    let statuses: Vec<&str> = r.body["moves"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses.len(), 3);
    assert!(
        statuses.contains(&"cancelled")
            && statuses.contains(&"declined")
            && statuses.contains(&"approved")
    );
    // The trail can't be rewritten.
    let err = sqlx::query("DELETE FROM team_moves")
        .execute(&db.owner)
        .await;
    assert!(err.is_err());
}

#[tokio::test]
async fn a_guardian_approves_before_a_minor_leaves() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(
        &srv,
        &db,
        "dogs-coach@example.com",
        Some("macomb-bomb-dogs"),
    )
    .await;
    let reg = minor_free_agent(&srv, &db, "casey@example.com", "pat@example.com").await;
    let mut me = player(&srv, "casey@example.com").await;
    let mut pat = player(&srv, "pat@example.com").await;
    join(&mut coach, &mut me, BOMB_DOGS, reg, None).await;
    let r = pat.get("/api/v1/me/guardian-offers").await;
    let offer = r.body["offers"][0]["id"].as_str().unwrap().to_owned();
    pat.post(
        &format!("/api/v1/me/guardian-offers/{offer}"),
        &json!({ "approve": true }),
    )
    .await;
    assert_eq!(
        team_of(&db, "casey@example.com").await.as_deref(),
        Some("macomb-bomb-dogs")
    );

    let r = me
        .post("/api/v1/me/moves", &json!({ "to_team": null }))
        .await;
    let id = r.body["id"].as_str().unwrap().to_owned();
    srv.drain_jobs().await;
    let mail = srv.token_mail("pat@example.com", "needs your approval too");
    assert!(mail.contains("/profile"), "{mail}");

    // The coach says yes, but Casey stays until Pat approves.
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{BOMB_DOGS}/moves/{id}"),
            &json!({ "approve": true }),
        )
        .await;
    assert_eq!(r.body["result"], "waiting", "{}", r.body);
    assert_eq!(
        team_of(&db, "casey@example.com").await.as_deref(),
        Some("macomb-bomb-dogs")
    );

    // Only Pat can approve.
    let approve = format!("/api/v1/me/guardian-moves/{id}");
    let mut stranger = player(&srv, "stranger@example.com").await;
    assert_eq!(
        stranger
            .post(&approve, &json!({ "approve": true }))
            .await
            .status,
        404
    );
    assert_eq!(
        me.post(&approve, &json!({ "approve": true })).await.status,
        404
    );
    let r = pat.get("/api/v1/me/guardian-moves").await;
    assert_eq!(r.body["moves"].as_array().unwrap().len(), 1, "{}", r.body);
    let r = pat.post(&approve, &json!({ "approve": true })).await;
    assert_eq!(r.body["result"], "approved", "{}", r.body);
    assert_eq!(team_of(&db, "casey@example.com").await, None);
}
