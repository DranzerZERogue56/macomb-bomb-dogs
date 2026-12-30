//! `lba-server serve`   web server (+ background worker unless RUN_WORKER=false)
//! `lba-server worker`  background worker only
//! `lba-server migrate` table changes; a separate deploy step, never at start-up (design S7)
//! `lba-server move-media` copies the uploads folder into the shared store
//! `lba-server grant-admin <email> it|league|team:<slug>`  makes an admin from the command line
//!                      (the first league admin has to start somewhere)
use server::settings::Settings;
use server::worker::Worker;
use std::process::ExitCode;
use tokio::net::TcpListener;

const WORKER_DIED: &str = "the background worker stopped unexpectedly";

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
        "grant-admin" => {
            let url = settings
                .migrate_database_url
                .as_deref()
                .ok_or("setting MIGRATE_DATABASE_URL is missing")?;
            let email = std::env::args()
                .nth(2)
                .ok_or("usage: grant-admin <email> it|league|team:<slug>")?;
            let email = domain::Email::parse(&email).map_err(|e| e.0.to_owned())?;
            let which = std::env::args()
                .nth(3)
                .ok_or("usage: grant-admin <email> it|league|team:<slug>")?;
            if which == "it" {
                let pool = db::connect(url, 1).await.map_err(|e| e.to_string())?;
                return match db::admin::bootstrap_it_admin(&pool, email.as_str())
                    .await
                    .map_err(|e| e.to_string())?
                {
                    Some(_) => {
                        tracing::info!(
                            "IT admin made; they must turn on two-step login before doing admin work"
                        );
                        Ok(())
                    }
                    None => {
                        Err("no confirmed account with that email; create the account first".into())
                    }
                };
            }
            let team = match which.as_str() {
                "league" => None,
                t => Some(
                    t.strip_prefix("team:")
                        .ok_or("say it, league or team:<slug>")?
                        .to_owned(),
                ),
            };
            let pool = db::connect(url, 1).await.map_err(|e| e.to_string())?;
            match db::admin::bootstrap_grant(&pool, email.as_str(), team.as_deref()).await.map_err(|e| e.to_string())? {
                Some(_) => {
                    tracing::info!("admin role granted; they must turn on two-step login before doing admin work");
                    Ok(())
                }
                None => Err("no confirmed account with that email (or no team with that slug); create the account first".into()),
            }
        }
        "move-media" => {
            if settings.shared_media.is_none() {
                return Err("set MEDIA_STORE=shared and its MEDIA_S3_ settings first".into());
            }
            let moved =
                server::media_move::move_media(&settings.config.media_dir, &settings.media()?)
                    .await?;
            tracing::info!(
                copied = moved.copied,
                already_there = moved.already_there,
                not_ours = moved.not_ours,
                failed = moved.failed.len(),
                "move-media finished; the folder was left as it was"
            );
            if moved.failed.is_empty() {
                Ok(())
            } else {
                Err(format!("not copied: {}", moved.failed.join(", ")))
            }
        }
        "worker" => {
            let pools = server::pools(&settings).await.map_err(|e| e.to_string())?;
            let (tx, rx) = tokio::sync::watch::channel(false);
            let worker = worker(&settings, pools)?;
            let mut handle = tokio::spawn(worker.run(rx));
            if server::stop_or_worker_ended(shutdown_signal(), Some(&mut handle)).await {
                return Err(WORKER_DIED.into());
            }
            let _ = tx.send(true);
            handle.await.map_err(|e| e.to_string())
        }
        "serve" => {
            let pools = server::pools(&settings).await.map_err(|e| e.to_string())?;
            let state = server::state(
                pools.clone(),
                settings.config.clone(),
                settings.turnstile()?,
            )
            .with_cache(settings.cache()?)
            .with_media(settings.media()?);
            tracing::info!(cache = settings.redis_url.is_some(), "page cache");
            let listener = TcpListener::bind(&settings.bind_addr)
                .await
                .map_err(|e| e.to_string())?;
            tracing::info!(addr = %settings.bind_addr, server = %settings.config.server_name, "listening");
            let (tx, rx) = tokio::sync::watch::channel(false);
            let mut worker_handle = match settings.run_worker {
                true => Some(tokio::spawn(worker(&settings, pools)?.run(rx))),
                false => None,
            };
            // If the worker dies, stop too, so the host starts a fresh copy.
            let (died_tx, died_rx) = tokio::sync::oneshot::channel();
            let stop = async move {
                let died =
                    server::stop_or_worker_ended(shutdown_signal(), worker_handle.as_mut()).await;
                let _ = died_tx.send((died, worker_handle));
            };
            server::serve(listener, state, stop)
                .await
                .map_err(|e| e.to_string())?;
            let _ = tx.send(true);
            match died_rx.await {
                Ok((true, _)) => return Err(WORKER_DIED.into()),
                Ok((false, Some(h))) => {
                    let _ = h.await;
                }
                _ => {}
            }
            Ok(())
        }
        other => Err(format!(
            "unknown command {other}; use serve, worker, migrate, grant-admin or move-media"
        )),
    }
}

fn worker(settings: &Settings, pools: db::Pools) -> Result<Worker, String> {
    Ok(Worker {
        pools,
        mailer: settings.mailer(),
        site_url: settings.config.public_site_url.clone(),
        league_email: settings.league_email.clone(),
        payments: settings.config.payments.clone(),
        media: settings.media()?,
        // A bad REDIS_URL is reported by `serve`; the worker just skips it.
        cache: settings.cache().unwrap_or_default(),
    })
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
