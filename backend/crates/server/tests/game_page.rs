//! The game page: play-by-play, leaders, recap and game photos (design §13p).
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

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";

struct Setup {
    game: Uuid,
    jordan_roster: Uuid,
    sam_roster: Uuid,
}

/// Bomb Dogs (home) vs Falcons tomorrow. Jordan plays for the Bomb Dogs, Sam
/// for the Falcons, Casey (under 18) for the Bomb Dogs.
async fn setup(db: &TestDb) -> Setup {
    let game = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + interval '30 minutes', 'Macomb Sports Center')",
    )
    .bind(game)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .execute(&db.owner)
    .await
    .unwrap();
    let mut roster = Vec::new();
    for (name, email, team, number, dob) in [
        (
            "Jordan Michael Rivers",
            "jordan@example.com",
            BOMB_DOGS,
            23,
            "1990-05-01",
        ),
        ("Sam Okafor", "sam@example.com", FALCONS, 7, "1992-02-02"),
        (
            "Casey Lane",
            "casey@example.com",
            BOMB_DOGS,
            11,
            "2011-01-01",
        ),
    ] {
        let person = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
             VALUES ($1, $2, $3, '+15865550123', $4::date, now())",
        )
        .bind(person)
        .bind(email)
        .bind(name)
        .bind(dob)
        .execute(&db.owner)
        .await
        .unwrap();
        let entry = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number, position)
             VALUES ($1, $2::uuid, $3::uuid, $4, $5, 'point_guard')",
        )
        .bind(entry)
        .bind(team)
        .bind(PROGRAM)
        .bind(person)
        .bind(i16::try_from(number).unwrap())
        .execute(&db.owner)
        .await
        .unwrap();
        roster.push(entry);
    }
    Setup {
        game,
        jordan_roster: roster[0],
        sam_roster: roster[1],
    }
}

#[tokio::test]
async fn plays_run_in_order_and_the_recap_tells_the_story() {
    let db = TestDb::new().await;
    let srv = server(&db, "page").await;
    let s = setup(&db).await;
    let g = s.game;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let add = format!("/api/v1/games/{g}/baskets");
    let clock = format!("/api/v1/games/{g}/clock");
    let basket = |side: &str, roster: Option<Uuid>, points: i64| json!({ "side": side, "roster_id": roster, "points": points });

    assert_eq!(
        coach
            .post(&clock, &json!({ "action": "start" }))
            .await
            .status,
        200
    );
    let mut ids = Vec::new();
    for b in [
        basket("home", Some(s.jordan_roster), 3),
        basket("away", Some(s.sam_roster), 2),
        basket("away", None, 1),
    ] {
        let r = coach.post(&add, &b).await;
        assert_eq!(r.status, 201, "{}", r.body);
        ids.push(r.body["id"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        coach
            .post(&clock, &json!({ "action": "next_period" }))
            .await
            .status,
        200
    );
    let r = coach
        .post(&add, &basket("home", Some(s.jordan_roster), 2))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    // A basket taken away drops off the plays.
    let r = coach
        .post(&format!("{add}/{}/undo", ids[2]), &json!({}))
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // While live: plays, no recap yet.
    let (page, _) = srv.get(&format!("/api/v1/games/{g}")).await;
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body["recap"].is_null());
    let (plays, _) = srv.get(&format!("/api/v1/games/{g}/plays")).await;
    assert_eq!(plays.status, 200, "{}", plays.body);
    let list = plays.body["plays"].as_array().unwrap();
    assert_eq!(list.len(), 3, "{}", plays.body);
    let scores: Vec<(i64, i64)> = list
        .iter()
        .map(|p| {
            (
                p["home_score"].as_i64().unwrap(),
                p["away_score"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(scores, vec![(3, 0), (3, 2), (5, 2)]);
    assert_eq!(list[0]["period_label"], "Q1");
    assert_eq!(list[2]["period_label"], "Q2");
    // Guests get short names only.
    assert_eq!(list[0]["name"], "Jordan R.");
    assert!(!plays.body.to_string().contains("Rivers"));

    assert_eq!(
        coach.post(&clock, &json!({ "action": "end" })).await.status,
        200
    );
    let (page, _) = srv.get(&format!("/api/v1/games/{g}")).await;
    assert_eq!(page.body["leaders"]["home"]["name"], "Jordan R.");
    assert_eq!(page.body["leaders"]["home"]["points"], 5);
    assert_eq!(page.body["leaders"]["away"]["name"], "Sam O.");
    assert_eq!(page.body["leaders"]["threes"]["name"], "Jordan R.");
    let recap = page.body["recap"].as_str().unwrap();
    assert!(
        recap.starts_with("Macomb Bomb Dogs edged Midwest Falcons 5-2."),
        "{recap}"
    );
    assert!(
        recap.contains("Jordan R. led Macomb Bomb Dogs with 5 points"),
        "{recap}"
    );
    assert!(!recap.contains("Rivers"));
}

#[tokio::test]
async fn game_photos_must_come_from_that_teams_games() {
    let db = TestDb::new().await;
    let srv = server(&db, "photos").await;
    let s = setup(&db).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    // A game the Bomb Dogs aren't in.
    let other = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, '01940000-0000-7000-8000-000000000003'::uuid, now(), 'Gym')",
    )
    .bind(other)
    .bind(PROGRAM)
    .bind(FALCONS)
    .execute(&db.owner)
    .await
    .unwrap();
    let jpeg = tiny_jpeg();
    let up = |game: Uuid| {
        format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=Tip-off&game_id={game}")
    };

    let r = coach
        .send_with(
            reqwest::Method::POST,
            &up(other),
            Some(jpeg.clone()),
            "image/jpeg",
            &[],
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(r.body["error"]["fields"][0]["field"], "game_id");

    let r = coach
        .send_with(
            reqwest::Method::POST,
            &up(s.game),
            Some(jpeg),
            "image/jpeg",
            &[],
        )
        .await;
    assert_eq!(processed(&srv, &mut coach, &r).await["status"], "ready");
    let (page, _) = srv.get(&format!("/api/v1/games/{}", s.game)).await;
    assert_eq!(
        page.body["photos"].as_array().unwrap().len(),
        1,
        "{}",
        page.body
    );
    assert_eq!(page.body["photos"][0]["alt_text"], "Tip-off");

    // The database refuses a mismatched game even without the API.
    let e = sqlx::query("UPDATE photos SET game_id = $1")
        .bind(other)
        .execute(&db.owner)
        .await
        .unwrap_err();
    assert!(e.to_string().contains("this team"), "{e}");
}

fn tiny_jpeg() -> Vec<u8> {
    let img = image::RgbImage::from_pixel(8, 8, image::Rgb([200, 30, 30]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Jpeg).unwrap();
    out.into_inner()
}
