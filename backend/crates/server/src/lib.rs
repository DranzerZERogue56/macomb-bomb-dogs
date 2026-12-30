//! Server wiring, shared by `main.rs` and the end-to-end tests.
pub mod mailer;
pub mod media_move;
pub mod settings;
pub mod uploads;
pub mod worker;

use api::{AppState, Config};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::server::graceful::GracefulShutdown;
use hyper_util::service::TowerToHyperService;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tower::Service;

/// Builds the web app for already-open pools.
pub fn app(state: AppState) -> axum::Router {
    api::router(state)
}

/// How long a connection may sit without sending a full set of headers.
/// Longer than the load balancer keeps spare connections (30 s).
const HEADER_WAIT: Duration = Duration::from_secs(60);

/// Serves until `shutdown` resolves, then lets requests in progress finish
/// for up to 25 seconds (design S4).
pub async fn serve(
    listener: TcpListener,
    state: AppState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    serve_with(listener, state, shutdown, HEADER_WAIT).await
}

/// `serve` with a chosen header wait (tests use a short one).
pub async fn serve_with(
    listener: TcpListener,
    state: AppState,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
    header_wait: Duration,
) -> std::io::Result<()> {
    let sweeper = state.clone();
    let sweep = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            sweeper.forget_idle_visitors();
        }
    });
    let mut make = app(state).into_make_service_with_connect_info::<SocketAddr>();
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(header_wait);
    let open = GracefulShutdown::new();
    let mut shutdown = std::pin::pin!(shutdown);
    loop {
        let accepted = tokio::select! {
            a = listener.accept() => a,
            () = &mut shutdown => break,
        };
        let (stream, from) = match accepted {
            Ok(a) => a,
            Err(e) => {
                // Usually too many open files: wait rather than spin.
                tracing::warn!(error = %e, "could not accept a connection");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }
        };
        let Ok(service) = make.call(from).await;
        let conn = http.serve_connection(TokioIo::new(stream), TowerToHyperService::new(service));
        let conn = open.watch(conn);
        tokio::spawn(async move {
            if let Err(e) = conn.await {
                tracing::debug!(error = %e, "connection ended early");
            }
        });
    }
    drop(listener);
    sweep.abort();
    tokio::select! {
        () = open.shutdown() => {}
        () = tokio::time::sleep(Duration::from_secs(25)) => {
            tracing::warn!("requests still running after 25 s; stopping anyway");
        }
    }
    Ok(())
}

/// Waits for the signal to stop, or for the background worker to end by
/// itself. True means the worker died, so emails and uploads have stopped.
pub async fn stop_or_worker_ended(
    stop: impl std::future::Future<Output = ()>,
    worker: Option<&mut JoinHandle<()>>,
) -> bool {
    let ended = async {
        match worker {
            Some(w) => {
                let _ = w.await;
            }
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        () = stop => false,
        () = ended => true,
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
