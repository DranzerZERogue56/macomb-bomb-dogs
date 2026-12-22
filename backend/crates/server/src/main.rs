//! `lba-server serve`   web server (+ background worker unless RUN_WORKER=false)
//! `lba-server worker`  background worker only
//! `lba-server migrate` table changes; a separate deploy step, never at start-up (design S7)
use server::settings::Settings;
use server::worker::Worker;
use std::process::ExitCode;
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> ExitCode {
    let json_logs = std::env::var("APP_ENV").as_deref() == Ok("production");
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,sqlx=warn"));
    if json_logs {
        tracing_subscriber::fmt()
            .json()
            .with_env_filter(filter)
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!(error = %e, "lba-server stopped");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let command = std::env::args().nth(1).unwrap_or_else(|| "serve".into());
    let settings = Settings::from_env()?;
    match command.as_str() {
        "migrate" => {
            let url = settings
                .migrate_database_url
                .as_deref()
                .ok_or("setting MIGRATE_DATABASE_URL is missing")?;
            let pool = db::connect(url, 1).await.map_err(|e| e.to_string())?;
            // sqlx holds a Postgres advisory lock while migrating, so two copies can't race.
            db::MIGRATOR.run(&pool).await.map_err(|e| e.to_string())?;
            tracing::info!("migrations up to date");
            Ok(())
        }
        "worker" => {
            let pools = server::pools(&settings).await.map_err(|e| e.to_string())?;
            let (tx, rx) = tokio::sync::watch::channel(false);
            let worker = worker(&settings, pools);
            let handle = tokio::spawn(worker.run(rx));
            shutdown_signal().await;
            let _ = tx.send(true);
            handle.await.map_err(|e| e.to_string())
        }
        "serve" => {
            let pools = server::pools(&settings).await.map_err(|e| e.to_string())?;
            let state = server::state(
                pools.clone(),
                settings.config.clone(),
                settings.turnstile()?,
            );
            let listener = TcpListener::bind(&settings.bind_addr)
                .await
                .map_err(|e| e.to_string())?;
            tracing::info!(addr = %settings.bind_addr, server = %settings.config.server_name, "listening");
            let (tx, rx) = tokio::sync::watch::channel(false);
            let worker_handle = settings
                .run_worker
                .then(|| tokio::spawn(worker(&settings, pools).run(rx)));
            server::serve(listener, state, shutdown_signal())
                .await
                .map_err(|e| e.to_string())?;
            let _ = tx.send(true);
            if let Some(h) = worker_handle {
                let _ = h.await;
            }
            Ok(())
        }
        other => Err(format!(
            "unknown command {other}; use serve, worker or migrate"
        )),
    }
}

fn worker(settings: &Settings, pools: db::Pools) -> Worker {
    Worker {
        pools,
        mailer: settings.mailer(),
        site_url: settings.config.public_site_url.clone(),
        league_email: settings.league_email.clone(),
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("stop signal received; finishing requests in progress");
}
