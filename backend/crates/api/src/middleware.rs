//! Steps every request passes through (design §2).
use crate::error::{REQUEST_ID, current_request_id};
use crate::extract::{client_ip, limit_key};
use crate::{AppError, AppState};
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::sync::Arc;
use tokio::sync::Semaphore;
use tracing::{Instrument, Span};

/// Gives every request a fresh ID (never one the visitor sent), makes it
/// available to error replies and logs, and returns it in `X-Request-Id`.
pub async fn request_id(req: Request, next: Next) -> Response {
    let id = uuid::Uuid::now_v7().to_string();
    let span = tracing::info_span!("request", request_id = %id, method = %req.method(), path = %shown_path(req.uri().path()));
    let mut res = {
        REQUEST_ID
            .scope(id.clone(), next.run(req))
            .instrument(span)
            .await
    };
    if let Ok(v) = HeaderValue::from_str(&id) {
        res.headers_mut().insert("x-request-id", v);
    }
    res
}

/// Saves must come from our own site, as JSON (design U8). Browsers always
/// send `Origin` on cross-site and same-site POSTs; tools that don't are refused.
pub async fn same_site_json(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let saves = matches!(
        *req.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    );
    if saves {
        let origin_ok = req
            .headers()
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|o| state.config.allowed_origins.iter().any(|a| a == o));
        if !origin_ok {
            return AppError::Forbidden("Saves must come from the LBA website.").into_response();
        }
        // The two routes that take a raw file instead of JSON.
        let path = req.uri().path();
        let posting = *req.method() == Method::POST;
        let photo_upload =
            posting && path.starts_with("/admin/teams/") && path.ends_with("/photos");
        let pdf_upload = posting && path == "/admin/files";
        let content_type = req
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|c| c.split(';').next())
            .map(|t| t.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let allowed = if photo_upload {
            matches!(
                content_type.as_str(),
                "image/jpeg" | "image/png" | "image/webp"
            )
        } else if pdf_upload {
            content_type == "application/pdf"
        } else {
            content_type == "application/json"
        };
        if !allowed {
            return AppError::UnsupportedMediaType.into_response();
        }
    }
    next.run(req).await
}

/// Coarse flood guard per IP address, per server (design §10).
pub async fn ip_limit(State(state): State<AppState>, req: Request, next: Next) -> Response {
    let (parts, body) = req.into_parts();
    let ip = match client_ip(&parts, &state) {
        Ok(ip) => ip,
        Err(e) => return e.into_response(),
    };
    if state.ip_limiter.check_key(&limit_key(ip)).is_err() {
        return AppError::RateLimited.into_response();
    }
    next.run(Request::from_parts(parts, body)).await
}

/// Turns the size limit's plain 413 into our JSON error shape.
pub async fn json_errors(req: Request, next: Next) -> Response {
    let res = next.run(req).await;
    if res.status() == axum::http::StatusCode::PAYLOAD_TOO_LARGE
        && res
            .headers()
            .get(header::CONTENT_TYPE)
            .is_none_or(|c| c != "application/json")
    {
        return AppError::TooLarge.into_response();
    }
    res
}

/// Runs a request to the end even if the visitor goes away or time runs out,
/// so a save is never cut off half way (design §22). The body is read first,
/// while the request can still be cancelled, so a slow sender can't hold on.
/// Goes inside the body size limit.
pub async fn finish_saves(
    State(slots): State<Arc<Semaphore>>,
    req: Request,
    next: Next,
) -> Response {
    // Looking things up saves nothing, so it may be cut off.
    if req.method() == Method::GET || req.method() == Method::HEAD {
        return next.run(req).await;
    }
    let (parts, body) = req.into_parts();
    let Ok(body) = axum::body::to_bytes(body, usize::MAX).await else {
        return AppError::TooLarge.into_response();
    };
    let req = Request::from_parts(parts, axum::body::Body::from(body));
    // Held by the save itself, so abandoned ones still count as in progress.
    let Ok(slot) = slots.try_acquire_owned() else {
        return AppError::Busy.into_response();
    };
    let id = current_request_id();
    let work = REQUEST_ID
        .scope(id, next.run(req))
        .instrument(Span::current());
    let save = tokio::spawn(async move {
        let res = work.await;
        drop(slot);
        res
    });
    match save.await {
        Ok(res) => res,
        Err(e) => AppError::Internal(e.to_string()).into_response(),
    }
}

/// The address as written to the log: a private calendar link is a password.
pub fn shown_path(path: &str) -> &str {
    if path.contains("/calendar/me/") {
        "/api/v1/calendar/me/(hidden)"
    } else {
        path
    }
}
