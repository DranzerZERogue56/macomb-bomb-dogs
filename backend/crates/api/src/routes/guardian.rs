//! A parent or guardian's consent for a player under 18 (design §6b).
use super::public::DocumentOut;
use super::registrations::{SignatureIn, check_signature};
use super::shared::{Checker, limit_hourly, owner_for_ip, request_hash};
use crate::extract::{ClientIp, IdempotencyKey, UserAgent, parse_json};
use crate::tokens::token_hash;
use crate::{AppError, AppState, idempotent};
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::PersonName;
use domain::ids::{ProgramId, RegistrationId};
use domain::kinds::SignerRole;
use domain::status::RegistrationStatus;
use serde::{Deserialize, Serialize};

const USED: AppError = AppError::NotFound("This link has expired or was already used.");

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ViewIn {
    token: String,
}

/// `POST /api/v1/guardian/view`: shows what the guardian is agreeing to,
/// without using the link up. (The token travels in the body, never the
/// address, so it can't leak through logs or the Referer header.)
pub async fn view(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    body: Bytes,
) -> Result<Json<serde_json::Value>, AppError> {
    let input: ViewIn = parse_json(&body)?;
    let hash = token_hash(&input.token).ok_or(USED)?;
    limit_hourly(
        &state,
        "link-ip",
        "ip",
        &ip.to_string(),
        state.config.limits.link_per_ip_per_hour,
    )
    .await?;
    let mut tx = state.pools.write.begin().await?;
    let id = db::links::peek(&mut *tx, db::links::GUARDIAN_CONSENT, &hash)
        .await?
        .ok_or(USED)?;
    let reg = db::registrations::lock(&mut tx, id).await?.ok_or(USED)?;
    if reg.status != RegistrationStatus::AwaitingGuardian.as_db() {
        return Err(USED);
    }
    let guardian = db::registrations::guardian(&mut tx, id)
        .await?
        .ok_or(USED)?;
    let docs: Vec<DocumentOut> =
        db::documents::current_for_program(&mut *tx, ProgramId::from_uuid(reg.program_id), true)
            .await?
            .into_iter()
            .map(DocumentOut::from)
            .collect();
    tx.rollback().await?;
    Ok(Json(serde_json::json!({
        "player_name": reg.full_name,
        "date_of_birth": reg.date_of_birth,
        "program_name": reg.program_name,
        "guardian_name": guardian.full_name,
        "documents": docs,
    })))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ConsentIn {
    token: String,
    consent: bool,
    signature: SignatureIn,
}

/// `POST /api/v1/guardian/consent`: the guardian consents and signs every form.
pub async fn consent(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: ConsentIn = parse_json(&body)?;
    let hash = token_hash(&input.token).ok_or(USED)?;
    if !input.consent {
        return Err(AppError::field(
            "consent",
            "Please give your consent to continue.",
        ));
    }
    let owner = owner_for_ip(ip);
    let req_hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &owner,
        "guardian.consent",
        key,
        &req_hash,
        || async {
            limit_hourly(
                &state,
                "link-ip",
                "ip",
                &ip.to_string(),
                state.config.limits.link_per_ip_per_hour,
            )
            .await?;
            let mut tx = state.pools.write.begin().await?;
            // Consumed inside the transaction: if anything below fails, the link still works.
            let id: RegistrationId =
                db::links::consume(&mut tx, db::links::GUARDIAN_CONSENT, &hash)
                    .await?
                    .ok_or(USED)?;
            let reg = db::registrations::lock(&mut tx, id).await?.ok_or(USED)?;
            if reg.status != RegistrationStatus::AwaitingGuardian.as_db() {
                return Err(USED);
            }
            let guardian = db::registrations::guardian(&mut tx, id)
                .await?
                .ok_or(USED)?;
            let guardian_name = PersonName::parse(&guardian.full_name)
                .map_err(|e| AppError::Internal(e.0.into()))?;
            let docs = db::documents::current_for_program(
                &mut *tx,
                ProgramId::from_uuid(reg.program_id),
                true,
            )
            .await?;
            let mut c = Checker::default();
            check_signature(&mut c, &input.signature, &guardian_name, &docs);
            c.finish()?;

            let ip_text = ip.to_string();
            for d in &docs {
                db::registrations::insert_signature(
                    &mut tx,
                    &db::registrations::NewSignature {
                        registration_id: id,
                        document_id: d.id.uuid(),
                        document_sha256: &d.body_sha256,
                        signer_role: SignerRole::Guardian.as_db(),
                        typed_name: guardian_name.as_str(),
                        signer_email: &guardian.email,
                        ip: &ip_text,
                        user_agent: &ua,
                    },
                )
                .await?;
            }
            if !db::registrations::mark_guardian_consented(&mut tx, id).await? {
                return Err(USED);
            }
            let to = RegistrationStatus::after_forms(reg.fee_cents == 0);
            if !db::registrations::move_status(
                &mut tx,
                id,
                RegistrationStatus::AwaitingGuardian.as_db(),
                to.as_db(),
                None,
            )
            .await?
            {
                return Err(USED);
            }
            db::audit::record(
                &mut tx,
                "guardian",
                "registration.guardian_consented",
                "registration",
                reg.id,
                &["status", "signatures", "guardian.consented_at"],
                &crate::error::current_request_id(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::OK, serde_json::json!({ "status": to })))
        },
    )
    .await
}
