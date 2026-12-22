//! Two real server containers behind a load balancer (design §15).
//! Skipped by plain `cargo test`; run by compose.two-servers.yml in CI.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;

const PROGRAM: &str = "01940000-0000-7000-8000-000000000010";

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
#[ignore = "needs compose.two-servers.yml"]
async fn two_servers_share_the_work_safely() {
    let lb = std::env::var("LB_URL").unwrap();
    let dbp = sqlx::PgPool::connect(&std::env::var("CHECK_DB_URL").unwrap())
        .await
        .unwrap();
    let client = reqwest::Client::new();

    // Wait until both servers are up behind the load balancer.
    let mut names = BTreeSet::new();
    for _ in 0..120 {
        if let Ok(r) = client.get(format!("{lb}/readyz")).send().await
            && let Ok(v) = r.json::<serde_json::Value>().await
            && let Some(n) = v["server"].as_str()
        {
            names.insert(n.to_owned());
        }
        if names.len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(names.len(), 2, "both servers answer: {names:?}");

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

    // Both servers' workers drain the job queue without doubling anything.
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
    println!("two-server check passed: {names:?}");
}
