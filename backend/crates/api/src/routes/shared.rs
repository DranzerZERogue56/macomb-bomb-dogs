//! Helpers the save routes share.
use crate::tokens::{sha256, subject};
use crate::{AppError, AppState};
use domain::Invalid;
use std::net::IpAddr;

/// Who owns an idempotency key before logins exist: a fingerprint of the IP address.
pub fn owner_for_ip(ip: IpAddr) -> String {
    let h = subject("owner-ip", &ip.to_string());
    format!("ip:{}", hex::encode(h.get(..16).unwrap_or(&h)))
}

/// An address is counted by its network (see `limit_key`).
fn counted(kind: &str, value: &str) -> String {
    match value.parse() {
        Ok(ip) if kind == "ip" => crate::extract::limit_key(ip).to_string(),
        _ => value.to_owned(),
    }
}

/// Fingerprint of the request minus one-time values, for idempotency (design C10).
pub fn request_hash<T: serde::Serialize>(value: &T) -> Result<Vec<u8>, AppError> {
    serde_json::to_vec(value)
        .map(|b| sha256(&b))
        .map_err(|e| AppError::Internal(e.to_string()))
}

/// One hourly limit counted in Postgres (shared by every server).
pub async fn limit_hourly(
    state: &AppState,
    bucket: &str,
    kind: &str,
    value: &str,
    limit: i32,
) -> Result<(), AppError> {
    let value = counted(kind, value);
    let allowed = db::rate_limit::hit(
        &state.pools.write,
        bucket,
        &subject(kind, &value),
        3600,
        limit,
    )
    .await?;
    if allowed {
        Ok(())
    } else {
        Err(AppError::RateLimited)
    }
}

/// A limit over any window, counted in Postgres (shared by every server).
pub async fn limit_window(
    state: &AppState,
    bucket: &str,
    kind: &str,
    value: &str,
    window_secs: i64,
    limit: i32,
) -> Result<(), AppError> {
    let value = counted(kind, value);
    let allowed = db::rate_limit::hit(
        &state.pools.write,
        bucket,
        &subject(kind, &value),
        window_secs,
        limit,
    )
    .await?;
    if allowed {
        Ok(())
    } else {
        Err(AppError::RateLimited)
    }
}

/// Collects field errors while turning raw text into checked types.
#[derive(Default)]
pub struct Checker {
    errors: Vec<crate::error::FieldError>,
}

impl Checker {
    pub fn check<T>(&mut self, field: &str, r: Result<T, Invalid>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.errors.push(crate::error::FieldError::new(field, e.0));
                None
            }
        }
    }

    pub fn fail(&mut self, field: &str, message: &str) {
        self.errors
            .push(crate::error::FieldError::new(field, message));
    }

    pub fn finish(self) -> Result<(), AppError> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(AppError::Validation(self.errors))
        }
    }
}
