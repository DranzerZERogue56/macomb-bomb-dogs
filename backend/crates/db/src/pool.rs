use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use std::str::FromStr;
use std::time::Duration;

/// The two pools every server holds (design C3): saves go to the main database,
/// public reads may go to a read-only login (and later a read-only copy).
#[derive(Clone, Debug)]
pub struct Pools {
    pub write: sqlx::PgPool,
    pub read: sqlx::PgPool,
}

/// Opens a pool. Waiting for a free connection gives up after 3 s (design C4).
pub async fn connect(url: &str, max: u32) -> Result<sqlx::PgPool, sqlx::Error> {
    let opts = PgConnectOptions::from_str(url)?.application_name("lba-server");
    PgPoolOptions::new()
        .max_connections(max)
        .min_connections(0)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(Duration::from_secs(300))
        .connect_with(opts)
        .await
}
