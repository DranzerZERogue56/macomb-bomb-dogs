//! The public photo gallery and events list (design §13j).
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

#[tokio::test]
async fn the_gallery_lists_every_teams_photos_newest_first() {
    let db = TestDb::new().await;
    let srv = server(&db, "gallery").await;
    let (r, _) = srv.get("/api/v1/photos").await;
    assert_eq!(r.status, 200);
    assert_eq!(r.body["photos"].as_array().unwrap().len(), 0);

    srv.verified_account("uploader@example.com").await;
    let account: Uuid =
        sqlx::query_scalar("SELECT id FROM accounts WHERE email = 'uploader@example.com'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    for (key, team, alt, ago) in [
        (
            "0".repeat(32),
            "01940000-0000-7000-8000-000000000001",
            "Tip-off",
            2,
        ),
        (
            "1".repeat(32),
            "01940000-0000-7000-8000-000000000002",
            "Team huddle",
            1,
        ),
    ] {
        sqlx::query(
            "INSERT INTO photos (id, team_id, storage_key, width, height, bytes, alt_text, uploaded_by, created_at)
             VALUES ($1, $2::uuid, $3, 800, 600, 1000, $4, $5, now() - ($6::int * interval '1 hour'))",
        )
        .bind(Uuid::now_v7())
        .bind(team)
        .bind(format!("{key}.jpg"))
        .bind(alt)
        .bind(account)
        .bind(ago)
        .execute(&db.owner)
        .await
        .unwrap();
    }
    // Added behind the server's back; a real upload does this itself.
    srv.cache.forget_all().await;
    let (r, headers) = srv.get("/api/v1/photos").await;
    assert!(headers.get("cache-control").is_some());
    let photos = r.body["photos"].as_array().unwrap();
    assert_eq!(photos.len(), 2);
    assert_eq!(photos[0]["alt_text"], "Team huddle");
    assert_eq!(photos[0]["team_slug"], "midwest-falcons");
    assert_eq!(photos[1]["url"], format!("/media/{}.jpg", "0".repeat(32)));
    assert!(
        photos[0].get("uploaded_by").is_none(),
        "who uploaded stays private"
    );
}

#[tokio::test]
async fn events_show_their_place_and_description() {
    let db = TestDb::new().await;
    let srv = server(&db, "events").await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let clinic = |details: &str| {
        json!({
            "kind": "clinic", "slug": "shooting-clinic", "name": "Shooting clinic", "status": "open",
            "starts_on": "2027-02-20", "registration_opens_at": "2026-12-01T00:00:00Z",
            "registration_closes_at": "2027-02-10T00:00:00Z", "fee_cents": 1500, "capacity": 24,
            "venue": "  Macomb Sports Center  ", "details": details
        })
    };
    let r = league
        .post("/api/v1/admin/programs", &clinic(&"x".repeat(1001)))
        .await;
    assert_eq!(r.status, 422, "descriptions stop at 1,000 characters");
    assert_eq!(r.body["error"]["fields"][0]["field"], "details");

    let r = league
        .post(
            "/api/v1/admin/programs",
            &clinic("Form, footwork and free throws."),
        )
        .await;
    assert_eq!(r.status, 201);

    let (r, _) = srv.get("/api/v1/programs").await;
    let list = r.body["programs"].as_array().unwrap();
    let ev = list.iter().find(|p| p["kind"] == "clinic").unwrap();
    assert_eq!(ev["venue"], "Macomb Sports Center", "trimmed");
    assert_eq!(ev["details"], "Form, footwork and free throws.");
    assert_eq!(ev["starts_on"], "2027-02-20", "a plain date, not numbers");
    let season = list.iter().find(|p| p["kind"] == "season").unwrap();
    assert!(season["venue"].is_null(), "blank stays empty");

    // A blank place clears it.
    let id = ev["id"].as_str().unwrap();
    let mut body = clinic("");
    body["venue"] = json!(" ");
    assert_eq!(
        league
            .put(&format!("/api/v1/admin/programs/{id}"), &body)
            .await
            .status,
        200
    );
    assert_eq!(
        db.count("SELECT count(*) FROM programs WHERE venue IS NULL AND details IS NULL")
            .await,
        2
    );
}
