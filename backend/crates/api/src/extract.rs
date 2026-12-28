//! Reading requests safely.
use crate::{AppError, AppState};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;
use std::net::{IpAddr, SocketAddr};
use uuid::Uuid;

/// The visitor's IP address. Cloudflare's header is trusted only when the
/// server is set up to accept traffic from Cloudflare alone (design U10).
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub IpAddr);

impl FromRequestParts<AppState> for ClientIp {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        client_ip(parts, state).map(ClientIp)
    }
}

pub fn client_ip(parts: &Parts, state: &AppState) -> Result<IpAddr, AppError> {
    if state.config.trust_cf_connecting_ip
        && let Some(ip) = parts
            .headers
            .get("cf-connecting-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<IpAddr>().ok())
    {
        return Ok(ip);
    }
    parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
        .ok_or_else(|| AppError::Internal("no connection info".into()))
}

/// The address limits are counted against. An IPv6 network (/64) is one
/// home or phone with countless addresses, so it counts as one visitor.
pub fn limit_key(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !u128::from(u64::MAX)).into()),
        v4 => v4,
    }
}

/// The browser's description of itself, cut to 400 characters (design F2).
#[derive(Debug, Clone)]
pub struct UserAgent(pub String);

impl<S: Send + Sync> FromRequestParts<S> for UserAgent {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, AppError> {
        let ua = parts
            .headers
            .get(axum::http::header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .chars()
            .filter(|c| !c.is_control())
            .take(400)
            .collect();
        Ok(UserAgent(ua))
    }
}

/// The `Idempotency-Key` header: required on every save (design C10).
#[derive(Debug, Clone, Copy)]
pub struct IdempotencyKey(pub Uuid);

impl<S: Send + Sync> FromRequestParts<S> for IdempotencyKey {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, AppError> {
        parts
            .headers
            .get("idempotency-key")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(IdempotencyKey)
            .ok_or(AppError::BadRequest(
                "Each save needs an Idempotency-Key header (a UUID).",
            ))
    }
}

/// Reads a JSON body into an exact shape. Unknown fields, wrong types and bad
/// JSON are refused. The reply never repeats what was sent (design §11).
pub fn parse_json<T: DeserializeOwned>(body: &[u8]) -> Result<T, AppError> {
    serde_json::from_slice(body).map_err(|e| {
        tracing::info!(error = %e, "refused request body");
        AppError::field(
            "body",
            "The request has fields that aren't allowed, is missing fields, or has a field of the wrong type.",
        )
    })
}

/// Reads a query string into an exact shape.
pub fn parse_query<T: DeserializeOwned>(query: Option<&str>) -> Result<T, AppError> {
    serde_urlencoded::from_str(query.unwrap_or("")).map_err(|_| {
        AppError::field(
            "query",
            "The address has settings that aren't allowed or aren't valid.",
        )
    })
}
