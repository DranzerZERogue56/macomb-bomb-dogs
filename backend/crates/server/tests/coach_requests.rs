//! Coaches propose games, ask for score fixes and add videos (design §13m).
//! The league decides; nothing goes on the schedule or the score without it.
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

/// Bomb Dogs (home) vs Falcons, `days` from now.
async fn game(db: &TestDb, days: i32) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2::uuid, $3::uuid, $4::uuid, now() + ($5::int * interval '1 day'), 'Macomb Sports Center')",
    )
    .bind(id)
    .bind(PROGRAM)
    .bind(BOMB_DOGS)
    .bind(FALCONS)
    .bind(days)
    .execute(&db.owner)
    .await
    .unwrap();
    id
}

async fn player_on(db: &TestDb, team: &str, name: &str, email: &str, number: i16) -> Uuid {
    let person = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO people (id, email, full_name, phone, date_of_birth, email_verified_at)
         VALUES ($1, $2, $3, '+15865550123', '1990-05-01', now())",
    )
    .bind(person)
    .bind(email)
    .bind(name)
    .execute(&db.owner)
    .await
    .unwrap();
    let entry = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO roster_entries (id, team_id, program_id, person_id, jersey_number)
         VALUES ($1, $2::uuid, $3::uuid, $4, $5)",
    )
    .bind(entry)
    .bind(team)
    .bind(PROGRAM)
    .bind(person)
    .bind(number)
    .execute(&db.owner)
    .await
    .unwrap();
    entry
}

fn mails(srv: &TestServer, to: &str, marker: &str) -> usize {
    srv.mail
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m.to == to && (m.subject.contains(marker) || m.body.contains(marker)))
        .count()
}

fn in_days(days: i64) -> String {
    (time::OffsetDateTime::now_utc() + time::Duration::days(days))
        .replace_nanosecond(0)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap()
}

#[tokio::test]
async fn coaches_propose_games_and_the_league_decides() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut falcons = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let propose = |team: &str| format!("/api/v1/admin/teams/{team}/game-proposals");
    let when = in_days(10);
    let good = json!({ "program_id": PROGRAM, "opponent_team_id": FALCONS, "home": true,
                       "starts_at": when, "venue": "Macomb Sports Center", "note": "Our gym is free that night." });

    // Bad proposals: the past, playing yourself, someone else's team, no gym.
    let mut past = good.clone();
    past["starts_at"] = json!(in_days(-1));
    let r = coach.post(&propose(BOMB_DOGS), &past).await;
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(r.body["error"]["fields"][0]["field"], "starts_at");
    let mut itself = good.clone();
    itself["opponent_team_id"] = json!(BOMB_DOGS);
    assert_eq!(coach.post(&propose(BOMB_DOGS), &itself).await.status, 422);
    assert_eq!(coach.post(&propose(FALCONS), &good).await.status, 404);
    let mut no_gym = good.clone();
    no_gym["venue"] = json!(" ");
    assert_eq!(coach.post(&propose(BOMB_DOGS), &no_gym).await.status, 422);

    // A good one, once. The league and the other coach hear about it.
    let before = db.count("SELECT count(*) FROM games").await;
    let r = coach.post(&propose(BOMB_DOGS), &good).await;
    assert_eq!(r.status, 201, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_owned();
    assert_eq!(coach.post(&propose(BOMB_DOGS), &good).await.status, 409);
    srv.drain_jobs().await;
    assert_eq!(mails(&srv, "league@lba.test", "propose a game"), 1);
    assert_eq!(mails(&srv, "falcons@example.com", "propose a game"), 1);
    assert_eq!(
        db.count("SELECT count(*) FROM games").await,
        before,
        "not on the schedule yet"
    );

    // Both coaches see it; only the league answers it.
    let list = "/api/v1/admin/schedule/proposals";
    assert_eq!(
        coach.get(list).await.body["proposals"][0]["status"],
        "pending"
    );
    assert_eq!(
        falcons.get(list).await.body["proposals"][0]["team"],
        "Macomb Bomb Dogs"
    );
    let answer = format!("{list}/{id}");
    assert_eq!(
        coach
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        403
    );
    assert_eq!(
        falcons
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        403
    );
    let r = league
        .post(
            &answer,
            &json!({ "approve": true, "answer": "See you there." }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    let game_id = r.body["game_id"].as_str().unwrap().to_owned();
    assert_eq!(
        db.count(&format!(
            "SELECT count(*) FROM games WHERE id = '{game_id}' AND home_team_id = '{BOMB_DOGS}'
               AND away_team_id = '{FALCONS}' AND venue = 'Macomb Sports Center'"
        ))
        .await,
        1
    );
    // Not twice.
    assert_eq!(
        league
            .post(&answer, &json!({ "approve": false }))
            .await
            .status,
        409
    );
    srv.drain_jobs().await;
    assert_eq!(mails(&srv, "coach@example.com", "Approved:"), 1);
    assert_eq!(mails(&srv, "falcons@example.com", "Approved:"), 1);

    // A declined one adds no game; the database keeps every proposal.
    let mut away = good.clone();
    away["home"] = json!(false);
    away["opponent_team_id"] = json!(BOMB_DOGS);
    away["starts_at"] = json!(in_days(12));
    let r = falcons.post(&propose(FALCONS), &away).await;
    assert_eq!(r.status, 201, "{}", r.body);
    let id2 = r.body["id"].as_str().unwrap().to_owned();
    let r = league
        .post(
            &format!("{list}/{id2}"),
            &json!({ "approve": false, "answer": "Gym is booked." }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(db.count("SELECT count(*) FROM games").await, before + 1);
    let gone = sqlx::query("DELETE FROM game_proposals")
        .execute(&db.owner)
        .await;
    assert!(gone.is_err(), "proposals are kept");
}

#[tokio::test]
async fn coaches_ask_for_exact_score_fixes_and_the_league_approves() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let g = game(&db, 0).await; // starting now
    let jordan = player_on(&db, BOMB_DOGS, "Jordan Rivers", "jordan@example.com", 23).await;
    let riley = player_on(&db, BOMB_DOGS, "Riley Stone", "riley@example.com", 4).await;
    let sam = player_on(&db, FALCONS, "Sam Okafor", "sam@example.com", 7).await;
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    db.forget_used_codes().await;
    let mut falcons = admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await;
    db.forget_used_codes().await;
    let mut league = admin_user(&srv, &db, "league@example.com", None).await;
    let clock = format!("/api/v1/games/{g}/clock");
    let add = format!("/api/v1/games/{g}/baskets");
    let ask = format!("/api/v1/admin/games/{g}/fix-requests");
    let to_riley = |basket: &str| {
        json!({ "basket_id": basket, "remove": false, "team_id": BOMB_DOGS, "roster_id": riley,
                "points": 2, "period": 1, "reason": "Riley scored it, not Jordan." })
    };

    // Not before the game has started.
    assert_eq!(
        coach
            .post(&ask, &to_riley(&Uuid::now_v7().to_string()))
            .await
            .status,
        409
    );
    assert_eq!(
        coach
            .post(&clock, &json!({ "action": "start" }))
            .await
            .status,
        200
    );
    coach
        .post(
            &add,
            &json!({ "side": "home", "roster_id": jordan, "points": 2 }),
        )
        .await;
    coach
        .post(
            &add,
            &json!({ "side": "away", "roster_id": sam, "points": 3 }),
        )
        .await;
    assert_eq!(
        coach.post(&clock, &json!({ "action": "end" })).await.status,
        200
    );
    let r = coach.get(&format!("/api/v1/admin/games/{g}/history")).await;
    assert_eq!(r.body["can_ask"], true);
    assert_eq!(r.body["can_fix"], false);
    let basket = r.body["baskets"][0]["id"].as_str().unwrap().to_owned();

    // A reason is required; quarters not played and other teams' players are refused.
    let mut no_reason = to_riley(&basket);
    no_reason["reason"] = json!(" ");
    assert_eq!(coach.post(&ask, &no_reason).await.status, 422);
    let mut q5 = to_riley(&basket);
    q5["period"] = json!(5);
    assert_eq!(coach.post(&ask, &q5).await.status, 422);
    let mut wrong = to_riley(&basket);
    wrong["roster_id"] = json!(sam);
    assert_eq!(coach.post(&ask, &wrong).await.status, 422);
    // A league admin fixes directly instead.
    assert_eq!(league.post(&ask, &to_riley(&basket)).await.status, 409);

    // The ask, once per basket. Nothing changes until the league approves.
    let r = coach.post(&ask, &to_riley(&basket)).await;
    assert_eq!(r.status, 201, "{}", r.body);
    let id = r.body["id"].as_str().unwrap().to_owned();
    assert_eq!(coach.post(&ask, &to_riley(&basket)).await.status, 409);
    srv.drain_jobs().await;
    assert_eq!(mails(&srv, "league@lba.test", "asked for a score fix"), 1);
    assert_eq!(
        mails(&srv, "falcons@example.com", "asked for a score fix"),
        1
    );
    assert_eq!(db.count("SELECT count(*) FROM score_corrections").await, 0);

    // The other team's coach sees it but can't answer it.
    let list = "/api/v1/admin/scores/fix-requests";
    let seen = falcons.get(list).await;
    assert_eq!(seen.body["requests"][0]["old_player"], "Jordan Rivers");
    assert_eq!(seen.body["requests"][0]["new_player"], "Riley Stone");
    let answer = format!("{list}/{id}");
    assert_eq!(
        falcons
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        403
    );
    assert_eq!(
        coach
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        403
    );

    // The league approves: the basket moves to Riley, with the coach's reason.
    let r = league.post(&answer, &json!({ "approve": true })).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["home_score"], 2);
    assert_eq!(r.body["away_score"], 3);
    assert_eq!(
        db.count(
            "SELECT count(*) FROM score_corrections WHERE reason = 'Coach request: Riley scored it, not Jordan.'"
        )
        .await,
        1
    );
    let h = league
        .get(&format!("/api/v1/admin/games/{g}/history"))
        .await;
    let counted: Vec<_> = h.body["baskets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|b| b["voided_at"].is_null())
        .map(|b| b["player"].as_str().unwrap_or("").to_owned())
        .collect();
    assert!(counted.contains(&"Riley Stone".to_owned()), "{counted:?}");
    assert!(
        !counted.contains(&"Jordan Rivers".to_owned()),
        "{counted:?}"
    );
    assert_eq!(
        league
            .post(&answer, &json!({ "approve": true }))
            .await
            .status,
        409
    );
    srv.drain_jobs().await;
    assert_eq!(mails(&srv, "coach@example.com", "Score fixed"), 1);

    // The Falcons coach reports a missed free throw; the league declines it.
    let r = falcons
        .post(
            &ask,
            &json!({ "basket_id": null, "remove": false, "team_id": FALCONS, "roster_id": sam,
                     "points": 1, "period": 1, "reason": "Sam's free throw wasn't counted." }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let id2 = r.body["id"].as_str().unwrap().to_owned();
    let r = league
        .post(
            &format!("{list}/{id2}"),
            &json!({ "approve": false, "answer": "The video shows a miss." }),
        )
        .await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["away_score"], 3, "a declined fix changes nothing");
    srv.drain_jobs().await;
    assert_eq!(
        mails(&srv, "falcons@example.com", "The video shows a miss."),
        1
    );
}

#[tokio::test]
async fn coaches_add_youtube_videos_and_game_film() {
    let db = TestDb::new().await;
    let srv = server(&db, "a").await;
    let upcoming = game(&db, 3).await;
    let played = game(&db, -3).await;
    sqlx::query("UPDATE games SET status = 'final', period = 4, home_score = 50, away_score = 48 WHERE id = $1")
        .bind(played)
        .execute(&db.owner)
        .await
        .unwrap();
    let mut coach = admin_user(&srv, &db, "coach@example.com", Some("macomb-bomb-dogs")).await;
    let add = format!("/api/v1/admin/teams/{BOMB_DOGS}/videos");

    // Only YouTube links; only finished games; only your own team.
    for bad in [
        "https://evil.com/watch?v=dQw4w9WgXcQ",
        "javascript:alert(1)",
        "https://youtube.com/watch?v=short",
    ] {
        let r = coach
            .post(&add, &json!({ "link": bad, "title": "Highlights" }))
            .await;
        assert_eq!(r.status, 422, "{bad}: {}", r.body);
        assert_eq!(r.body["error"]["fields"][0]["field"], "link");
    }
    let r = coach
        .post(&add, &json!({ "link": "https://youtu.be/dQw4w9WgXcQ", "title": "Film", "game_id": upcoming }))
        .await;
    assert_eq!(r.status, 422, "{}", r.body);
    assert_eq!(r.body["error"]["fields"][0]["field"], "game_id");
    let r = coach
        .post(
            &format!("/api/v1/admin/teams/{FALCONS}/videos"),
            &json!({ "link": "https://youtu.be/dQw4w9WgXcQ", "title": "Theirs" }),
        )
        .await;
    assert_eq!(r.status, 404, "{}", r.body);

    // A clip and a game film; only the ID is kept.
    let r = coach
        .post(&add, &json!({ "link": "https://www.youtube.com/shorts/abcdefghijk?si=x", "title": "Dunk of the week" }))
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let clip = r.body["id"].as_str().unwrap().to_owned();
    let r = coach
        .post(
            &add,
            &json!({ "link": "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s", "title": "Full game", "game_id": played }),
        )
        .await;
    assert_eq!(r.status, 201, "{}", r.body);
    let again = coach
        .post(&add, &json!({ "link": "dQw4w9WgXcQ", "title": "Again" }))
        .await;
    assert_eq!(again.status, 422, "{}", again.body);

    let (all, _) = srv.get("/api/v1/videos").await;
    assert_eq!(all.status, 200);
    assert_eq!(all.body["videos"].as_array().unwrap().len(), 2);
    let (film, _) = srv.get(&format!("/api/v1/videos?game_id={played}")).await;
    let film = film.body["videos"].as_array().unwrap().clone();
    assert_eq!(film.len(), 1);
    assert_eq!(film[0]["youtube_id"], "dQw4w9WgXcQ");
    assert_eq!(film[0]["kind"], "game_film");
    assert_eq!(film[0]["home_score"], 50);
    let (bad, _) = srv.get("/api/v1/videos?game_id=nope").await;
    assert_eq!(bad.status, 422);

    // The database refuses a link that isn't a clean ID, even from inside.
    let raw = sqlx::query(
        "INSERT INTO videos (id, team_id, kind, youtube_id, title, added_by)
         SELECT $1, $2::uuid, 'clip', '<script>x</script>', 'x', id FROM accounts LIMIT 1",
    )
    .bind(Uuid::now_v7())
    .bind(BOMB_DOGS)
    .execute(&db.owner)
    .await;
    assert!(raw.is_err());

    // Removing: own team only.
    let mut other = {
        db.forget_used_codes().await;
        admin_user(&srv, &db, "falcons@example.com", Some("midwest-falcons")).await
    };
    assert_eq!(
        other
            .delete(&format!("/api/v1/admin/videos/{clip}"))
            .await
            .status,
        404
    );
    assert_eq!(
        coach
            .delete(&format!("/api/v1/admin/videos/{clip}"))
            .await
            .status,
        204
    );
    let (all, _) = srv.get("/api/v1/videos").await;
    assert_eq!(all.body["videos"].as_array().unwrap().len(), 1);
}
