//! Three real server containers behind a load balancer (design §15, §23).
//! Skipped by plain `cargo test`; run by compose.two-servers.yml in CI.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{BOMB_DOGS, PASSWORD, TestServer};
use serde_json::json;
use server::mailer::Mailer;
use server::worker::Worker;
use std::collections::BTreeSet;
use std::time::Duration;

const PROGRAM: &str = "01940000-0000-7000-8000-000000000010";

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "needs compose.two-servers.yml"]
async fn the_servers_share_the_work_safely() {
    let lb = std::env::var("LB_URL").unwrap();
    let dbp = sqlx::PgPool::connect(&std::env::var("CHECK_DB_URL").unwrap())
        .await
        .unwrap();
    let client = reqwest::Client::new();

    // Wait until all the servers are up behind the load balancer.
    let mut names = BTreeSet::new();
    for _ in 0..120 {
        if let Ok(r) = client.get(format!("{lb}/readyz")).send().await
            && let Ok(v) = r.json::<serde_json::Value>().await
            && let Some(n) = v["server"].as_str()
        {
            names.insert(n.to_owned());
        }
        if names.len() == 3 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(names.len(), 3, "every server answers: {names:?}");

    sqlx::query("UPDATE programs SET capacity = 5, spots_left = 5")
        .execute(&dbp)
        .await
        .unwrap();
    let mut tasks = Vec::new();
    for i in 0..100 {
        let client = client.clone();
        let lb = lb.clone();
        tasks.push(tokio::spawn(async move {
            let body = json!({
                "program_id": PROGRAM,
                "player": { "full_name": "Lb Tester", "email": format!("lb{i}@example.com"), "phone": "5865550123", "date_of_birth": "1990-01-01" },
                "emergency_contact": { "full_name": "Em Contact", "phone": "5865550124" },
                "signature": { "typed_name": "Lb Tester", "consent_to_esign": true,
                  "document_ids": ["01940000-0000-7000-8000-000000000020", "01940000-0000-7000-8000-000000000021"] },
                "turnstile_token": "t"
            });
            let key = uuid::Uuid::now_v7().to_string();
            loop {
                let r = client
                    .post(format!("{lb}/api/v1/registrations"))
                    .header("origin", "http://lba.test")
                    .header("idempotency-key", &key)
                    .json(&body)
                    .send()
                    .await
                    .unwrap();
                let s = r.status().as_u16();
                if s != 503 {
                    return s;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }));
    }
    let mut statuses = Vec::new();
    for t in tasks {
        statuses.push(t.await.unwrap());
    }
    assert_eq!(
        statuses.iter().filter(|s| **s == 202).count(),
        5,
        "{statuses:?}"
    );
    assert_eq!(statuses.iter().filter(|s| **s == 409).count(), 95);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM registrations")
        .fetch_one(&dbp)
        .await
        .unwrap();
    assert_eq!(rows, 5);

    // All the servers' workers drain the job queue without doubling anything.
    for _ in 0..60 {
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM jobs WHERE status <> 'done'")
            .fetch_one(&dbp)
            .await
            .unwrap();
        if left == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM email_links")
        .fetch_one(&dbp)
        .await
        .unwrap();
    assert_eq!(links, 5, "one confirm link per sign-up");
    a_photo_is_served_by_every_server(&lb, &dbp).await;
    println!("several-server check passed: {names:?}");
}

/// No server has a folder the others can see, so this only works if the
/// upload really went to the shared store.
async fn a_photo_is_served_by_every_server(lb: &str, dbp: &sqlx::PgPool) {
    // The shared test helpers, pointed at the load balancer. Its worker and
    // mail box are never used: the real servers do that work.
    let srv = TestServer {
        base: lb.to_owned(),
        mail: std::sync::Arc::default(),
        worker: Worker {
            pools: db::Pools {
                write: dbp.clone(),
                read: dbp.clone(),
            },
            mailer: Mailer::Capture(std::sync::Arc::default()),
            site_url: common::ORIGIN.into(),
            league_email: "league@lba.test".into(),
            payments: api::payments::Payments::Fake,
            media: api::media::MediaStore::Local(std::env::temp_dir()),
            cache: api::cache::Cache::Off,
        },
        client: reqwest::Client::new(),
        cache: api::cache::Cache::Off,
    };
    let email = "coach@example.com";
    let account = json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" });
    let r = srv.post("/api/v1/accounts", &account, common::key()).await;
    assert_eq!(r.status, 202, "{}", r.body);
    // The confirmation email only reaches the servers' logs; skip it.
    sqlx::query("UPDATE accounts SET email_verified_at = now()")
        .execute(dbp)
        .await
        .unwrap();
    db::admin::bootstrap_grant(dbp, email, Some("macomb-bomb-dogs"))
        .await
        .unwrap()
        .unwrap();
    let (_, user) = srv.login(email, PASSWORD).await;
    let mut coach = user.unwrap();
    coach.enable_two_step().await;

    let img = image::DynamicImage::ImageRgb8(image::RgbImage::new(40, 20));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let upload = format!("/api/v1/admin/teams/{BOMB_DOGS}/photos?alt_text=Practice");
    let queued = coach
        .send_with(
            reqwest::Method::POST,
            &upload,
            Some(png.into_inner()),
            "image/png",
            &[],
        )
        .await;
    assert_eq!(queued.status, 202, "{}", queued.body);
    let id = queued.body["id"].as_str().unwrap();
    let status = format!("/api/v1/admin/uploads/{id}");
    let mut done = coach.get(&status).await;
    for _ in 0..60 {
        if done.body["status"] != "queued" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
        done = coach.get(&status).await;
    }
    assert_eq!(done.body["status"], "ready", "{}", done.body);
    let url = done.body["url"].as_str().unwrap();
    let photo = done.body["result_id"].as_str().unwrap();

    let ask = async |server: &str| {
        srv.client
            .get(format!("http://{server}:8080{url}"))
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    };
    for server in ["server-a", "server-b", "server-c"] {
        assert_eq!(ask(server).await, 200, "{server}");
    }
    let r = coach.delete(&format!("/api/v1/admin/photos/{photo}")).await;
    assert_eq!(r.status, 204, "{}", r.body);
    for server in ["server-a", "server-b", "server-c"] {
        assert_eq!(ask(server).await, 404, "{server}");
    }
}
