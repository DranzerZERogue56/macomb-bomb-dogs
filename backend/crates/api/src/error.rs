//! One error type for every reply (design §11). Visitors get a safe message;
//! details go to the logs only.
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

tokio::task_local! {
    /// The current request's ID, set by the request-ID middleware.
    pub static REQUEST_ID: String;
}

pub fn current_request_id() -> String {
    REQUEST_ID.try_with(Clone::clone).unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl FieldError {
    pub fn new(field: &str, message: &str) -> Self {
        Self {
            field: field.to_owned(),
            message: message.to_owned(),
        }
    }
}

#[derive(Debug)]
pub enum AppError {
    /// 422: the request was the right shape but some values failed their checks.
    Validation(Vec<FieldError>),
    /// 400: the request itself was malformed.
    BadRequest(&'static str),
    /// 403: wrong site, failed bot check.
    Forbidden(&'static str),
    /// 401: not logged in, or the login has ended.
    SignedOut,
    /// 401: password was right; the two-step code is still needed.
    TwoStepNeeded,
    /// 403: admins must switch on two-step login before doing admin work.
    TwoStepSetupNeeded,
    /// 403: risky admin work needs a two-step code from the last 15 minutes.
    TwoStepAgain,
    /// 404: doesn't exist, or isn't yours (shown the same, design U4).
    NotFound(&'static str),
    /// 409: can't be done right now (closed, full, still working).
    Conflict(&'static str),
    /// 413: too large.
    TooLarge,
    /// 415: not JSON.
    UnsupportedMediaType,
    /// 429: too many tries.
    RateLimited,
    /// 503: overloaded; try again with the same idempotency key.
    Busy,
    /// 500: our fault. The text goes to logs only.
    Internal(String),
}

impl AppError {
    pub fn field(field: &str, message: &str) -> Self {
        Self::Validation(vec![FieldError::new(field, message)])
    }

    /// Whether this outcome is final for an idempotency key. Busy, rate-limit,
    /// bot-check and server errors are not: the visitor may retry.
    pub fn is_final(&self) -> bool {
        !matches!(
            self,
            AppError::Busy
                | AppError::RateLimited
                | AppError::Internal(_)
                | AppError::Forbidden(_)
                | AppError::SignedOut
                | AppError::TwoStepNeeded
                | AppError::TwoStepSetupNeeded
                | AppError::TwoStepAgain
        )
    }

    pub fn status(&self) -> StatusCode {
        match self {
            AppError::Validation(_) => StatusCode::UNPROCESSABLE_ENTITY,
            AppError::BadRequest(_) => StatusCode::BAD_REQUEST,
            AppError::Forbidden(_) => StatusCode::FORBIDDEN,
            AppError::SignedOut | AppError::TwoStepNeeded => StatusCode::UNAUTHORIZED,
            AppError::TwoStepSetupNeeded | AppError::TwoStepAgain => StatusCode::FORBIDDEN,
            AppError::NotFound(_) => StatusCode::NOT_FOUND,
            AppError::Conflict(_) => StatusCode::CONFLICT,
            AppError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            AppError::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            AppError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            AppError::Busy => StatusCode::SERVICE_UNAVAILABLE,
            AppError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// The JSON body a visitor sees.
    pub fn body(&self) -> serde_json::Value {
        let (code, message, fields) = match self {
            AppError::Validation(f) => (
                "validation",
                "Please check the highlighted fields.",
                Some(f),
            ),
            AppError::BadRequest(m) => ("bad_request", *m, None),
            AppError::Forbidden(m) => ("forbidden", *m, None),
            AppError::SignedOut => ("signed_out", "Please log in.", None),
            AppError::TwoStepNeeded => (
                "two_step_required",
                "Please enter the code from your authenticator app.",
                None,
            ),
            AppError::TwoStepSetupNeeded => (
                "two_step_setup_required",
                "Admins must turn on two-step login first.",
                None,
            ),
            AppError::TwoStepAgain => (
                "two_step_again",
                "For safety, please enter a fresh code from your authenticator app.",
                None,
            ),
            AppError::NotFound(m) => ("not_found", *m, None),
            AppError::Conflict(m) => ("conflict", *m, None),
            AppError::TooLarge => ("too_large", "That request is too large.", None),
            AppError::UnsupportedMediaType => {
                ("unsupported", "Requests must be sent as JSON.", None)
            }
            AppError::RateLimited => (
                "rate_limited",
                "Too many tries. Please wait a little and try again.",
                None,
            ),
            AppError::Busy => (
                "busy",
                "We're busy right now. Trying again in a moment usually works.",
                None,
            ),
            AppError::Internal(_) => (
                "internal",
                "Something went wrong on our side. Please try again.",
                None,
            ),
        };
        let mut body = serde_json::json!({
            "error": { "code": code, "message": message },
            "request_id": current_request_id(),
        });
        if let (Some(fields), Some(err)) = (fields, body.get_mut("error"))
            && let Some(obj) = err.as_object_mut()
        {
            obj.insert("fields".into(), serde_json::json!(fields));
        }
        body
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        if let AppError::Internal(detail) = &self {
            tracing::error!(error = %detail, "request failed");
        }
        let mut res = (self.status(), Json(self.body())).into_response();
        if matches!(self, AppError::Busy | AppError::RateLimited) {
            res.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                axum::http::HeaderValue::from_static("2"),
            );
        }
        res
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        match &e {
            sqlx::Error::PoolTimedOut => AppError::Busy,
            sqlx::Error::Database(db) => match db.code().as_deref() {
                // serialization failure, deadlock, lock timeout, statement timeout, too many connections
                Some("40001" | "40P01" | "55P03" | "57014" | "53300") => AppError::Busy,
                // unique rule: a slug, jersey number or similar is taken
                Some("23505") => AppError::Conflict("That's already taken. Please choose another."),
                // refers to something that doesn't exist (a team, program...)
                Some("23503") => AppError::Conflict("Something this refers to doesn't exist."),
                // the database's second lock refused an admin write (design D11)
                Some("42501") => {
                    tracing::warn!(error = %e, "database refused a write (permission or row security)");
                    AppError::NotFound("Not found.")
                }
                _ => AppError::Internal(e.to_string()),
            },
            _ => AppError::Internal(e.to_string()),
        }
    }
}
