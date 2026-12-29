//! Accounts and logins (design §9).
//!
//! Rules:
//! - Creating an account and asking for a password reset always give the same
//!   reply, so nobody can use them to find out who has an account.
//! - Password checks are slow on purpose (Argon2id) and run off the main
//!   threads, at most 4 at once per server. A missing account still costs a
//!   full check, so timing gives nothing away.
//! - A session ID is replaced when the two-step code is entered, and every
//!   session ends when the password is reset.
use super::shared::{Checker, limit_hourly, limit_window};
use crate::crypto;
use crate::extract::{ClientIp, UserAgent, parse_json};
use crate::session::{AnySession, Session, clear_cookie, new_session_secrets, set_cookie};
use crate::tokens::{sha256, token_hash};
use crate::{AppError, AppState};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use domain::Email;
use domain::ids::AccountId;
use domain::password::NewPassword;
use serde::Deserialize;
use serde_json::json;
use std::sync::OnceLock;
use std::time::Duration;

const FIFTEEN_MIN: i64 = 15 * 60;

// ---------- password checks, off the main threads ----------

async fn password_slot(state: &AppState) -> Result<tokio::sync::OwnedSemaphorePermit, AppError> {
    tokio::time::timeout(
        Duration::from_secs(3),
        state.password_slots.clone().acquire_owned(),
    )
    .await
    .map_err(|_| AppError::Busy)?
    .map_err(|_| AppError::Busy)
}

pub(crate) async fn hash_password(state: &AppState, password: String) -> Result<String, AppError> {
    let _slot = password_slot(state).await?;
    tokio::task::spawn_blocking(move || crypto::hash_password(&password))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
        .map_err(AppError::Internal)
}

/// A real hash of a random password, so a check against a missing account
/// takes as long as a real one.
fn dummy_hash() -> &'static str {
    static DUMMY: OnceLock<String> = OnceLock::new();
    DUMMY.get_or_init(|| {
        let random = hex::encode(crypto::random_bytes::<16>());
        crypto::hash_password(&random).unwrap_or_default()
    })
}

async fn check_password(
    state: &AppState,
    password: String,
    hash: Option<String>,
) -> Result<bool, AppError> {
    let _slot = password_slot(state).await?;
    let real = hash.is_some();
    let ok = tokio::task::spawn_blocking(move || {
        let h = hash.unwrap_or_else(|| dummy_hash().to_owned());
        crypto::verify_password(&password, &h)
    })
    .await
    .map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(ok && real)
}

fn mfa_secret(state: &AppState, row: &db::accounts::TotpRow) -> Result<Vec<u8>, AppError> {
    crypto::decrypt(&state.config.mfa_key.0, &row.ciphertext, &row.nonce)
        .map_err(|e| AppError::Internal(format!("two-step secret unreadable: {e}")))
}

fn unix_now() -> u64 {
    u64::try_from(time::OffsetDateTime::now_utc().unix_timestamp()).unwrap_or(0)
}

fn with_cookie(mut res: Response, cookie: axum::http::HeaderValue) -> Response {
    res.headers_mut().append(header::SET_COOKIE, cookie);
    res
}

async fn queue_account_email(
    conn: &mut db::PgConnection,
    account: AccountId,
    purpose: &str,
) -> Result<(), AppError> {
    db::jobs::enqueue(
        conn,
        db::jobs::SEND_ACCOUNT_LINK,
        &json!({ "account_id": account.uuid(), "purpose": purpose }),
    )
    .await?;
    Ok(())
}

// ---------- create account, confirm email ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateIn {
    email: String,
    password: String,
    turnstile_token: String,
}

/// `POST /api/v1/accounts`: always 202 with the same message.
pub async fn create(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: CreateIn = parse_json(&body)?;
    let mut c = Checker::default();
    let email = c.check("email", Email::parse(&input.email));
    let password = c.check(
        "password",
        NewPassword::parse(&input.password, &input.email),
    );
    c.finish()?;
    let (Some(email), Some(password)) = (email, password) else {
        return Err(AppError::Internal("checked values missing".into()));
    };

    limit_hourly(
        &state,
        "account-create-ip",
        "ip",
        &ip.to_string(),
        state.config.limits.account_create_per_ip_per_hour,
    )
    .await?;
    // The bot check comes first, so junk can't use up someone's allowance.
    state.turnstile.verify(&input.turnstile_token, ip).await?;
    limit_hourly(
        &state,
        "account-email",
        "email",
        email.as_str(),
        state.config.limits.reset_per_email_per_hour,
    )
    .await?;

    // Hashed whether or not the account exists, so both take as long.
    let hash = hash_password(&state, password.expose().to_owned()).await?;
    let mut tx = state.pools.write.begin().await?;
    match db::accounts::insert(&mut tx, email.as_str(), &hash).await? {
        Some(id) => {
            queue_account_email(&mut tx, id, db::accounts::VERIFY_ACCOUNT).await?;
            db::audit::record(
                &mut tx,
                "visitor",
                "account.created",
                "account",
                id.uuid(),
                &["email"],
                &crate::error::current_request_id(),
            )
            .await?;
        }
        None => {
            // Already has an account: tell the owner by email, not the visitor.
            if let Some(id) = db::accounts::id_for_email(&mut *tx, email.as_str()).await? {
                queue_account_email(&mut tx, id, "already_registered").await?;
            }
        }
    }
    tx.commit().await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "message": "Check your email for a link to finish creating your account." })),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyIn {
    token: String,
    /// So a link can't finish an account somebody else set up in your name.
    password: String,
}

/// `POST /api/v1/accounts/verify`
pub async fn verify(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: VerifyIn = parse_json(&body)?;
    limit_hourly(
        &state,
        "link-ip",
        "ip",
        &ip.to_string(),
        state.config.limits.link_per_ip_per_hour,
    )
    .await?;
    let hash = token_hash(&input.token).ok_or(AppError::NotFound(
        "This link has expired or was already used.",
    ))?;
    let mut tx = state.pools.write.begin().await?;
    let account = db::accounts::consume_link(&mut tx, db::accounts::VERIFY_ACCOUNT, &hash)
        .await?
        .ok_or(AppError::NotFound(
            "This link has expired or was already used.",
        ))?;
    // A wrong password rolls everything back, so the link can be tried again.
    let stored = db::accounts::password_hash(&mut *tx, account).await?;
    if !check_password(&state, input.password, stored).await? {
        return Err(AppError::field(
            "password",
            "That isn't the password this account was made with. If you didn't make it, use \"Forgot password\" to set your own.",
        ));
    }
    db::accounts::mark_verified(&mut tx, account).await?;
    db::audit::record(
        &mut tx,
        "visitor",
        "account.verified",
        "account",
        account.uuid(),
        &["email_verified_at"],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "message": "Your email is confirmed. You can log in now." })).into_response())
}

// ---------- password reset ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResetRequestIn {
    email: String,
    turnstile_token: String,
}

/// `POST /api/v1/accounts/password-reset`: always 202 with the same message.
pub async fn reset_request(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ResetRequestIn = parse_json(&body)?;
    let email = Email::parse(&input.email).map_err(|e| AppError::field("email", e.0))?;
    limit_hourly(
        &state,
        "link-ip",
        "ip",
        &ip.to_string(),
        state.config.limits.link_per_ip_per_hour,
    )
    .await?;
    // The bot check comes first, so junk can't use up someone's allowance.
    state.turnstile.verify(&input.turnstile_token, ip).await?;
    limit_hourly(
        &state,
        "account-email",
        "email",
        email.as_str(),
        state.config.limits.reset_per_email_per_hour,
    )
    .await?;
    let mut tx = state.pools.write.begin().await?;
    if let Some(id) = db::accounts::id_for_email(&mut *tx, email.as_str()).await? {
        queue_account_email(&mut tx, id, db::accounts::RESET_PASSWORD).await?;
    }
    tx.commit().await?;
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "message": "If that email has an account, we've sent a link to reset the password." })),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResetConfirmIn {
    token: String,
    password: String,
}

/// `POST /api/v1/accounts/password-reset/confirm`: sets the new password and
/// ends every session on the account.
pub async fn reset_confirm(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ResetConfirmIn = parse_json(&body)?;
    limit_hourly(
        &state,
        "link-ip",
        "ip",
        &ip.to_string(),
        state.config.limits.link_per_ip_per_hour,
    )
    .await?;
    let token = token_hash(&input.token).ok_or(AppError::NotFound(
        "This link has expired or was already used.",
    ))?;
    NewPassword::parse(&input.password, "").map_err(|e| AppError::field("password", e.0))?;
    let hash = hash_password(&state, input.password.clone()).await?;

    let mut tx = state.pools.write.begin().await?;
    let account = db::accounts::consume_link(&mut tx, db::accounts::RESET_PASSWORD, &token)
        .await?
        .ok_or(AppError::NotFound(
            "This link has expired or was already used.",
        ))?;
    let email = db::accounts::email_of(&mut *tx, account)
        .await?
        .unwrap_or_default();
    // Now the email is known: check the password doesn't contain it. If it
    // does, nothing is saved and the link still works.
    NewPassword::parse(&input.password, &email).map_err(|e| AppError::field("password", e.0))?;
    db::accounts::set_password(&mut tx, account, &hash).await?;
    db::accounts::mark_verified(&mut tx, account).await?;
    db::accounts::retire_links(&mut tx, account, db::accounts::RESET_PASSWORD).await?;
    let ended = db::accounts::delete_all_sessions(&mut tx, account).await?;
    db::audit::record(
        &mut tx,
        "visitor",
        "account.password_reset",
        "account",
        account.uuid(),
        &["password_hash"],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    tracing::info!(sessions_ended = ended, "password reset");
    Ok(Json(json!({ "message": "Your password is changed. Please log in." })).into_response())
}

// ---------- logging in and out ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginIn {
    email: String,
    password: String,
}

/// `POST /api/v1/session`
pub async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: LoginIn = parse_json(&body)?;
    if input.password.chars().count() > 128 {
        return Err(AppError::field(
            "password",
            "Passwords can be at most 128 characters.",
        ));
    }
    let email = Email::parse(&input.email).ok();
    let email_key = email.as_ref().map_or_else(
        || input.email.trim().to_lowercase(),
        |e| e.as_str().to_owned(),
    );
    let limits = &state.config.limits;
    limit_window(
        &state,
        "login-ip",
        "ip",
        &ip.to_string(),
        FIFTEEN_MIN,
        limits.login_per_ip_per_15_min,
    )
    .await?;
    limit_window(
        &state,
        "login-account",
        "email",
        &email_key,
        FIFTEEN_MIN,
        limits.login_per_account_per_15_min,
    )
    .await?;

    let row = match &email {
        Some(e) => db::accounts::for_login(&state.pools.write, e.as_str()).await?,
        None => None,
    };
    let ok = check_password(
        &state,
        input.password,
        row.as_ref().map(|r| r.password_hash.clone()),
    )
    .await?;
    let Some(row) = row.filter(|_| ok) else {
        return Err(AppError::Forbidden("That email and password don't match."));
    };
    if !row.verified {
        // Counted with the other emails to this address.
        let more = match &email {
            Some(e) => limit_hourly(
                &state,
                "account-email",
                "email",
                e.as_str(),
                state.config.limits.reset_per_email_per_hour,
            )
            .await
            .is_ok(),
            None => false,
        };
        if more {
            let mut tx = state.pools.write.begin().await?;
            queue_account_email(&mut tx, row.id, db::accounts::VERIFY_ACCOUNT).await?;
            tx.commit().await?;
        }
        return Err(AppError::Conflict(
            "Please confirm your email first. We've sent you a new link.",
        ));
    }

    let totp = db::accounts::totp(&state.pools.write, row.id).await?;
    let roles = db::accounts::roles(&state.pools.write, row.id).await?;
    let two_step = match (totp.is_some_and(|t| t.enabled), roles.is_empty()) {
        (true, _) => "required",
        (false, false) => "setup_required",
        (false, true) => "none",
    };

    let (token, hash, csrf) = new_session_secrets();
    let mut tx = state.pools.write.begin().await?;
    db::accounts::create_session(&mut tx, &hash, row.id, &csrf, &ip.to_string(), &ua).await?;
    db::audit::record(
        &mut tx,
        &format!("account:{}", row.id),
        "session.started",
        "account",
        row.id.uuid(),
        &[],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    let res = Json(json!({ "two_step": two_step, "csrf_token": csrf })).into_response();
    Ok(with_cookie(res, set_cookie(&token)))
}

/// `POST /api/v1/session/end`
pub async fn logout(
    State(state): State<AppState>,
    session: AnySession,
) -> Result<Response, AppError> {
    db::accounts::delete_session(&state.pools.write, &session.id_sha256).await?;
    Ok(with_cookie(
        StatusCode::NO_CONTENT.into_response(),
        clear_cookie(),
    ))
}

/// `GET /api/v1/me`: who is logged in, and the form token for saves.
pub async fn me(State(state): State<AppState>, session: AnySession) -> Result<Response, AppError> {
    let waiting = session.waiting_for_two_step();
    let roles = if waiting {
        Vec::new()
    } else {
        db::accounts::roles(&state.pools.write, session.account()).await?
    };
    let codes_left = if session.row.mfa_enabled {
        db::accounts::recovery_codes_left(&state.pools.write, session.account()).await?
    } else {
        0
    };
    Ok(Json(json!({
        "email": session.row.email,
        "two_step_enabled": session.row.mfa_enabled,
        "two_step_needed": waiting,
        "is_admin": !roles.is_empty(),
        "roles": roles,
        "recovery_codes_left": codes_left,
        "csrf_token": session.row.csrf_token,
    }))
    .into_response())
}

// ---------- two-step login ----------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoStepIn {
    code: Option<String>,
    recovery_code: Option<String>,
}

/// Gives the session a new ID after a passed code, and sets the cookie.
async fn rotate(tx: &mut db::PgConnection, old: &[u8]) -> Result<(String, String), AppError> {
    let (token, hash, csrf) = new_session_secrets();
    if !db::accounts::rotate_after_mfa(tx, old, &hash, &csrf).await? {
        return Err(AppError::SignedOut);
    }
    Ok((token, csrf))
}

/// `POST /api/v1/session/two-step`: the code from the app, or a recovery code.
/// Also used by admins to "refresh" before risky work.
pub async fn two_step(
    State(state): State<AppState>,
    session: AnySession,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: TwoStepIn = parse_json(&body)?;
    let account = session.account();
    limit_window(
        &state,
        "two-step",
        "account",
        &account.to_string(),
        FIFTEEN_MIN,
        state.config.limits.two_step_per_account_per_15_min,
    )
    .await?;
    let totp = db::accounts::totp(&state.pools.write, account)
        .await?
        .filter(|t| t.enabled)
        .ok_or(AppError::Conflict(
            "Two-step login isn't turned on for this account.",
        ))?;

    let mut tx = state.pools.write.begin().await?;
    let used_recovery = match (input.code.as_deref(), input.recovery_code.as_deref()) {
        (Some(code), None) => {
            let secret = mfa_secret(&state, &totp)?;
            let step = crypto::totp_check(&secret, code.trim(), unix_now())
                .and_then(|s| i64::try_from(s).ok())
                .ok_or(AppError::field(
                    "code",
                    "That code didn't work. Codes change every 30 seconds.",
                ))?;
            if !db::accounts::use_totp_step(&mut tx, account, step, false).await? {
                return Err(AppError::field(
                    "code",
                    "That code was already used. Please wait for the next one.",
                ));
            }
            false
        }
        (None, Some(recovery)) => {
            let hash = sha256(crypto::normalise_recovery_code(recovery).as_bytes());
            if !db::accounts::use_recovery_code(&mut tx, account, &hash).await? {
                return Err(AppError::field(
                    "recovery_code",
                    "That recovery code didn't work or was already used.",
                ));
            }
            true
        }
        _ => return Err(AppError::field("code", "Please enter a code.")),
    };
    let (token, csrf) = rotate(&mut tx, &session.id_sha256).await?;
    let action = if used_recovery {
        "two_step.recovery_code_used"
    } else {
        "two_step.passed"
    };
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        action,
        "account",
        account.uuid(),
        &[],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    let left = db::accounts::recovery_codes_left(&state.pools.write, account).await?;
    let res = Json(json!({ "csrf_token": csrf, "recovery_codes_left": left })).into_response();
    Ok(with_cookie(res, set_cookie(&token)))
}

/// `POST /api/v1/me/two-step/setup`: a new secret and its QR code. Nothing
/// changes until a first code is entered with `enable`.
pub async fn setup(
    State(state): State<AppState>,
    Session(session): Session,
) -> Result<Response, AppError> {
    if session.row.mfa_enabled {
        return Err(AppError::Conflict("Two-step login is already on."));
    }
    let secret = crypto::random_bytes::<20>();
    let sealed = crypto::encrypt(&state.config.mfa_key.0, &secret).map_err(AppError::Internal)?;
    let mut tx = state.pools.write.begin().await?;
    if !db::accounts::save_pending_totp(
        &mut tx,
        session.account(),
        &sealed.ciphertext,
        &sealed.nonce,
    )
    .await?
    {
        return Err(AppError::Conflict("Two-step login is already on."));
    }
    tx.commit().await?;
    let uri = crypto::otpauth_uri(&secret, &session.row.email);
    let qr = crypto::qr_svg(&uri).map_err(AppError::Internal)?;
    Ok(Json(json!({
        "qr_svg": qr,
        "secret": data_encoding::BASE32_NOPAD.encode(&secret),
        "uri": uri,
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodeIn {
    code: String,
}

/// `POST /api/v1/me/two-step/enable`: the first code switches two-step login
/// on and returns 10 recovery codes, shown this once only.
pub async fn enable(
    State(state): State<AppState>,
    Session(session): Session,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: CodeIn = parse_json(&body)?;
    let account = session.account();
    limit_window(
        &state,
        "two-step",
        "account",
        &account.to_string(),
        FIFTEEN_MIN,
        state.config.limits.two_step_per_account_per_15_min,
    )
    .await?;
    let totp = db::accounts::totp(&state.pools.write, account)
        .await?
        .ok_or(AppError::Conflict("Please start the setup first."))?;
    if totp.enabled {
        return Err(AppError::Conflict("Two-step login is already on."));
    }
    let secret = mfa_secret(&state, &totp)?;
    let step = crypto::totp_check(&secret, input.code.trim(), unix_now())
        .and_then(|s| i64::try_from(s).ok())
        .ok_or(AppError::field(
            "code",
            "That code didn't work. Check the time on your phone is set automatically.",
        ))?;

    let codes = crypto::recovery_codes();
    let hashes: Vec<Vec<u8>> = codes.iter().map(|c| sha256(c.as_bytes())).collect();
    let mut tx = state.pools.write.begin().await?;
    if !db::accounts::use_totp_step(&mut tx, account, step, true).await? {
        return Err(AppError::field(
            "code",
            "That code was already used. Please wait for the next one.",
        ));
    }
    db::accounts::replace_recovery_codes(&mut tx, account, &hashes).await?;
    let (token, csrf) = rotate(&mut tx, &session.id_sha256).await?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        "two_step.enabled",
        "account",
        account.uuid(),
        &["mfa_totp"],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    let res = Json(json!({ "recovery_codes": codes, "csrf_token": csrf })).into_response();
    Ok(with_cookie(res, set_cookie(&token)))
}

/// `POST /api/v1/me/two-step/recovery-codes`: 10 new codes; the old ones stop
/// working. Needs a code from the last 15 minutes.
pub async fn new_recovery_codes(
    State(state): State<AppState>,
    Session(session): Session,
) -> Result<Response, AppError> {
    let fresh = session.row.mfa_verified_at.is_some_and(|t| {
        time::OffsetDateTime::now_utc() - t < time::Duration::minutes(crate::session::FRESH_MINUTES)
    });
    if !session.row.mfa_enabled {
        return Err(AppError::Conflict(
            "Two-step login isn't turned on for this account.",
        ));
    }
    if !fresh {
        return Err(AppError::TwoStepAgain);
    }
    let codes = crypto::recovery_codes();
    let hashes: Vec<Vec<u8>> = codes.iter().map(|c| sha256(c.as_bytes())).collect();
    let account = session.account();
    let mut tx = state.pools.write.begin().await?;
    db::accounts::replace_recovery_codes(&mut tx, account, &hashes).await?;
    db::audit::record(
        &mut tx,
        &format!("account:{account}"),
        "two_step.recovery_codes_replaced",
        "account",
        account.uuid(),
        &["recovery_codes"],
        &crate::error::current_request_id(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "recovery_codes": codes })).into_response())
}
