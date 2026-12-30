//! Runs a save at most once per idempotency key (design C10).
use crate::{AppError, AppState};
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use db::idempotency::{self, Claim};
use std::future::Future;
use uuid::Uuid;

/// `request_sha256` must cover everything that defines the request except
/// one-time values such as the bot-check token, so an honest retry matches.
pub async fn run<F, Fut>(
    state: &AppState,
    owner: &str,
    route: &str,
    key: Uuid,
    request_sha256: &[u8],
    work: F,
) -> Result<Response, AppError>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<(StatusCode, serde_json::Value), AppError>>,
{
    let pool = &state.pools.write;
    match idempotency::claim(pool, owner, route, key, request_sha256).await? {
        Claim::New => {}
        Claim::Replay { status, body } => {
            let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
            return Ok((status, Json(body)).into_response());
        }
        Claim::InProgress => {
            return Err(AppError::Conflict(
                "Still working on your last try. Please wait a moment.",
            ));
        }
        Claim::Mismatch => {
            return Err(AppError::field(
                "idempotency_key",
                "This key was already used for a different request.",
            ));
        }
    }
    match work().await {
        Ok((status, body)) => {
            idempotency::finish(pool, owner, route, key, status.as_u16(), &body).await?;
            Ok((status, Json(body)).into_response())
        }
        Err(e) if e.is_final() => {
            idempotency::finish(pool, owner, route, key, e.status().as_u16(), &e.body()).await?;
            Err(e)
        }
        Err(e) => {
            if let Err(release_err) = idempotency::release(pool, owner, route, key).await {
                tracing::warn!(error = %release_err, "could not release idempotency key");
            }
            Err(e)
        }
    }
}
