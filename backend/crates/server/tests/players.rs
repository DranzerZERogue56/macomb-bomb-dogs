//! League leaders, player cards, last-5 results and highlight clips (design §13q).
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

async fn game(db: &TestDb, days_ago: i32) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() - ($5::int * interval '1 day'), 'Macomb Sports Center')",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .bind(days_ago)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

async fn player(db: &TestDb, name: &str, team: &str, dob: &str) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, $3, '+15865550123', $4::date, now())",
    )
    .bind(person)
    .bind(format!(
        "{}@example.com",
        name.split(' ').next().unwrap().to_lowercase()
    ))
    .bind(name)
    .bind(dob)
    .execute(&db.owner)
    .await
    .unwrap();
    let entry = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id, position)
         VALUES ($1, $2::uuid, $3::uuid, $4, 'point_guard')",
    )
    .bind(entry)
    .bind(team)
    .bind(PROGRAM)
    .bind(person)
    .execute(&db.owner)
    .await
    .unwrap();
    entry
}

/// Scores a game: (home side?, roster, points) for each basket, then ends it.
async fn play(user: &mut User<'_>, game: Uuid, baskets: &[(bool, Uuid, i64)]) {
    let r = user
        .post(
            &format!("/api/v1/games/{game}/clock"),
            &json!({ "action": "start" }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    for (home, roster, points) in baskets {
        let r = user
            .post(
                &format!("/api/v1/games/{game}/baskets"),
                &json!({ "side": if *home { "home" } else { "away" }, "roster_id": roster, "points": points }),
            )
            .await;
        assert_eq!(r.status, 201, "{}", r.body);
    }
    let r = user
        .post(
            &format!("/api/v1/games/{game}/clock"),
            &json!({ "action": "end" }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
}

fn names(list: &Value) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|l| l["name"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn leaders_cards_and_last_five() {
    let db = TestDb::new().await;
    let srv = server(&db, "players").await;
    let jordan = player(&db, "Jordan Rivers", BOMB_DOGS, "1990-05-01").await;
    let pat = player(&db, "Pat Moore", BOMB_DOGS, "1991-05-01").await;
    let casey = player(&db, "Casey Lane", BOMB_DOGS, "2011-01-01").await;
    let sam = player(&db, "Sam Okafor", FALCONS, "1992-02-02").await;
    let mut league = admin_user(&srv, &db, "boss@example.com", None).await;

    // Three games. Pat scores big once (1 of 3: under half, so not ranked).
    let g1 = game(&db, 3).await;
    let g2 = game(&db, 2).await;
    let g3 = game(&db, 1).await;
    play(
        &mut league,
        g1,
        &[
            (true, jordan, 3),
            (true, pat, 3),
            (true, pat, 3),
            (true, pat, 3),
            (true, casey, 2),
            (false, sam, 2),
        ],
    )
    .await;
    play(
        &mut league,
        g2,
        &[
            (true, jordan, 2),
            (true, casey, 1),
            (false, sam, 3),
            (false, sam, 3),
        ],
    )
    .await;
    play(
        &mut league,
        g3,
        &[(true, jordan, 2), (true, casey, 2), (false, sam, 1)],
    )
    .await;

    let (l, _) = srv.get("/api/v1/leaders").await;
    assert_eq!(l.status, 200, "{}", l.body);
    // Sam 9 in 3 = 3.0, Jordan 7 in 3 = 2.3, Casey 5 in 3 = 1.7. Pat left off.
    assert_eq!(
        names(&l.body["points"]),
        vec!["Sam O.", "Jordan R.", "Casey L."]
    );
    assert_eq!(l.body["points"][0]["per_game_tenths"], 30);
    assert_eq!(l.body["points"][1]["per_game_tenths"], 23);
    assert!(!l.body.to_string().contains("Pat"));
    // Under-18s are listed by short name but never link to a card.
    assert!(l.body["points"][2]["roster_id"].is_null());
    assert_eq!(l.body["points"][1]["roster_id"], jordan.to_string());
    assert_eq!(names(&l.body["threes"]), vec!["Sam O.", "Jordan R."]);
    assert_eq!(names(&l.body["free_throws"]), vec!["Casey L.", "Sam O."]);

    // A card: adults only.
    let (c, _) = srv.get(&format!("/api/v1/players/{jordan}")).await;
    assert_eq!(c.status, 200, "{}", c.body);
    assert_eq!(c.body["player"]["name"], "Jordan R.");
    assert!(!c.body.to_string().contains("Rivers"));
    assert_eq!(c.body["averages"]["games"], 3);
    assert_eq!(c.body["averages"]["points_tenths"], 23);
    let log = c.body["game_log"].as_array().unwrap();
    assert_eq!(log.len(), 3);
    assert_eq!(log[0]["game_id"], g3.to_string(), "newest first");
    assert_eq!(log[0]["points"], 2);
    assert_eq!(c.body["career"][0]["points"], 7);
    assert!(c.body["highlight"].is_null());
    let (minor, _) = srv.get(&format!("/api/v1/players/{casey}")).await;
    assert_eq!(minor.status, 404);
    let (nobody, _) = srv
        .get(&format!("/api/v1/players/{}", Uuid::now_v7()))
        .await;
    assert_eq!(nobody.status, 404);
    let (bad, _) = srv.get("/api/v1/players/not-an-id").await;
    assert_eq!(bad.status, 404);

    // Box scores say who has a card.
    let (page, _) = srv.get(&format!("/api/v1/games/{g1}")).await;
    let home = page.body["box"]["home"]["players"].as_array().unwrap();
    let adult = |n: &str| home.iter().find(|p| p["name"] == n).unwrap()["adult"].clone();
    assert_eq!(adult("Jordan R."), true);
    assert_eq!(adult("Casey L."), false);

    // Last five, newest first: the Bomb Dogs won 1, lost 2, then won 3.
    let (st, _) = srv.get("/api/v1/standings").await;
    let row = st.body["standings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["slug"] == "macomb-bomb-dogs")
        .unwrap()
        .clone();
    assert_eq!(row["last5"], json!(["W", "L", "W"]));
}

#[tokio::test]
async fn only_the_players_team_sets_the_highlight() {
    let db = TestDb::new().await;
    let srv = server(&db, "clips").await;
    let jordan = player(&db, "Jordan Rivers", BOMB_DOGS, "1990-05-01").await;
    let mut ours = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let mut theirs = admin_user(&srv, &db, "falcon@example.com", Some("midwest-falcons")).await;
    let path = format!("/api/v1/admin/roster/{jordan}/highlight");
    let clip = json!({ "link": "https://youtu.be/dQw4w9WgXcQ", "title": "Buzzer beater" });

    let r = theirs.put(&path, &clip).await;
    assert_eq!(r.status, 404, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM player_highlights").await, 0);

    let r = ours
        .put(
            &path,
            &json!({ "link": "https://evil.example/x", "title": "x" }),
        )
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    let r = ours.put(&path, &clip).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let (c, _) = srv.get(&format!("/api/v1/players/{jordan}")).await;
    assert_eq!(c.body["highlight"]["youtube_id"], "dQw4w9WgXcQ");
    assert_eq!(c.body["highlight"]["title"], "Buzzer beater");

    // Replacing keeps one clip.
    let r = ours
        .put(
            &path,
            &json!({ "link": "https://www.youtube.com/watch?v=aaaaaaaaaaa", "title": "Block" }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM player_highlights").await, 1);

    assert_eq!(theirs.delete(&path).await.status, 404);
    assert_eq!(ours.delete(&path).await.status, 204);
    assert_eq!(ours.delete(&path).await.status, 404);

    // The database refuses another team's admin too.
    let pools = db.pools().await;
    let falcons: Uuid = FALCONS.parse().unwrap();
    let mut tx = db::admin::begin(
        &pools.write,
        &db::admin::Scope {
            league: false,
            team_ids: vec![falcons],
            mfa: true,
        },
    )
    .await
    .unwrap();
    let (person, program): (Uuid, Uuid) =
        sqlx::query_as("SELECT person_id, program_id FROM roster_entries WHERE id = $1")
            .bind(jordan)
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let account: Uuid = sqlx::query_scalar("SELECT id FROM accounts LIMIT 1")
        .fetch_one(&db.owner)
        .await
        .unwrap();
    let e = db::players::set_highlight(&mut tx, person, program, "dQw4w9WgXcQ", "x", account).await;
    assert!(e.is_err());
}
