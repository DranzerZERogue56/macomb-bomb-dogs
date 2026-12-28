//! The contact form.
use super::shared::{Checker, limit_hourly, owner_for_ip, request_hash};
use crate::extract::{ClientIp, IdempotencyKey, parse_json};
use crate::{AppError, AppState, idempotent};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::{Email, FreeText, Invalid, PersonName};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContactIn {
    full_name: String,
    email: String,
    subject: String,
    message: String,
    #[serde(skip_serializing)]
    turnstile_token: String,
}

fn one_line(raw: &str) -> Result<FreeText<120>, Invalid> {
    let text = FreeText::<120>::parse(raw)?;
    if text.as_str().contains('\n') {
        return Err(Invalid("Keep this to one line."));
    }
    Ok(text)
}

/// `POST /api/v1/contact`
pub async fn create(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ContactIn = parse_json(&body)?;
    let mut c = Checker::default();
    let name = c.check("full_name", PersonName::parse(&input.full_name));
    let email = c.check("email", Email::parse(&input.email));
    // It becomes an email subject, so it has to be a single line.
    let subject = c.check("subject", one_line(&input.subject));
    let message = c.check("message", FreeText::<2000>::parse(&input.message));
    c.finish()?;
    let (Some(name), Some(email), Some(subject), Some(message)) = (name, email, subject, message)
    else {
        return Err(AppError::Internal("checked values missing".into()));
    };
    let owner = owner_for_ip(ip);
    let hash = request_hash(&input)?;
    idempotent::run(&state, &owner, "contact.create", key, &hash, || async {
        state.turnstile.verify(&input.turnstile_token, ip).await?;
        let l = &state.config.limits;
        limit_hourly(
            &state,
            "contact-email",
            "email",
            email.as_str(),
            l.contact_per_email_per_hour,
        )
        .await?;
        limit_hourly(
            &state,
            "contact-ip",
            "ip",
            &ip.to_string(),
            l.contact_per_ip_per_hour,
        )
        .await?;
        let mut tx = state.pools.write.begin().await?;
        let ip_text = ip.to_string();
        let id = db::contact::insert(
            &mut tx,
            &db::contact::NewContact {
                full_name: name.as_str(),
                email: email.as_str(),
                subject: subject.as_str(),
                body: message.as_str(),
                ip: &ip_text,
            },
        )
        .await?;
        db::jobs::enqueue(
            &mut tx,
            db::jobs::NOTIFY_CONTACT,
            &serde_json::json!({ "contact_id": id.uuid() }),
        )
        .await?;
        tx.commit().await?;
        Ok((
            StatusCode::ACCEPTED,
            serde_json::json!({ "message": "Thanks! We'll get back to you soon." }),
        ))
    })
    .await
}
