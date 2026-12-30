//! Shared cache for public pages (design §17).
//!
//! When 1,000 people watch a live game, the first request each couple of
//! seconds builds the page from the database and saves it in Redis; everyone
//! else gets that saved copy. Rules:
//! - Only responses already marked `Cache-Control: public` are saved, so
//!   anything that depends on who is logged in can never be shared.
//! - A copy lives as long as its `s-maxage` says (2 s live, 60 s otherwise).
//! - Only one server builds a missing page at a time (a short Redis lock);
//!   the others wait up to half a second for it, then build it themselves.
//! - Scoring deletes the game's copies straight away (`forget`). Any other
//!   successful admin save makes every copy out of date (`forget_all`): each
//!   copy remembers the "generation" it was built in.
//! - If Redis is slow or down, pages come straight from the database. The
//!   site never fails because of the cache.
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::Response;
use bytes::Bytes;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;

/// Any single Redis call that takes longer than this is treated as a miss.
const REDIS_TIMEOUT: Duration = Duration::from_millis(250);
/// How long a server may hold the "I'm building this page" lock.
const LOCK_FOR: Duration = Duration::from_secs(2);
/// Waiting for another server to finish building: 20 checks, 25 ms apart.
const WAIT_STEPS: u32 = 20;
const WAIT_STEP: Duration = Duration::from_millis(25);
/// Bigger pages aren't saved (keeps Redis small; no page is near this).
const MAX_BODY: usize = 1024 * 1024;
/// After a failed connection, wait this long before trying again.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// Counters, for tests and the load-test report.
#[derive(Default, Debug)]
pub struct Stats {
    pub hits: AtomicU64,
    pub fills: AtomicU64,
    pub direct: AtomicU64,
    pub errors: AtomicU64,
}

#[derive(Clone, Default)]
pub enum Cache {
    /// No Redis configured: every page comes from the database.
    #[default]
    Off,
    Redis(Arc<Inner>),
}

pub struct Inner {
    client: redis::Client,
    conn: OnceCell<redis::aio::ConnectionManager>,
    /// Milliseconds after `started` of the last failed connection attempt.
    last_try: AtomicU64,
    started: Instant,
    /// Key prefix: separates sites, versions, and tests sharing one Redis.
    ns: String,
    pub stats: Stats,
}

impl Cache {
    /// A cache using the Redis at `url`. It connects on first use and keeps
    /// retrying in the background of requests, so a Redis that starts late
    /// (or restarts) is picked up without restarting the server.
    pub fn redis(url: &str, ns: &str) -> Result<Self, String> {
        let client = redis::Client::open(url).map_err(|e| format!("REDIS_URL: {e}"))?;
        Ok(Self::Redis(Arc::new(Inner {
            client,
            conn: OnceCell::new(),
            last_try: AtomicU64::new(u64::MAX),
            started: Instant::now(),
            ns: ns.to_owned(),
            stats: Stats::default(),
        })))
    }

    pub fn stats(&self) -> Option<&Stats> {
        match self {
            Self::Off => None,
            Self::Redis(i) => Some(&i.stats),
        }
    }

    /// Makes every saved copy out of date, after an admin change.
    pub async fn forget_all(&self) {
        let Self::Redis(inner) = self else { return };
        let Some(mut conn) = inner.conn().await else {
            return;
        };
        let key = inner.generation_key();
        if let Err(e) = timed(redis::cmd("INCR").arg(key).query_async::<i64>(&mut conn)).await {
            inner.stats.errors.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(error = %e, "cache: forget-all failed");
        }
    }

    /// Deletes saved copies (paths such as `/api/v1/games/{id}`) so the next
    /// visitor gets fresh data. Failures are logged and otherwise ignored:
    /// copies expire on their own within seconds.
    pub async fn forget(&self, paths: &[String]) {
        let Self::Redis(inner) = self else { return };
        let Some(mut conn) = inner.conn().await else {
            return;
        };
        let mut cmd = redis::cmd("DEL");
        for p in paths {
            cmd.arg(inner.key(p));
        }
        if let Err(e) = timed(cmd.query_async::<i64>(&mut conn)).await {
            inner.stats.errors.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(error = %e, "cache: forget failed");
        }
    }
}

impl Inner {
    fn key(&self, path: &str) -> String {
        format!("{}:page:{path}", self.ns)
    }

    fn generation_key(&self) -> String {
        format!("{}:generation", self.ns)
    }

    /// The current generation, and the saved copy if it was built in it.
    async fn read(
        &self,
        mut conn: redis::aio::ConnectionManager,
        key: &str,
    ) -> Result<(i64, Option<Response>), String> {
        let (generation, saved) = timed(
            redis::cmd("MGET")
                .arg(self.generation_key())
                .arg(key)
                .query_async::<(Option<i64>, Option<Vec<u8>>)>(&mut conn),
        )
        .await?;
        let generation = generation.unwrap_or(0);
        Ok((generation, saved.and_then(|v| unpack(v, generation))))
    }

    fn since_start(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    async fn conn(&self) -> Option<redis::aio::ConnectionManager> {
        if let Some(c) = self.conn.get() {
            return Some(c.clone());
        }
        let now = self.since_start();
        let last = self.last_try.load(Ordering::Relaxed);
        let retry = u64::try_from(RETRY_AFTER.as_millis()).unwrap_or(u64::MAX);
        if last != u64::MAX && now.saturating_sub(last) < retry {
            return None;
        }
        self.last_try.store(now, Ordering::Relaxed);
        let made = self
            .conn
            .get_or_try_init(|| async {
                tokio::time::timeout(Duration::from_secs(1), self.client.get_connection_manager())
                    .await
                    .map_err(|_| "timed out".to_owned())?
                    .map_err(|e| e.to_string())
            })
            .await;
        match made {
            Ok(c) => Some(c.clone()),
            Err(e) => {
                self.stats.errors.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(error = %e, "cache: can't reach Redis; serving from the database");
                None
            }
        }
    }
}

async fn timed<T>(
    f: impl std::future::Future<Output = redis::RedisResult<T>>,
) -> Result<T, String> {
    match tokio::time::timeout(REDIS_TIMEOUT, f).await {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err(e.to_string()),
        Err(_) => Err("timed out".into()),
    }
}

/// A saved page, stored as
/// `generation \n cache-control \n content-type \n body`.
fn pack(generation: i64, cache_control: &str, content_type: &str, body: &[u8]) -> Vec<u8> {
    let mut v = format!("{generation}\n{cache_control}\n{content_type}\n").into_bytes();
    v.extend_from_slice(body);
    v
}

/// The saved page, unless it was built before the latest admin change.
fn unpack(saved: Vec<u8>, generation: i64) -> Option<Response> {
    let mut parts = saved.splitn(4, |b| *b == b'\n');
    let built: i64 = std::str::from_utf8(parts.next()?).ok()?.parse().ok()?;
    if built != generation {
        return None;
    }
    let cc = HeaderValue::from_bytes(parts.next()?).ok()?;
    let ct = HeaderValue::from_bytes(parts.next()?).ok()?;
    let body = Bytes::copy_from_slice(parts.next()?);
    let mut r = Response::new(Body::from(body));
    *r.status_mut() = StatusCode::OK;
    r.headers_mut().insert(header::CACHE_CONTROL, cc);
    r.headers_mut().insert(header::CONTENT_TYPE, ct);
    r.headers_mut()
        .insert("x-cache", HeaderValue::from_static("hit"));
    Some(r)
}

/// How long a public response may be shared: its `s-maxage`, else `max-age`.
/// `None` for anything not marked public.
pub fn shared_ttl(cache_control: &str) -> Option<Duration> {
    let mut public = false;
    let (mut max_age, mut s_max_age) = (None, None);
    for part in cache_control.split(',').map(str::trim) {
        match part.split_once('=') {
            None if part.eq_ignore_ascii_case("public") => public = true,
            None if part.eq_ignore_ascii_case("private")
                || part.eq_ignore_ascii_case("no-store")
                || part.eq_ignore_ascii_case("no-cache") =>
            {
                return None;
            }
            Some((k, v)) if k.eq_ignore_ascii_case("max-age") => max_age = v.parse::<u64>().ok(),
            Some((k, v)) if k.eq_ignore_ascii_case("s-maxage") => {
                s_max_age = v.parse::<u64>().ok();
            }
            _ => {}
        }
    }
    let secs = s_max_age.or(max_age)?;
    (public && secs > 0).then(|| Duration::from_secs(secs.min(3600)))
}

fn tag(mut r: Response, how: &'static str) -> Response {
    r.headers_mut()
        .insert("x-cache", HeaderValue::from_static(how));
    r
}

/// After any successful save in the admin area, saved pages are out of date.
pub async fn after_admin_write(
    State(state): State<crate::AppState>,
    req: Request,
    next: Next,
) -> Response {
    let writes = !req.method().is_safe() && req.uri().path().contains("/admin/");
    let res = next.run(req).await;
    if writes && res.status().is_success() {
        state.cache.forget_all().await;
    }
    res
}

/// The name a page is cached under. Only some pages read the part after `?`;
/// for the rest it is left out, so made-up options can't fill the cache.
fn cached_as(uri: &axum::http::Uri) -> String {
    let takes_options = ["/games", "/announcements", "/videos", "/files"]
        .iter()
        .any(|end| uri.path() == format!("/api/v1{end}"));
    match uri.query() {
        Some(q) if takes_options => format!("{}?{q}", uri.path()),
        _ => uri.path().to_owned(),
    }
}

/// The middleware for public GET routes.
pub async fn layer(State(state): State<crate::AppState>, req: Request, next: Next) -> Response {
    let Cache::Redis(inner) = &state.cache else {
        return tag(next.run(req).await, "off");
    };
    if req.method() != axum::http::Method::GET {
        return next.run(req).await;
    }
    // The full path as the visitor sent it (nested routers see it shortened).
    let uri = req
        .extensions()
        .get::<axum::extract::OriginalUri>()
        .map_or_else(|| req.uri().clone(), |o| o.0.clone());
    let path = cached_as(&uri);
    let key = inner.key(&path);
    let Some(mut conn) = inner.conn().await else {
        inner.stats.direct.fetch_add(1, Ordering::Relaxed);
        return tag(next.run(req).await, "off");
    };

    let generation = match inner.read(conn.clone(), &key).await {
        Ok((_, Some(r))) => {
            inner.stats.hits.fetch_add(1, Ordering::Relaxed);
            return r;
        }
        // Read before building, so a change made meanwhile isn't hidden.
        Ok((generation, None)) => generation,
        Err(e) => {
            inner.stats.errors.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(error = %e, "cache: read failed");
            inner.stats.direct.fetch_add(1, Ordering::Relaxed);
            return tag(next.run(req).await, "off");
        }
    };

    // Missing: one server builds it, the rest wait for that copy.
    let lock = format!("{key}:building");
    let lock_ms = u64::try_from(LOCK_FOR.as_millis()).unwrap_or(2000);
    let mine = timed(
        redis::cmd("SET")
            .arg(&lock)
            .arg(1)
            .arg("NX")
            .arg("PX")
            .arg(lock_ms)
            .query_async::<Option<String>>(&mut conn),
    )
    .await
    .map(|v| v.is_some())
    .unwrap_or(true);
    if !mine {
        for _ in 0..WAIT_STEPS {
            tokio::time::sleep(WAIT_STEP).await;
            if let Ok((_, Some(r))) = inner.read(conn.clone(), &key).await {
                inner.stats.hits.fetch_add(1, Ordering::Relaxed);
                return r;
            }
        }
        inner.stats.direct.fetch_add(1, Ordering::Relaxed);
        return tag(next.run(req).await, "miss");
    }

    let res = next.run(req).await;
    let unlock = conn.clone();
    let release = || async {
        let mut c = unlock.clone();
        let _ = timed(redis::cmd("DEL").arg(&lock).query_async::<i64>(&mut c)).await;
    };
    let cc = res
        .headers()
        .get(header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let ttl = cc.as_deref().and_then(shared_ttl);
    let (Some(cc), Some(ttl), true) = (cc, ttl, res.status() == StatusCode::OK) else {
        release().await;
        return tag(res, "miss");
    };
    let ct = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_owned();
    let (parts, body) = res.into_parts();
    // Our own pages, so reading one whole is safe; big ones just aren't saved.
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        release().await;
        let mut r = Response::from_parts(parts, Body::empty());
        *r.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
        return r;
    };
    let ttl_ms = u64::try_from(ttl.as_millis()).unwrap_or(60_000);
    if bytes.len() > MAX_BODY {
        release().await;
        return tag(Response::from_parts(parts, Body::from(bytes)), "miss");
    }
    let saved = pack(generation, &cc, &ct, &bytes);
    let stored = timed(
        redis::cmd("SET")
            .arg(&key)
            .arg(saved)
            .arg("PX")
            .arg(ttl_ms)
            .query_async::<String>(&mut conn),
    )
    .await;
    if let Err(e) = stored {
        inner.stats.errors.fetch_add(1, Ordering::Relaxed);
        tracing::warn!(error = %e, "cache: save failed");
    } else {
        inner.stats.fills.fetch_add(1, Ordering::Relaxed);
    }
    release().await;
    tag(Response::from_parts(parts, Body::from(bytes)), "miss")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_responses_are_shared() {
        assert_eq!(
            shared_ttl("public, max-age=2, s-maxage=2"),
            Some(Duration::from_secs(2))
        );
        assert_eq!(
            shared_ttl("public, max-age=60, s-maxage=30"),
            Some(Duration::from_secs(30))
        );
        assert_eq!(
            shared_ttl("public, max-age=60"),
            Some(Duration::from_secs(60))
        );
        assert_eq!(shared_ttl("private, max-age=300"), None);
        assert_eq!(shared_ttl("max-age=60"), None);
        assert_eq!(shared_ttl("public, no-store"), None);
        assert_eq!(shared_ttl("public, max-age=0"), None);
        assert_eq!(shared_ttl("public"), None);
        assert_eq!(
            shared_ttl("public, max-age=31536000, immutable"),
            Some(Duration::from_secs(3600))
        );
    }

    #[test]
    fn saved_pages_round_trip() {
        let saved = pack(
            7,
            "public, max-age=2",
            "application/json",
            b"{\"a\":\"x\ny\"}",
        );
        assert!(unpack(saved.clone(), 8).is_none(), "built before a change");
        let r = unpack(saved, 7).unwrap_or_default();
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(
            r.headers().get(header::CACHE_CONTROL).map(|v| v.as_bytes()),
            Some(&b"public, max-age=2"[..])
        );
    }
}
