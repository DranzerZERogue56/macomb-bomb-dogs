//! Server wiring, shared by `main.rs` and the end-to-end tests.
pub mod mailer;
pub mod settings;
pub mod uploads;
pub mod worker;

use api::{AppState, Config};
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpListener;

/// Builds the web app for already-open pools.
pub fn app(state: AppState) -> axum::Router {
    api::router(state)
}

/// Serves until `shutdown` resolves, then lets requests in progress finish
/// for up to 25 seconds (design S4).
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let (tx, rx) = tokio::sync::watch::channel(false);
    let graceful = async move {
        shutdown.await;
        let _ = tx.send(true);
    };
    let server = axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(graceful);
    let mut rx2 = rx.clone();
    tokio::select! {
        r = server => r,
        _ = async move {
            let _ = rx2.wait_for(|stop| *stop).await;
            tokio::time::sleep(Duration::from_secs(25)).await;
        } => {
            tracing::warn!("requests still running after 25 s; stopping anyway");
            Ok(())
        }
    }
}

/// Opens both pools from settings.
pub async fn pools(s: &settings::Settings) -> Result<db::Pools, sqlx::Error> {
    Ok(db::Pools {
        write: db::connect(&s.database_url, s.pool_max).await?,
        read: db::connect(&s.read_database_url, s.read_pool_max).await?,
    })
}

pub fn state(pools: db::Pools, config: Config, turnstile: api::turnstile::Turnstile) -> AppState {
    AppState::new(pools, config, turnstile)
}
