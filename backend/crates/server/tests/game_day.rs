//! Game day, end to end: what guests, players and managers each see, and
//! attacks on the live scorebook.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::manual_is_multiple_of
)]
mod common;

use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

const FALCONS: &str = "01940000-0000-7000-8000-000000000002";

struct Setup {
    game: Uuid,
    jordan_roster: Uuid,
    sam_roster: Uuid,
}

/// Bomb Dogs (home) vs Falcons, starting in half an hour. Jordan plays for the Bomb Dogs, Sam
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
        .bind(number as i16)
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

async fn player<'a>(srv: &'a TestServer, email: &str) -> User<'a> {
    srv.verified_account(email).await;
    srv.login(email, PASSWORD).await.1.unwrap()
}

fn text(v: &Value) -> String {
    v.to_string()
}

#[tokio::test]
async fn guests_see_first_names_and_initials_only() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let s = setup(&db).await;

    let (team, headers) = srv.get("/api/v1/teams/macomb-bomb-dogs").await;
    assert_eq!(team.status, 200, "{}", team.body);
    assert!(
        headers
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("public")
    );
    let t = text(&team.body);
    assert!(t.contains("Jordan R.") && t.contains("Casey L."), "{t}");
    for secret in [
        "Rivers",
        "Michael",
        "Lane",
        "example.com",
        "+1586",
        "person_id",
        "1990",
    ] {
        assert!(!t.contains(secret), "guest team page leaked {secret}: {t}");
    }
    assert_eq!(team.body["roster"][0]["position"], "PG");

    let (game, _) = srv.get(&format!("/api/v1/games/{}", s.game)).await;
    assert_eq!(game.status, 200, "{}", game.body);
    let g = text(&game.body);
    assert!(g.contains("Sam O."), "{g}");
    for secret in ["Rivers", "Okafor", "example.com", "person_id"] {
        assert!(!g.contains(secret), "guest game page leaked {secret}");
    }

    // Unknown or malformed addresses look the same.
    assert_eq!(srv.get("/api/v1/teams/no-such-team").await.0.status, 404);
    assert_eq!(srv.get("/api/v1/teams/..%2F..%2Fetc").await.0.status, 404);
    assert_eq!(
        srv.get(&format!("/api/v1/games/{}", Uuid::now_v7()))
            .await
            .0
            .status,
        404
    );
    assert_eq!(srv.get("/api/v1/games/not-a-uuid").await.0.status, 404);

    // The team-only view: not for guests or other teams; full names for teammates.
    let (r, _) = srv.get("/api/v1/teams/macomb-bomb-dogs/inside").await;
    assert_eq!(r.status, 401);
    let mut sam = player(&srv, "sam@example.com").await;
    assert_eq!(
        sam.get("/api/v1/teams/macomb-bomb-dogs/inside")
            .await
            .status,
        404
    );
    let mut fan = player(&srv, "fan@example.com").await;
    assert_eq!(
        fan.get("/api/v1/teams/macomb-bomb-dogs/inside")
            .await
            .status,
        404
    );
    let mut jordan = player(&srv, "jordan@example.com").await;
    let r = jordan.get("/api/v1/teams/macomb-bomb-dogs/inside").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["role"], "player");
    assert_eq!(r.body["me"], s.jordan_roster.to_string());
    assert!(text(&r.body).contains("Casey Lane"));
    assert!(
        !text(&r.body).contains("example.com"),
        "no emails for teammates"
    );
    assert!(
        r.body["games"][0].get("in").is_none(),
        "players see counts, not lists"
    );
}

#[tokio::test]
async fn only_scorekeepers_score_and_only_while_live() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let s = setup(&db).await;
    let g = s.game;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut falcons = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    db.forget_used_codes().await;
    let mut gary = admin_user(&srv, &db, "gary@example.com", Some("gary-bulldogs")).await;
    let mut fan = player(&srv, "fan@example.com").await;
    let mut jordan = player(&srv, "jordan@example.com").await;
    let basket = |side: &str, roster: Option<Uuid>, points: Value| json!({ "side": side, "roster_id": roster, "points": points });
    let book = format!("/api/v1/games/{g}/scorebook");
    let add = format!("/api/v1/games/{g}/baskets");
    let clock = format!("/api/v1/games/{g}/clock");

    // Strangers, players and other teams' admins can't see or use the scorebook.
    for u in [&mut fan, &mut jordan, &mut gary] {
        assert_eq!(u.get(&book).await.status, 404);
        assert_eq!(
            u.post(&add, &basket("home", None, json!(2))).await.status,
            404
        );
        assert_eq!(
            u.post(&clock, &json!({ "action": "start" })).await.status,
            404
        );
    }
    // Not live yet: no points.
    assert_eq!(coach.get(&book).await.status, 200);
    assert_eq!(
        coach
            .post(&add, &basket("home", None, json!(2)))
            .await
            .status,
        409
    );
    let r = coach.post(&clock, &json!({ "action": "start" })).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["game"]["status"], "live");
    assert_eq!(r.body["game"]["period_label"], "Q1");

    // Bad baskets are refused before anything is saved.
    for bad in [
        json!(0),
        json!(-2),
        json!(4),
        json!(100),
        json!(2.5),
        json!("3"),
        json!(null),
    ] {
        let r = coach.post(&add, &basket("home", None, bad.clone())).await;
        assert_eq!(r.status, 422, "{bad}: {}", r.body);
    }
    let r = coach
        .post(
            &add,
            &json!({ "side": "home", "roster_id": null, "points": 2, "team_id": FALCONS }),
        )
        .await;
    assert_eq!(r.status, 422, "no extra fields");
    let r = coach.post(&add, &basket("sideline", None, json!(2))).await;
    assert_eq!(r.status, 422);
    // Sam plays for the Falcons: he can't score for the Bomb Dogs.
    let r = coach
        .post(&add, &basket("home", Some(s.sam_roster), json!(3)))
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM score_events").await, 0);

    // Either team's admins can score.
    let r = coach
        .post(&add, &basket("home", Some(s.jordan_roster), json!(3)))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["home_score"], 3);
    let r = falcons
        .post(&add, &basket("away", Some(s.sam_roster), json!(2)))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["away_score"], 2);

    // A volunteer scorekeeper, handed this game only.
    let mut volunteer = player(&srv, "table@example.com").await;
    assert_eq!(
        volunteer
            .post(&add, &basket("home", None, json!(1)))
            .await
            .status,
        404
    );
    let keepers = format!("/api/v1/admin/games/{g}/scorekeepers");
    assert_eq!(
        gary.post(&keepers, &json!({ "email": "table@example.com" }))
            .await
            .status,
        404
    );
    let r = coach
        .post(&keepers, &json!({ "email": "nobody@example.com" }))
        .await;
    assert_eq!(r.status, 422, "no such account");
    let r = coach
        .post(&keepers, &json!({ "email": "table@example.com" }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let volunteer_id = r.body["account_id"].as_str().unwrap().to_owned();
    let r = volunteer.post(&add, &basket("home", None, json!(1))).await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["home_score"], 4);
    // Scorekeepers can't reopen a finished game; admins can.
    assert_eq!(
        volunteer
            .post(&clock, &json!({ "action": "end" }))
            .await
            .status,
        200
    );
    assert_eq!(
        volunteer
            .post(&add, &basket("home", None, json!(2)))
            .await
            .status,
        409
    );
    assert_eq!(
        volunteer
            .post(&clock, &json!({ "action": "reopen" }))
            .await
            .status,
        403
    );
    // Reopening a finished game is league work (Ben's rule), not the team's.
    assert_eq!(
        coach
            .post(&clock, &json!({ "action": "reopen" }))
            .await
            .status,
        403
    );
    assert_eq!(coach.get(&book).await.body["can_reopen"], false);
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    assert_eq!(league.get(&book).await.body["can_reopen"], true);
    assert_eq!(
        league
            .post(&clock, &json!({ "action": "reopen" }))
            .await
            .status,
        200
    );
    // Taking the scorebook back.
    let r = coach.delete(&format!("{keepers}/{volunteer_id}")).await;
    assert_eq!(r.status, 204);
    assert_eq!(
        volunteer
            .post(&add, &basket("home", None, json!(1)))
            .await
            .status,
        404
    );

    // The public scoreboard agrees.
    let (r, headers) = srv.get(&format!("/api/v1/games/{g}")).await;
    assert_eq!(r.body["game"]["home"]["score"], 4);
    assert_eq!(r.body["game"]["away"]["score"], 2);
    assert_eq!(
        r.body["box"]["home"]["team_points"], 1,
        "the volunteer's uncredited point"
    );
    assert!(
        headers
            .get("cache-control")
            .unwrap()
            .to_str()
            .unwrap()
            .contains("max-age=2")
    );
}

/// A tiny repeatable random-number source for the test below.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[tokio::test]
async fn the_score_is_always_the_sum_of_its_baskets() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let s = setup(&db).await;
    let g = s.game;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut falcons = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    assert_eq!(
        coach
            .post(
                &format!("/api/v1/games/{g}/clock"),
                &json!({ "action": "start" })
            )
            .await
            .status,
        200
    );
    let add = format!("/api/v1/games/{g}/baskets");

    // 120 random taps and undos from two scorekeepers.
    let mut rng = Rng(0x5eed_1234_abcd_0001);
    let mut ids: Vec<String> = Vec::new();
    let mut quarter = 1;
    for _ in 0..120 {
        let roll = rng.next();
        let who = if roll % 2 == 0 {
            &mut coach
        } else {
            &mut falcons
        };
        if roll % 7 == 0 && !ids.is_empty() {
            let pick = ids.swap_remove((rng.next() as usize) % ids.len());
            let r = who.post(&format!("{add}/{pick}/undo"), &json!({})).await;
            assert_eq!(r.status, 200, "{}", r.body);
            // Undoing twice finds nothing the second time.
            assert_eq!(
                who.post(&format!("{add}/{pick}/undo"), &json!({}))
                    .await
                    .status,
                404
            );
        } else {
            let home = rng.next() % 2 == 0;
            let roster = match (home, rng.next() % 3) {
                (_, 0) => None,
                (true, _) => Some(s.jordan_roster),
                (false, _) => Some(s.sam_roster),
            };
            let points = 1 + rng.next() % 3;
            let r = who
                .post(&add, &json!({ "side": if home { "home" } else { "away" }, "roster_id": roster, "points": points }))
                .await;
            assert_eq!(r.status, 201, "{}", r.body);
            ids.push(r.body["id"].as_str().unwrap().to_owned());
        }
        if rng.next() % 25 == 0 && quarter < 8 {
            quarter += 1;
            assert_eq!(
                coach
                    .post(
                        &format!("/api/v1/games/{g}/clock"),
                        &json!({ "action": "next_period" })
                    )
                    .await
                    .status,
                200
            );
        }
    }

    // Going past the 4th overtime is refused.
    while quarter < 8 {
        quarter += 1;
        assert_eq!(
            coach
                .post(
                    &format!("/api/v1/games/{g}/clock"),
                    &json!({ "action": "next_period" })
                )
                .await
                .status,
            200
        );
    }
    assert_eq!(
        coach
            .post(
                &format!("/api/v1/games/{g}/clock"),
                &json!({ "action": "next_period" })
            )
            .await
            .status,
        409
    );

    // A retried tap (same Idempotency-Key) counts once.
    let before = db.count("SELECT count(*) FROM score_events").await;
    let k = key().to_string();
    for _ in 0..3 {
        let r = coach
            .send_with(
                reqwest::Method::POST,
                &add,
                Some(
                    json!({ "side": "home", "roster_id": null, "points": 3 })
                        .to_string()
                        .into_bytes(),
                ),
                "application/json",
                &[("idempotency-key", &k)],
            )
            .await;
        assert_eq!(r.status, 201);
    }
    assert_eq!(
        db.count("SELECT count(*) FROM score_events").await,
        before + 1
    );

    // The scoreboard equals the sum of baskets that weren't undone.
    let check = format!(
        "SELECT count(*) FROM games g WHERE g.id = '{g}'
           AND g.home_score = (SELECT coalesce(sum(points), 0) FROM score_events WHERE game_id = g.id AND team_id = g.home_team_id AND voided_at IS NULL)
           AND g.away_score = (SELECT coalesce(sum(points), 0) FROM score_events WHERE game_id = g.id AND team_id = g.away_team_id AND voided_at IS NULL)"
    );
    assert_eq!(db.count(&check).await, 1);
    // And the public box score adds up to it.
    let (r, _) = srv.get(&format!("/api/v1/games/{g}")).await;
    for side in ["home", "away"] {
        let players: i64 = r.body["box"][side]["players"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["points"].as_i64().unwrap())
            .sum();
        let team = r.body["box"][side]["team_points"].as_i64().unwrap();
        assert_eq!(
            players + team,
            r.body["game"][side]["score"].as_i64().unwrap(),
            "{side}"
        );
        let quarters: i64 = r.body["periods"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p[side].as_i64().unwrap())
            .sum();
        assert_eq!(
            quarters,
            r.body["game"][side]["score"].as_i64().unwrap(),
            "{side} quarters"
        );
    }

    // Nobody can type a different score over a scored game, not even the league.
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let r = league.get("/api/v1/admin/games").await;
    let row = r.body["games"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["id"] == g.to_string())
        .unwrap()
        .clone();
    let r = league
        .put(
            &format!("/api/v1/admin/games/{g}"),
            &json!({ "away_team_id": FALCONS, "starts_at": row["starts_at"], "venue": row["venue"],
                     "status": "live", "home_score": 450, "away_score": 0 }),
        )
        .await;
    assert_eq!(r.status, 409, "{}", r.body);

    // The database refuses the same things even if the server had a bug (as the app login).
    let app = sqlx::PgPool::connect(&db.app_url).await.unwrap();
    for sql in [
        format!("UPDATE score_events SET points = 3 WHERE game_id = '{g}'"),
        format!("DELETE FROM score_events WHERE game_id = '{g}'"),
        format!("UPDATE games SET home_score = 999 WHERE id = '{g}'"),
        format!("INSERT INTO score_events (id, game_id, team_id, points, period, created_by)
                 SELECT gen_random_uuid(), '{g}', '{BOMB_DOGS}', 4, 1, id FROM accounts LIMIT 1"),
        format!("INSERT INTO score_events (id, game_id, team_id, points, period, created_by)
                 SELECT gen_random_uuid(), '{g}', '{BOMB_DOGS}', 2, 1, id FROM accounts WHERE email = 'nobody-here@example.com'
                 UNION ALL SELECT gen_random_uuid(), '{g}', '01940000-0000-7000-8000-000000000003', 2, 1, id FROM accounts WHERE email = 'coach@example.com'"),
        format!("SELECT lba_game_clock('{g}', (SELECT id FROM accounts WHERE email = 'jordan-not-here@example.com'), 'end')"),
    ] {
        let before = db.count(&check).await;
        let r = sqlx::raw_sql(sqlx::AssertSqlSafe(sql.clone())).execute(&app).await;
        let rows = r.as_ref().map(|d| d.rows_affected()).unwrap_or(0);
        assert!(r.is_err() || rows == 0, "database allowed: {sql}");
        assert_eq!(db.count(&check).await, before);
    }
    // Ending the game freezes the scorebook.
    assert_eq!(
        coach
            .post(
                &format!("/api/v1/games/{g}/clock"),
                &json!({ "action": "end" })
            )
            .await
            .status,
        200
    );
    let some = db
        .count(&format!(
            "SELECT count(*) FROM score_events WHERE game_id = '{g}' AND voided_at IS NULL"
        ))
        .await;
    assert!(some > 0);
    let r = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "UPDATE score_events SET voided_at = now(), voided_by = created_by WHERE game_id = '{g}' AND voided_at IS NULL"
    )))
    .execute(&app)
    .await;
    assert!(r.is_err(), "can't undo after the final whistle");
}

#[tokio::test]
async fn players_answer_only_for_themselves_and_notes_stay_in_the_team() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let s = setup(&db).await;
    let g = s.game;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut falcons = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    let mut jordan = player(&srv, "jordan@example.com").await;
    let mut casey = player(&srv, "casey@example.com").await;
    let mut fan = player(&srv, "fan@example.com").await;
    let answer = format!("/api/v1/games/{g}/availability");

    assert_eq!(
        fan.put(&answer, &json!({ "status": "in" })).await.status,
        404
    );
    assert_eq!(
        jordan
            .put(&answer, &json!({ "status": "maybe" }))
            .await
            .status,
        422
    );
    assert_eq!(
        jordan
            .put(
                &answer,
                &json!({ "status": "in", "person_id": Uuid::now_v7() })
            )
            .await
            .status,
        422
    );
    assert_eq!(
        jordan.put(&answer, &json!({ "status": "in" })).await.status,
        200
    );
    assert_eq!(
        casey.put(&answer, &json!({ "status": "out" })).await.status,
        200
    );
    assert_eq!(
        casey.put(&answer, &json!({ "status": "in" })).await.status,
        200,
        "can change their mind"
    );
    assert_eq!(
        db.count("SELECT count(*) FROM player_availability").await,
        2
    );

    let r = jordan.get("/api/v1/teams/macomb-bomb-dogs/inside").await;
    assert_eq!(r.body["games"][0]["mine"], "in");
    assert_eq!(r.body["games"][0]["in_count"], 2);
    let r = coach.get("/api/v1/teams/macomb-bomb-dogs/inside").await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["role"], "manager");
    assert_eq!(r.body["games"][0]["in"].as_array().unwrap().len(), 2);

    // Notes: managers of this team only; readable by this team only.
    let notes = format!("/api/v1/admin/teams/{BOMB_DOGS}/notes");
    assert_eq!(
        falcons
            .post(&notes, &json!({ "body": "Their plays" }))
            .await
            .status,
        404
    );
    // A player on the team can read notes but not send them.
    let r = jordan
        .post(&notes, &json!({ "body": "Players can't post" }))
        .await;
    assert!(
        r.status == 401 || r.status == 403 || r.status == 404,
        "{}",
        r.status
    );
    assert_eq!(coach.post(&notes, &json!({ "body": "" })).await.status, 422);
    assert_eq!(
        coach
            .post(&notes, &json!({ "body": "x".repeat(1001) }))
            .await
            .status,
        422
    );
    let r = coach
        .post(
            &notes,
            &json!({ "body": "Arrive 30 minutes early. Wear black.", "game_id": g }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let note = r.body["id"].as_str().unwrap().to_owned();
    let r = jordan.get("/api/v1/teams/macomb-bomb-dogs/inside").await;
    assert!(text(&r.body).contains("Wear black"));
    let (public, _) = srv.get("/api/v1/teams/macomb-bomb-dogs").await;
    assert!(
        !text(&public.body).contains("Wear black"),
        "notes never go public"
    );
    assert_eq!(
        falcons
            .delete(&format!("/api/v1/admin/notes/{note}"))
            .await
            .status,
        404
    );
    assert_eq!(
        coach
            .delete(&format!("/api/v1/admin/notes/{note}"))
            .await
            .status,
        204
    );

    // Numbers and positions: managers of this team only, and no duplicate numbers.
    let r = falcons
        .put(
            &format!("/api/v1/admin/roster/{}", s.jordan_roster),
            &json!({ "jersey_number": 1, "position": "center" }),
        )
        .await;
    assert_eq!(r.status, 404);
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{}", s.jordan_roster),
            &json!({ "jersey_number": 11, "position": "center" }),
        )
        .await;
    assert_eq!(r.status, 422, "Casey already wears 11: {}", r.body);
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{}", s.jordan_roster),
            &json!({ "jersey_number": 100, "position": "center" }),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{}", s.jordan_roster),
            &json!({ "jersey_number": 5, "position": "goalie" }),
        )
        .await;
    assert_eq!(r.status, 422);
    let r = coach
        .put(
            &format!("/api/v1/admin/roster/{}", s.jordan_roster),
            &json!({ "jersey_number": 5, "position": "center" }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);

    // Once the game starts, answers close.
    assert_eq!(
        coach
            .post(
                &format!("/api/v1/games/{g}/clock"),
                &json!({ "action": "start" })
            )
            .await
            .status,
        200
    );
    assert_eq!(
        jordan
            .put(&answer, &json!({ "status": "out" }))
            .await
            .status,
        404
    );
}

#[tokio::test]
async fn coaches_start_on_time_and_only_the_home_coach_sets_tickets() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let g = setup(&db).await.game; // Bomb Dogs at home
    sqlx::query("UPDATE games SET starts_at = now() + interval '1 day'")
        .execute(&db.owner)
        .await
        .unwrap();
    let mut home = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut away = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    let clock = format!("/api/v1/games/{g}/clock");
    let r = home.post(&clock, &json!({ "action": "start" })).await;
    assert_eq!(r.status, 409, "{}", r.body);

    let path = format!("/api/v1/admin/games/{g}/tickets");
    let body = json!({ "capacity": 100, "max_per_order": 8, "price_cents": 1000 });
    assert_eq!(away.put(&path, &body).await.status, 403);
    assert_eq!(home.put(&path, &body).await.status, 200);
}
