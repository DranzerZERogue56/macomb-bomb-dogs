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
pub const WEBHOOK_SECRET: &str = "whsec_test_only";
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
                    let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&admin)
                    .await;
                }
            })
            .await;
        let name = format!("lba_test_{}", Uuid::now_v7().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} OWNER lba_migrate"
        )))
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
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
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
        account_create_per_ip_per_hour: 100_000,
        reset_per_email_per_hour: 100_000,
        login_per_account_per_15_min: 100_000,
        login_per_ip_per_15_min: 100_000,
        two_step_per_account_per_15_min: 100_000,
        ..Limits::default()
    }
}

pub struct TestServer {
    pub base: String,
    pub mail: Arc<Mutex<Vec<OutgoingEmail>>>,
    pub worker: Worker,
    pub client: reqwest::Client,
    /// The server's page cache, for tests that change the database directly.
    pub cache: api::cache::Cache,
}

pub async fn server(db: &TestDb, name: &str) -> TestServer {
    server_with(db, name, Turnstile::AlwaysPass, loose_limits()).await
}

pub fn test_config(name: &str, limits: Limits) -> Config {
    Config {
        environment: Environment::Test,
        server_name: name.into(),
        allowed_origins: vec![ORIGIN.into()],
        public_site_url: ORIGIN.into(),
        trust_cf_connecting_ip: false,
        limits,
        mfa_key: api::config::SecretKey([7u8; 32]),
        media_dir: std::env::temp_dir().join(format!("lba-media-{}", uuid::Uuid::now_v7())),
        payments: api::payments::Payments::Fake,
        stripe_webhook_secret: api::payments::WebhookSecret(WEBHOOK_SECRET.into()),
    }
}

pub async fn server_with(
    db: &TestDb,
    name: &str,
    turnstile: Turnstile,
    limits: Limits,
) -> TestServer {
    server_storing(db, name, turnstile, limits, None).await
}

/// A server whose uploads go to `store`, or to its own folder.
pub async fn server_storing(
    db: &TestDb,
    name: &str,
    turnstile: Turnstile,
    limits: Limits,
    store: Option<api::media::MediaStore>,
) -> TestServer {
    let pools = db.pools().await;
    let config = test_config(name, limits);
    // Each test server gets its own corner of the shared test Redis.
    let cache = match std::env::var("TEST_REDIS_URL") {
        Ok(url) if !url.is_empty() => {
            api::cache::Cache::redis(&url, &format!("test:{}", uuid::Uuid::now_v7())).unwrap()
        }
        _ => api::cache::Cache::Off,
    };
    let media = store.unwrap_or_else(|| api::media::MediaStore::Local(config.media_dir.clone()));
    let state = server::state(pools.clone(), config, turnstile)
        .with_cache(cache.clone())
        .with_media(media.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(server::serve(listener, state, std::future::pending()));
    let mail = Arc::new(Mutex::new(Vec::new()));
    let worker = Worker {
        pools,
        mailer: Mailer::Capture(mail.clone()),
        site_url: ORIGIN.into(),
        league_email: "league@lba.test".into(),
        payments: api::payments::Payments::Fake,
        media,
        cache: cache.clone(),
    };
    TestServer {
        base,
        mail,
        worker,
        client: reqwest::Client::new(),
        cache,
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

    /// A GET whose answer isn't JSON (calendar files): status, content type, text.
    pub async fn get_text(&self, path: &str) -> (u16, String, String) {
        let r = self
            .client
            .get(format!("{}{}", self.base, path))
            .send()
            .await
            .unwrap();
        let status = r.status().as_u16();
        let kind = r
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_owned();
        (status, kind, r.text().await.unwrap_or_default())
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

// ---------- logins ----------

pub const PASSWORD: &str = "Bomb Dogs win at home!";
pub const BOMB_DOGS: &str = "01940000-0000-7000-8000-000000000001";

/// A logged-in browser: its session cookie and form token.
pub struct User<'a> {
    pub srv: &'a TestServer,
    pub cookie: String,
    pub csrf: String,
    /// The authenticator secret, once two-step login is on.
    pub totp_secret: Option<Vec<u8>>,
}

fn session_cookie(headers: &reqwest::header::HeaderMap) -> Option<String> {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("__Host-lba_session=") && !v.contains("Max-Age=0"))
        .and_then(|v| v.split(';').next())
        .map(str::to_owned)
}

impl TestServer {
    /// Creates an account and confirms its email.
    pub async fn verified_account(&self, email: &str) {
        let r = self
            .post(
                "/api/v1/accounts",
                &json!({ "email": email, "password": PASSWORD, "turnstile_token": "t" }),
                key(),
            )
            .await;
        assert_eq!(r.status, 202, "{}", r.body);
        self.drain_jobs().await;
        let token = self.token_for(email, "/account/verify#");
        let r = self
            .post(
                "/api/v1/accounts/verify",
                &json!({ "token": token, "password": PASSWORD }),
                key(),
            )
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
    }

    pub async fn login(&self, email: &str, password: &str) -> (Reply, Option<User<'_>>) {
        let r = self
            .client
            .post(format!("{}/api/v1/session", self.base))
            .header("origin", ORIGIN)
            .json(&json!({ "email": email, "password": password }))
            .send()
            .await
            .unwrap();
        let cookie = session_cookie(r.headers());
        let status = r.status().as_u16();
        let body: Value = r.json().await.unwrap_or(Value::Null);
        let user = cookie.map(|cookie| User {
            srv: self,
            cookie,
            csrf: body["csrf_token"].as_str().unwrap_or("").to_owned(),
            totp_secret: None,
        });
        (Reply { status, body }, user)
    }
}

impl User<'_> {
    pub async fn send(
        &mut self,
        method: reqwest::Method,
        path: &str,
        body: Option<&Value>,
    ) -> Reply {
        self.send_with(
            method,
            path,
            body.map(|b| b.to_string().into_bytes()),
            "application/json",
            &[],
        )
        .await
    }

    pub async fn send_with(
        &mut self,
        method: reqwest::Method,
        path: &str,
        body: Option<Vec<u8>>,
        content_type: &str,
        extra: &[(&str, &str)],
    ) -> Reply {
        // A test may pass its own Idempotency-Key (to check retries count once).
        let idem = extra
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("idempotency-key"))
            .map_or_else(|| key().to_string(), |(_, v)| (*v).to_owned());
        for _ in 0..20 {
            let mut req = self
                .srv
                .client
                .request(method.clone(), format!("{}{}", self.srv.base, path))
                .header("origin", ORIGIN)
                .header("cookie", &self.cookie)
                .header("x-csrf-token", &self.csrf)
                .header("idempotency-key", &idem);
            for (k, v) in extra
                .iter()
                .filter(|(k, _)| !k.eq_ignore_ascii_case("idempotency-key"))
            {
                req = req.header(*k, *v);
            }
            if let Some(b) = &body {
                req = req.header("content-type", content_type).body(b.clone());
            }
            let r = req.send().await.unwrap();
            if let Some(c) = session_cookie(r.headers()) {
                self.cookie = c;
            }
            let status = r.status().as_u16();
            let body: Value = r.json().await.unwrap_or(Value::Null);
            if let Some(t) = body["csrf_token"].as_str() {
                self.csrf = t.to_owned();
            }
            if status != 503 {
                return Reply { status, body };
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("still busy after 20 tries");
    }

    pub async fn get(&mut self, path: &str) -> Reply {
        self.send(reqwest::Method::GET, path, None).await
    }
    pub async fn post(&mut self, path: &str, body: &Value) -> Reply {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }
    pub async fn put(&mut self, path: &str, body: &Value) -> Reply {
        self.send(reqwest::Method::PUT, path, Some(body)).await
    }
    pub async fn delete(&mut self, path: &str) -> Reply {
        self.send(reqwest::Method::DELETE, path, Some(&json!({})))
            .await
    }

    /// The current code from the authenticator app, `ahead` steps ahead
    /// (the server accepts one step of clock drift).
    pub fn code(&self, ahead: u64) -> String {
        let secret = self.totp_secret.as_ref().expect("two-step is on");
        let now = u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).unwrap() / 30;
        format!(
            "{:06}",
            api::crypto::totp_at_step(secret, now + ahead).unwrap()
        )
    }

    /// Turns on two-step login; returns the recovery codes.
    pub async fn enable_two_step(&mut self) -> Vec<String> {
        let r = self.post("/api/v1/me/two-step/setup", &json!({})).await;
        assert_eq!(r.status, 200, "{}", r.body);
        assert!(r.body["qr_svg"].as_str().unwrap().contains("<svg"));
        let secret = data_encoding::BASE32_NOPAD
            .decode(r.body["secret"].as_str().unwrap().as_bytes())
            .unwrap();
        self.totp_secret = Some(secret);
        let code = self.code(0);
        let r = self
            .post("/api/v1/me/two-step/enable", &json!({ "code": code }))
            .await;
        assert_eq!(r.status, 200, "{}", r.body);
        r.body["recovery_codes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect()
    }
}

impl TestDb {
    /// Lets a test use another code straight away (codes normally work once per 30 seconds).
    pub async fn forget_used_codes(&self) {
        sqlx::query("UPDATE mfa_totp SET last_used_step = 0")
            .execute(&self.owner)
            .await
            .unwrap();
    }

    pub async fn grant(&self, email: &str, team_slug: Option<&str>) {
        db::admin::bootstrap_grant(&self.owner, email, team_slug)
            .await
            .unwrap()
            .expect("account exists");
    }

    pub async fn grant_it(&self, email: &str) {
        db::admin::bootstrap_it_admin(&self.owner, email)
            .await
            .unwrap()
            .expect("account exists");
    }
}

/// A new account with an admin role and two-step login on, logged in.
pub async fn admin_user<'a>(
    srv: &'a TestServer,
    db: &TestDb,
    email: &str,
    team_slug: Option<&str>,
) -> User<'a> {
    srv.verified_account(email).await;
    db.grant(email, team_slug).await;
    let (r, user) = srv.login(email, PASSWORD).await;
    assert_eq!(r.body["two_step"], "setup_required", "{}", r.body);
    let mut user = user.unwrap();
    user.enable_two_step().await;
    user
}

impl TestServer {
    /// The body of the newest email to `to` that contains `marker`.
    pub fn token_mail(&self, to: &str, marker: &str) -> String {
        let mail = self.mail.lock().unwrap();
        mail.iter()
            .rev()
            .find(|m| m.to == to && m.body.contains(marker))
            .unwrap_or_else(|| panic!("no email to {to} containing {marker}"))
            .body
            .clone()
    }
}

/// Runs the queued upload and returns how it went (`GET /admin/uploads/{id}`).
pub async fn processed(srv: &TestServer, user: &mut User<'_>, queued: &Reply) -> Value {
    assert_eq!(queued.status, 202, "{}", queued.body);
    assert_eq!(queued.body["status"], "queued");
    let id = queued.body["id"].as_str().unwrap();
    srv.drain_jobs().await;
    let r = user.get(&format!("/api/v1/admin/uploads/{id}")).await;
    assert_eq!(r.status, 200, "{}", r.body);
    r.body
}
