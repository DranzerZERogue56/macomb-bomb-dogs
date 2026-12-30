use crate::config::Config;
use crate::turnstile::Turnstile;
use governor::DefaultKeyedRateLimiter;
use std::net::IpAddr;
use std::sync::Arc;

/// Shared, read-only state (design C2). The per-IP limiter is the one piece of
/// in-memory state, and it's only a coarse flood guard: every rule that
/// matters is counted in Postgres so all servers share it.
#[derive(Clone)]
pub struct AppState {
    pub pools: db::Pools,
    pub config: Arc<Config>,
    pub turnstile: Turnstile,
    pub ip_limiter: Arc<DefaultKeyedRateLimiter<IpAddr>>,
    /// Saves running, counted even after their visitor has gone.
    pub save_slots: Arc<tokio::sync::Semaphore>,
    /// At most 4 password checks at once per server: each uses 19 MiB and
    /// ~50 ms of a CPU core, so this caps memory and keeps the server
    /// responsive during a login flood (design C1).
    pub password_slots: Arc<tokio::sync::Semaphore>,
    /// At most 2 photo decodes at once per server (each can use up to 256 MiB).
    pub image_slots: Arc<tokio::sync::Semaphore>,
    pub media: crate::media::MediaStore,
    /// Shared copies of public pages in Redis (design §17). `Off` without Redis.
    pub cache: crate::cache::Cache,
}

impl AppState {
    pub fn new(pools: db::Pools, config: Config, turnstile: Turnstile) -> Self {
        use governor::{Quota, RateLimiter};
        use std::num::NonZeroU32;
        let per_sec = NonZeroU32::new(config.limits.per_ip_per_second).unwrap_or(NonZeroU32::MIN);
        let burst = NonZeroU32::new(config.limits.per_ip_burst).unwrap_or(NonZeroU32::MIN);
        let limiter = RateLimiter::keyed(Quota::per_second(per_sec).allow_burst(burst));
        let max_saves = config.limits.max_in_flight;
        let media = crate::media::MediaStore::Local(config.media_dir.clone());
        Self {
            pools,
            config: Arc::new(config),
            turnstile,
            ip_limiter: Arc::new(limiter),
            save_slots: Arc::new(tokio::sync::Semaphore::new(max_saves)),
            password_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            image_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            media,
            cache: crate::cache::Cache::Off,
        }
    }

    /// Drops addresses not seen lately, so the list can't grow for ever.
    pub fn forget_idle_visitors(&self) {
        self.ip_limiter.retain_recent();
    }

    /// Uses this store instead of the folder in `config`.
    #[must_use]
    pub fn with_media(mut self, media: crate::media::MediaStore) -> Self {
        self.media = media;
        self
    }

    #[must_use]
    pub fn with_cache(mut self, cache: crate::cache::Cache) -> Self {
        self.cache = cache;
        self
    }
}
