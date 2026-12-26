//! Logins (design §9). The browser holds a random session ID in an
//! HttpOnly cookie; the database holds only its SHA-256 fingerprint.
//! Saves also need the `x-csrf-token` header, which only our own pages can
//! read (from `GET /me`), on top of the same-site check in the middleware.
use crate::crypto::constant_time_eq;
use crate::tokens::{new_token, token_hash};
use crate::{AppError, AppState};
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, header};
use db::accounts::{RoleRow, SessionRow};
use domain::ids::AccountId;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

pub const COOKIE: &str = "__Host-lba_session";
/// Risky admin work needs a two-step code from the last 15 minutes.
pub const FRESH_MINUTES: i64 = 15;

/// The `Set-Cookie` value for a new session ID.
pub fn set_cookie(token: &str) -> HeaderValue {
    let max_age = i64::from(db::accounts::SESSION_MAX_DAYS) * 86_400;
    HeaderValue::from_str(&format!(
        "{COOKIE}={token}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={max_age}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(""))
}

pub fn clear_cookie() -> HeaderValue {
    HeaderValue::from_static(
        "__Host-lba_session=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0",
    )
}

/// A new session ID (text for the cookie, fingerprint for the database) and
/// a new form token.
pub fn new_session_secrets() -> (String, Vec<u8>, String) {
    let (token, hash) = new_token();
    let (csrf, _) = new_token();
    (token, hash, csrf)
}

/// Reads our cookie from the `Cookie` header and checks its shape.
pub fn session_hash(parts: &Parts) -> Option<Vec<u8>> {
    parts
        .headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .and_then(|(_, value)| token_hash(value))
}

/// Any live login, even one still waiting for its two-step code. Only the
/// two-step, log-out and "who am I" routes accept this.
#[derive(Debug, Clone)]
pub struct AnySession {
    pub id_sha256: Vec<u8>,
    pub row: SessionRow,
}

impl AnySession {
    pub fn account(&self) -> AccountId {
        self.row.account_id
    }

    pub fn waiting_for_two_step(&self) -> bool {
        self.row.mfa_enabled && self.row.mfa_verified_at.is_none()
    }

    fn fresh(&self) -> bool {
        self.row
            .mfa_verified_at
            .is_some_and(|t| OffsetDateTime::now_utc() - t < Duration::minutes(FRESH_MINUTES))
    }
}

impl FromRequestParts<AppState> for AnySession {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let hash = session_hash(parts).ok_or(AppError::SignedOut)?;
        // The write pool: a just-created session must be visible at once.
        let row = db::accounts::session(&state.pools.write, &hash)
            .await?
            .ok_or(AppError::SignedOut)?;
        // Saves must carry the form token, compared in constant time.
        if !matches!(parts.method, Method::GET | Method::HEAD) {
            let sent = parts
                .headers
                .get("x-csrf-token")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            if !constant_time_eq(sent.as_bytes(), row.csrf_token.as_bytes()) {
                return Err(AppError::Forbidden(
                    "Your page is out of date. Please reload and try again.",
                ));
            }
        }
        // Record activity at most every 5 minutes, to keep writes low.
        if OffsetDateTime::now_utc() - row.last_seen_at > Duration::minutes(5) {
            db::accounts::touch_session(&state.pools.write, &hash).await?;
        }
        Ok(Self {
            id_sha256: hash,
            row,
        })
    }
}

/// A complete login: the email is confirmed and, if two-step login is on,
/// the code was entered.
#[derive(Debug, Clone)]
pub struct Session(pub AnySession);

impl FromRequestParts<AppState> for Session {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let s = AnySession::from_request_parts(parts, state).await?;
        if s.waiting_for_two_step() {
            return Err(AppError::TwoStepNeeded);
        }
        Ok(Self(s))
    }
}

/// An admin: has a role, has two-step login switched on, and passed it in
/// this session. Admin work cannot start before two-step login is set up.
#[derive(Debug, Clone)]
pub struct Admin {
    pub session: AnySession,
    pub roles: Vec<RoleRow>,
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let Session(s) = Session::from_request_parts(parts, state).await?;
        let roles = db::accounts::roles(&state.pools.write, s.account()).await?;
        if roles.is_empty() {
            return Err(AppError::NotFound("Not found."));
        }
        if !s.row.mfa_enabled {
            return Err(AppError::TwoStepSetupNeeded);
        }
        if s.row.mfa_verified_at.is_none() {
            return Err(AppError::TwoStepNeeded);
        }
        Ok(Self { session: s, roles })
    }
}

impl Admin {
    pub fn is_league(&self) -> bool {
        self.roles.iter().any(|r| r.role == "league_admin")
    }

    /// The site's builder (design §13o): a league admin nobody in the
    /// website can remove.
    pub fn is_it(&self) -> bool {
        self.roles.iter().any(|r| r.it_admin)
    }

    pub fn team_ids(&self) -> Vec<Uuid> {
        self.roles.iter().filter_map(|r| r.team_id).collect()
    }

    pub fn can_manage(&self, team: Uuid) -> bool {
        self.is_league() || self.team_ids().contains(&team)
    }

    /// Refuses unless this admin manages the team. Looks the same as "no such
    /// team", so admins can't probe other teams (design U4).
    pub fn require_team(&self, team: Uuid) -> Result<(), AppError> {
        if self.can_manage(team) {
            Ok(())
        } else {
            Err(AppError::NotFound("Not found."))
        }
    }

    pub fn require_league(&self) -> Result<(), AppError> {
        if self.is_league() {
            Ok(())
        } else {
            Err(AppError::Forbidden("Only league admins can do this."))
        }
    }

    /// Risky work (changing admins, publishing forms) needs a recent code.
    pub fn require_fresh(&self) -> Result<(), AppError> {
        if self.session.fresh() {
            Ok(())
        } else {
            Err(AppError::TwoStepAgain)
        }
    }

    /// What the database's second lock is told.
    pub fn scope(&self) -> db::admin::Scope {
        db::admin::Scope {
            league: self.is_league(),
            team_ids: self.team_ids(),
            mfa: true,
        }
    }

    /// Who did it, for the audit trail: the account ID, never the email.
    pub fn actor(&self) -> String {
        format!("account:{}", self.session.account())
    }

    pub fn owner(&self) -> String {
        self.actor()
    }
}
