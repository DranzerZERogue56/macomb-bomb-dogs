//! Test harness: a fresh database per test (real Postgres, real logins with
//! their real permissions) and real servers on random ports.
#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use api::turnstile::Turnstile;
use api::{Config, Environment, Limits};
use serde_json::{Value, json};
use server::mailer::{Mailer, OutgoingEmail};
use server::worker::Worker;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::OnceCell;
use uuid::Uuid;

pub const ORIGIN: &str = "http://lba.test";
pub const PROGRAM: &str = "01940000-0000-7000-8000-000000000010";
pub const WAIVER: &str = "01940000-0000-7000-8000-000000000020";
pub const CONDUCT: &str = "01940000-0000-7000-8000-000000000021";
pub const CONSENT: &str = "01940000-0000-7000-8000-000000000022";

static CLEANED: OnceCell<()> = OnceCell::const_new();

fn env(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} must be set (run tests via docker compose run dev)"))
}

pub struct TestDb {
    pub name: String,
    pub owner: PgPool,
    pub app_url: String,
    pub read_url: String,
}

impl TestDb {
    pub async fn new() -> Self {
        let admin = PgPool::connect(&env("TEST_ADMIN_URL")).await.unwrap();
        CLEANED
            .get_or_init(|| async {
                // Drop databases left by earlier runs.
                let old: Vec<String> = sqlx::query_scalar(
                    "SELECT datname FROM pg_database WHERE datname LIKE 'lba_test_%'",
                )
                .fetch_all(&admin)
                .await
                .unwrap();
                for name in old {
                    let _ = sqlx::raw_sql(&format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"))
                        .execute(&admin)
                        .await;
                }
            })
            .await;
        let name = format!("lba_test_{}", Uuid::now_v7().simple());
        sqlx::raw_sql(&format!("CREATE DATABASE {name} OWNER lba_migrate"))
            .execute(&admin)
            .await
            .unwrap();
        admin.close().await;
        let host = env("TEST_DB_HOST");
        let owner = PgPool::connect(&format!(
            "postgres://lba_migrate:dev_only_migrate@{host}/{name}"
        ))
        .await
        .unwrap();
        db::MIGRATOR.run(&owner).await.unwrap();
        sqlx::raw_sql(include_str!("../../../../db/seed-dev.sql"))
            .execute(&owner)
            .await
            .unwrap();
        Self {
            app_url: format!("postgres://lba_app:dev_only_app@{host}/{name}"),
            read_url: format!("postgres://lba_read:dev_only_read@{host}/{name}"),
            name,
            owner,
        }
    }

    pub async fn pools(&self) -> db::Pools {
        db::Pools {
            write: db::connect(&self.app_url, 10).await.unwrap(),
            read: db::connect(&self.read_url, 5).await.unwrap(),
        }
    }

    pub async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }
}

pub fn loose_limits() -> Limits {
    Limits {
        per_ip_per_second: 100_000,
        per_ip_burst: 100_000,
        signup_per_email_per_hour: 100_000,
        signup_per_ip_per_hour: 100_000,
        contact_per_email_per_hour: 100_000,
        contact_per_ip_per_hour: 100_000,
        link_per_ip_per_hour: 100_000,
        ..Limits::default()
    }
}

pub struct TestServer {
    pub base: String,
    pub mail: Arc<Mutex<Vec<OutgoingEmail>>>,
    pub worker: Worker,
    pub client: reqwest::Client,
}

pub async fn server(db: &TestDb, name: &str) -> TestServer {
    server_with(db, name, Turnstile::AlwaysPass, loose_limits()).await
}

pub async fn server_with(
    db: &TestDb,
    name: &str,
    turnstile: Turnstile,
    limits: Limits,
) -> TestServer {
    let pools = db.pools().await;
    let config = Config {
        environment: Environment::Test,
        server_name: name.into(),
        allowed_origins: vec![ORIGIN.into()],
        public_site_url: ORIGIN.into(),
        trust_cf_connecting_ip: false,
        limits,
    };
    let state = server::state(pools.clone(), config, turnstile);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(server::serve(listener, state, std::future::pending()));
    let mail = Arc::new(Mutex::new(Vec::new()));
    let worker = Worker {
        pools,
        mailer: Mailer::Capture(mail.clone()),
        site_url: ORIGIN.into(),
        league_email: "league@lba.test".into(),
    };
    TestServer {
        base,
        mail,
        worker,
        client: reqwest::Client::new(),
    }
}

pub struct Reply {
    pub status: u16,
    pub body: Value,
}

impl TestServer {
    pub async fn get(&self, path: &str) -> (Reply, reqwest::header::HeaderMap) {
        let r = self
            .client
            .get(format!("{}{}", self.base, path))
            .send()
            .await
            .unwrap();
        let headers = r.headers().clone();
        let status = r.status().as_u16();
        let body = r.json().await.unwrap_or(Value::Null);
        (Reply { status, body }, headers)
    }

    /// A save as the website sends it. Retries on 503 with the same key, as the page does.
    pub async fn post(&self, path: &str, body: &Value, key: Uuid) -> Reply {
        for _ in 0..20 {
            let r = self
                .client
                .post(format!("{}{}", self.base, path))
                .header("origin", ORIGIN)
                .header("idempotency-key", key.to_string())
                .json(body)
                .send()
                .await
                .unwrap();
            let status = r.status().as_u16();
            let body = r.json().await.unwrap_or(Value::Null);
            if status != 503 {
                return Reply { status, body };
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("still busy after 20 tries");
    }

    pub async fn post_raw(&self, path: &str, body: &str, headers: &[(&str, &str)]) -> Reply {
        let mut req = self
            .client
            .post(format!("{}{}", self.base, path))
            .body(body.to_owned());
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let r = req.send().await.unwrap();
        let status = r.status().as_u16();
        let body = r.json().await.unwrap_or(Value::Null);
        Reply { status, body }
    }

    /// Runs the background worker until no jobs are left.
    pub async fn drain_jobs(&self) {
        while self.worker.run_once().await.unwrap() > 0 {}
    }

    /// The token from the newest email sent to `to` whose link contains `marker`.
    pub fn token_for(&self, to: &str, marker: &str) -> String {
        let mail = self.mail.lock().unwrap();
        let email = mail
            .iter()
            .rev()
            .find(|m| m.to == to && m.body.contains(marker))
            .expect("email sent");
        let start = email.body.find(marker).unwrap() + marker.len();
        email.body[start..start + 43].to_owned()
    }
}

pub fn adult(email: &str) -> Value {
    json!({
        "program_id": PROGRAM,
        "player": { "full_name": "Jordan Rivers", "email": email, "phone": "(586) 555-0123", "date_of_birth": "1990-05-01" },
        "emergency_contact": { "full_name": "Sam Rivers", "phone": "586-555-0199" },
        "guardian": null,
        "signature": { "typed_name": "jordan rivers", "consent_to_esign": true, "document_ids": [WAIVER, CONDUCT] },
        "turnstile_token": "test-token"
    })
}

pub fn minor(email: &str, guardian_email: &str) -> Value {
    json!({
        "program_id": PROGRAM,
        "player": { "full_name": "Casey Lane", "email": email, "phone": "586 555 0144", "date_of_birth": "2011-01-01" },
        "emergency_contact": { "full_name": "Pat Lane", "phone": "5865550155" },
        "guardian": { "full_name": "Pat Lane", "email": guardian_email, "phone": "5865550155", "relationship": "parent" },
        "turnstile_token": "test-token"
    })
}

pub fn key() -> Uuid {
    Uuid::now_v7()
}
