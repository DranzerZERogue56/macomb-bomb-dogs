//! Reads every setting from environment variables (design S2) and refuses
//! unsafe combinations before the server starts.
use crate::mailer::Mailer;
use api::config::SecretKey;
use api::media::{MediaStore, SharedStore};
use api::payments::{Payments, WebhookSecret};
use api::turnstile::Turnstile;
use api::{Config, Environment, Limits};
use base64::Engine;

#[derive(Debug, Clone)]
pub struct Settings {
    pub environment: Environment,
    pub bind_addr: String,
    pub database_url: String,
    pub read_database_url: String,
    pub migrate_database_url: Option<String>,
    pub pool_max: u32,
    pub read_pool_max: u32,
    pub run_worker: bool,
    pub league_email: String,
    pub turnstile_secret: Option<String>,
    /// Redis for the shared page cache (design §17). Empty: no cache.
    pub redis_url: Option<String>,
    /// Key prefix in Redis, so two sites (or two versions) never mix copies.
    pub cache_prefix: String,
    /// Uploads go here instead of `MEDIA_DIR` when set (design §23).
    pub shared_media: Option<SharedStore>,
    pub config: Config,
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn need(name: &str) -> Result<String, String> {
    var(name).ok_or_else(|| format!("setting {name} is missing"))
}

/// Used only when APP_ENV=dev and no key is set. Production refuses it.
const DEV_MFA_KEY: [u8; 32] = *b"dev-only-mfa-key-not-for-real-01";

fn mfa_key(environment: Environment) -> Result<SecretKey, String> {
    match var("MFA_ENCRYPTION_KEY") {
        Some(v) => {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(v.trim())
                .map_err(|_| "MFA_ENCRYPTION_KEY must be base64".to_owned())?;
            let key: [u8; 32] = bytes.try_into().map_err(|_| {
                "MFA_ENCRYPTION_KEY must be 32 bytes (44 base64 characters)".to_owned()
            })?;
            if key == DEV_MFA_KEY && environment == Environment::Production {
                return Err("production can't use the development MFA key".into());
            }
            Ok(SecretKey(key))
        }
        None if environment == Environment::Production => Err(
            "production needs MFA_ENCRYPTION_KEY (make one with: openssl rand -base64 32)".into(),
        ),
        None => Ok(SecretKey(DEV_MFA_KEY)),
    }
}

/// Used only when no Stripe webhook secret is set (building and testing).
/// Production refuses it.
pub const DEV_WEBHOOK_SECRET: &str = "whsec_dev_only_not_for_real_use";

/// Stripe test keys only until Phase 5 (design P9). Without a key, the
/// built-in stand-in is used, which production refuses.
fn payments(environment: Environment) -> Result<(Payments, WebhookSecret), String> {
    let key = var("STRIPE_SECRET_KEY");
    let secret = var("STRIPE_WEBHOOK_SECRET");
    if let Some(k) = &key {
        if k.starts_with("sk_live_") || k.starts_with("rk_live_") {
            return Err("live Stripe keys aren't allowed until Phase 5 (use sk_test_...)".into());
        }
        if !k.starts_with("sk_test_") && !k.starts_with("rk_test_") {
            return Err("STRIPE_SECRET_KEY must be a Stripe test key (sk_test_...)".into());
        }
    }
    if let Some(s) = &secret
        && !s.starts_with("whsec_")
    {
        return Err("STRIPE_WEBHOOK_SECRET must start with whsec_".into());
    }
    match (key, secret) {
        (Some(k), Some(s)) => Ok((Payments::stripe(k)?, WebhookSecret(s))),
        (Some(_), None) => Err("STRIPE_SECRET_KEY needs STRIPE_WEBHOOK_SECRET too".into()),
        (None, Some(_)) => Err("STRIPE_WEBHOOK_SECRET needs STRIPE_SECRET_KEY too".into()),
        (None, None) if environment == Environment::Production => {
            Err("production needs STRIPE_SECRET_KEY and STRIPE_WEBHOOK_SECRET".into())
        }
        (None, None) => Ok((Payments::Fake, WebhookSecret(DEV_WEBHOOK_SECRET.into()))),
    }
}

/// `MEDIA_STORE=folder` (the default) or `shared`.
fn shared_media() -> Result<Option<SharedStore>, String> {
    match var("MEDIA_STORE").as_deref() {
        None | Some("folder") => Ok(None),
        Some("shared") => Ok(Some(SharedStore {
            endpoint: need("MEDIA_S3_ENDPOINT")?,
            bucket: need("MEDIA_S3_BUCKET")?,
            region: var("MEDIA_S3_REGION").unwrap_or_else(|| "auto".into()),
            access_key_id: need("MEDIA_S3_ACCESS_KEY_ID")?,
            secret_access_key: need("MEDIA_S3_SECRET_ACCESS_KEY")?,
        })),
        Some(_) => Err("MEDIA_STORE must be folder or shared".into()),
    }
}

fn number<T: std::str::FromStr>(name: &str, default: T) -> Result<T, String> {
    match var(name) {
        None => Ok(default),
        Some(v) => v
            .parse()
            .map_err(|_| format!("setting {name} must be a number")),
    }
}

impl Settings {
    /// The page cache: Redis when `REDIS_URL` is set, otherwise off.
    pub fn cache(&self) -> Result<api::cache::Cache, String> {
        match &self.redis_url {
            None => Ok(api::cache::Cache::Off),
            Some(url) => api::cache::Cache::redis(url, &self.cache_prefix),
        }
    }

    pub fn from_env() -> Result<Self, String> {
        let environment = match var("APP_ENV").as_deref() {
            Some("production") => Environment::Production,
            Some("test") => Environment::Test,
            Some("dev") | None => Environment::Dev,
            Some(_) => return Err("APP_ENV must be dev, test or production".into()),
        };
        let database_url = need("DATABASE_URL")?;
        let allowed_origins: Vec<String> = need("ALLOWED_ORIGINS")?
            .split(',')
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .collect();
        let (payments, stripe_webhook_secret) = payments(environment)?;
        let s = Settings {
            environment,
            bind_addr: var("BIND_ADDR").unwrap_or_else(|| "0.0.0.0:8080".into()),
            read_database_url: var("READ_DATABASE_URL").unwrap_or_else(|| database_url.clone()),
            database_url,
            migrate_database_url: var("MIGRATE_DATABASE_URL"),
            pool_max: number("DB_POOL_MAX", 10)?,
            read_pool_max: number("READ_POOL_MAX", 5)?,
            run_worker: var("RUN_WORKER").as_deref() != Some("false"),
            league_email: var("LEAGUE_CONTACT_EMAIL")
                .unwrap_or_else(|| "league@example.invalid".into()),
            turnstile_secret: var("TURNSTILE_SECRET"),
            redis_url: var("REDIS_URL"),
            cache_prefix: var("CACHE_PREFIX").unwrap_or_else(|| "lba:v1".into()),
            shared_media: shared_media()?,
            config: Config {
                environment,
                // Copies of a server started by Docker or a host each have their
                // own HOSTNAME, so they can be told apart without settings.
                server_name: var("SERVER_NAME")
                    .or_else(|| var("HOSTNAME"))
                    .unwrap_or_else(|| "server-a".into()),
                allowed_origins,
                public_site_url: need("PUBLIC_SITE_URL")?,
                trust_cf_connecting_ip: var("TRUST_CF_CONNECTING_IP").as_deref() == Some("true"),
                mfa_key: mfa_key(environment)?,
                media_dir: var("MEDIA_DIR").unwrap_or_else(|| "./media".into()).into(),
                payments,
                stripe_webhook_secret,
                limits: if var("RELAXED_LIMITS").as_deref() == Some("true") {
                    relaxed()
                } else {
                    Limits {
                        max_in_flight: number("MAX_IN_FLIGHT", 512)?,
                        ..Limits::default()
                    }
                },
            },
        };
        s.check()?;
        Ok(s)
    }

    /// Where uploaded files go.
    pub fn media(&self) -> Result<MediaStore, String> {
        match &self.shared_media {
            None => Ok(MediaStore::Local(self.config.media_dir.clone())),
            Some(c) => MediaStore::shared(c, self.environment != Environment::Production),
        }
    }

    /// Unsafe combinations that must never reach production.
    pub fn check(&self) -> Result<(), String> {
        if self.environment == Environment::Production {
            if self.config.limits.signup_per_ip_per_hour > Limits::default().signup_per_ip_per_hour
            {
                return Err("RELAXED_LIMITS is for local testing only".into());
            }
            if self.config.payments.is_fake()
                || self.config.stripe_webhook_secret.0 == DEV_WEBHOOK_SECRET
            {
                return Err("production can't use the payment stand-in".into());
            }
            if self.turnstile_secret.is_none() {
                return Err("production needs TURNSTILE_SECRET".into());
            }
            if self
                .config
                .allowed_origins
                .iter()
                .any(|o| !o.starts_with("https://"))
            {
                return Err("production origins must all be https://".into());
            }
            if !self.config.public_site_url.starts_with("https://") {
                return Err("production PUBLIC_SITE_URL must be https://".into());
            }
            return Err("production needs a real email service, which comes in Phase 5".into());
        }
        Ok(())
    }

    pub fn turnstile(&self) -> Result<Turnstile, String> {
        match &self.turnstile_secret {
            Some(secret) => Turnstile::cloudflare(secret.clone()).map_err(|e| e.to_string()),
            None => Ok(Turnstile::AlwaysPass),
        }
    }

    pub fn mailer(&self) -> Mailer {
        Mailer::Console
    }
}

/// Very loose limits for local load tests, where every request comes from one
/// address (the test load balancer). Refused in production.
fn relaxed() -> Limits {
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
        checkout_per_account_per_hour: 100_000,
        ..Limits::default()
    }
}
