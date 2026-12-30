//! Sign-ups (design §6, §6a, §6b).
use super::shared::{Checker, limit_hourly, owner_for_ip, request_hash};
use crate::extract::{ClientIp, IdempotencyKey, UserAgent, parse_json};
use crate::tokens::token_hash;
use crate::{AppError, AppState, idempotent};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use domain::age::AgeGroup;
use domain::ids::{ProgramId, RegistrationId};
use domain::kinds::{GuardianRelationship, SignerRole};
use domain::status::RegistrationStatus;
use domain::{BirthDate, Email, PersonName, PhoneUs};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use time::OffsetDateTime;
use uuid::Uuid;

/// How long a guardian has to give consent: 7 days. (The email link's 24 hours is set in the insert.)
const GUARDIAN_WINDOW_SECS: i32 = 7 * 24 * 3600;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerIn {
    full_name: String,
    email: String,
    phone: String,
    date_of_birth: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ContactIn {
    full_name: String,
    phone: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GuardianIn {
    full_name: String,
    email: String,
    phone: String,
    relationship: GuardianRelationship,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SignatureIn {
    pub typed_name: String,
    pub consent_to_esign: bool,
    pub document_ids: Vec<Uuid>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RegistrationIn {
    program_id: Uuid,
    player: PlayerIn,
    emergency_contact: ContactIn,
    guardian: Option<GuardianIn>,
    signature: Option<SignatureIn>,
    /// One-time value: left out of the idempotency fingerprint.
    #[serde(skip_serializing)]
    turnstile_token: String,
}

/// Checks a signature against the forms that must be signed (design F2, F3).
pub(crate) fn check_signature(
    c: &mut Checker,
    sig: &SignatureIn,
    signer: &PersonName,
    required: &[db::documents::CurrentDocument],
) -> bool {
    let mut ok = true;
    if !sig.consent_to_esign {
        c.fail(
            "signature.consent_to_esign",
            "Please agree to sign electronically.",
        );
        ok = false;
    }
    match PersonName::parse(&sig.typed_name) {
        Ok(typed) if signer.matches_signature(&typed) => {}
        _ => {
            c.fail(
                "signature.typed_name",
                "Please type the full name exactly as entered above.",
            );
            ok = false;
        }
    }
    let sent: BTreeSet<Uuid> = sig.document_ids.iter().copied().collect();
    let needed: BTreeSet<Uuid> = required.iter().map(|d| d.id.uuid()).collect();
    if sent.len() != sig.document_ids.len() || sent != needed {
        c.fail(
            "signature.document_ids",
            "Please read and sign the latest version of every form.",
        );
        ok = false;
    }
    ok
}

/// `POST /api/v1/registrations`
pub async fn create(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    let input: RegistrationIn = parse_json(&body)?;

    // Checked types first: pure, cheap, no side effects (design I3, I4).
    let today = OffsetDateTime::now_utc().date();
    let mut c = Checker::default();
    let name = c.check(
        "player.full_name",
        PersonName::parse(&input.player.full_name),
    );
    let email = c.check("player.email", Email::parse(&input.player.email));
    let phone = c.check("player.phone", PhoneUs::parse(&input.player.phone));
    let dob = c.check(
        "player.date_of_birth",
        BirthDate::parse(&input.player.date_of_birth, today),
    );
    let em_name = c.check(
        "emergency_contact.full_name",
        PersonName::parse(&input.emergency_contact.full_name),
    );
    let em_phone = c.check(
        "emergency_contact.phone",
        PhoneUs::parse(&input.emergency_contact.phone),
    );
    let guardian = input.guardian.as_ref().map(|g| {
        (
            c.check("guardian.full_name", PersonName::parse(&g.full_name)),
            c.check("guardian.email", Email::parse(&g.email)),
            c.check("guardian.phone", PhoneUs::parse(&g.phone)),
            g.relationship,
        )
    });
    if let (Some(e), Some((_, Some(ge), _, _))) = (&email, &guardian)
        && e == ge
    {
        c.fail(
            "guardian.email",
            "The parent or guardian needs their own email address.",
        );
    }
    if input
        .signature
        .as_ref()
        .is_some_and(|s| s.document_ids.len() > 20)
    {
        c.fail("signature.document_ids", "Too many forms.");
    }
    c.finish()?;
    let (Some(name), Some(email), Some(phone), Some(dob), Some(em_name), Some(em_phone)) =
        (name, email, phone, dob, em_name, em_phone)
    else {
        return Err(AppError::Internal("checked values missing".into()));
    };

    let owner = owner_for_ip(ip);
    let hash = request_hash(&input)?;
    let route = "registrations.create";
    idempotent::run(&state, &owner, route, key, &hash, || async {
        // Bot check after the idempotency key (design C10), then shared rate limits (§10).
        state.turnstile.verify(&input.turnstile_token, ip).await?;
        let l = &state.config.limits;
        limit_hourly(
            &state,
            "signup-email",
            "email",
            email.as_str(),
            l.signup_per_email_per_hour,
        )
        .await?;
        limit_hourly(
            &state,
            "signup-ip",
            "ip",
            &ip.to_string(),
            l.signup_per_ip_per_hour,
        )
        .await?;

        let mut tx = state.pools.write.begin().await?;
        let program =
            db::programs::open_for_signup(&mut tx, ProgramId::from_uuid(input.program_id))
                .await?
                .ok_or(AppError::Conflict("Sign-ups for this program are closed."))?;

        // The league's age rule, on the program's start date.
        let group = dob.group_on(program.starts_on);
        let mut c = Checker::default();
        let mut guardian_ok = None;
        match group {
            AgeGroup::TooYoung => c.fail(
                "player.date_of_birth",
                "Players under 13 sign up through the league. Please use the contact form.",
            ),
            AgeGroup::Adult => {
                if input.guardian.is_some() {
                    c.fail("guardian", "Players 18 or older sign up on their own.");
                }
                match &input.signature {
                    None => c.fail("signature", "Please sign the forms."),
                    Some(sig) => {
                        let docs =
                            db::documents::current_for_program(&mut *tx, program.id, false).await?;
                        check_signature(&mut c, sig, &name, &docs);
                    }
                }
            }
            AgeGroup::Minor => {
                if input.signature.is_some() {
                    c.fail(
                        "signature",
                        "For players under 18, a parent or guardian signs the forms.",
                    );
                }
                match &guardian {
                    Some((Some(gn), Some(ge), Some(gp), rel)) => {
                        guardian_ok = Some((gn, ge, gp, *rel))
                    }
                    _ => c.fail(
                        "guardian",
                        "Players under 18 need a parent or guardian's details.",
                    ),
                }
            }
        }
        c.finish()?;

        let id = RegistrationId::new();
        let inserted = db::registrations::insert(
            &mut tx,
            &db::registrations::NewRegistration {
                id,
                program_id: program.id,
                email: email.as_str(),
                full_name: name.as_str(),
                phone: phone.as_str(),
                date_of_birth: dob.date(),
                is_minor: group == AgeGroup::Minor,
                emergency_name: em_name.as_str(),
                emergency_phone: em_phone.as_str(),
                fee_cents: program.fee_cents,
            },
        )
        .await?;

        if inserted {
            // Only a new registration takes a spot (design C7d).
            match db::programs::take_spot(&mut tx, program.id).await? {
                db::programs::Spot::Full => {
                    tx.rollback().await?;
                    return Err(AppError::Conflict("Sorry, this program is full."));
                }
                db::programs::Spot::Taken { counted: true } => {
                    db::registrations::mark_took_spot(&mut tx, id).await?;
                }
                db::programs::Spot::Taken { counted: false } => {}
            }
            let ip_text = ip.to_string();
            if let (AgeGroup::Adult, Some(sig)) = (group, &input.signature) {
                let docs = db::documents::current_for_program(&mut *tx, program.id, false).await?;
                for d in docs
                    .iter()
                    .filter(|d| sig.document_ids.contains(&d.id.uuid()))
                {
                    db::registrations::insert_signature(
                        &mut tx,
                        &db::registrations::NewSignature {
                            registration_id: id,
                            document_id: d.id.uuid(),
                            document_sha256: &d.body_sha256,
                            signer_role: SignerRole::SelfSigned.as_db(),
                            typed_name: name.as_str(),
                            signer_email: email.as_str(),
                            ip: &ip_text,
                            user_agent: &ua,
                        },
                    )
                    .await?;
                }
            }
            if let Some((gn, ge, gp, rel)) = guardian_ok {
                db::registrations::insert_guardian(
                    &mut tx,
                    id,
                    gn.as_str(),
                    ge.as_str(),
                    gp.as_str(),
                    rel.as_db(),
                )
                .await?;
            }
            db::jobs::enqueue(
                &mut tx,
                db::jobs::SEND_CONFIRM_LINK,
                &serde_json::json!({ "registration_id": id.uuid() }),
            )
            .await?;
            db::audit::record(
                &mut tx,
                "public",
                "registration.created",
                "registration",
                id.uuid(),
                &[
                    "program_id",
                    "email",
                    "full_name",
                    "phone",
                    "date_of_birth",
                    "emergency_contact",
                    "guardian",
                    "signatures",
                ],
                &crate::error::current_request_id(),
            )
            .await?;
            tx.commit().await?;
            tracing::info!(registration = %id, email = %email.masked(), "registration saved");
        } else {
            tx.rollback().await?;
        }
        // The same reply either way, so nobody can find out who's registered (design §6 step 5).
        Ok((
            StatusCode::ACCEPTED,
            serde_json::json!({ "message": "Check your email to finish signing up." }),
        ))
    })
    .await
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TokenIn {
    pub token: String,
}

/// `POST /api/v1/registrations/confirm`: the player clicked the email link.
pub async fn confirm(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    IdempotencyKey(key): IdempotencyKey,
    body: Bytes,
) -> Result<Response, AppError> {
    const USED: AppError = AppError::NotFound("This link has expired or was already used.");
    let input: TokenIn = parse_json(&body)?;
    let hash = token_hash(&input.token).ok_or(USED)?;
    let owner = owner_for_ip(ip);
    let req_hash = request_hash(&input)?;
    idempotent::run(
        &state,
        &owner,
        "registrations.confirm",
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
            let id = db::links::consume(&mut tx, db::links::CONFIRM_REGISTRATION, &hash)
                .await?
                .ok_or(USED)?;
            let reg = db::registrations::lock(&mut tx, id).await?.ok_or(USED)?;
            let from = RegistrationStatus::from_db(&reg.status)
                .map_err(|e| AppError::Internal(e.0.into()))?;
            if from != RegistrationStatus::Unconfirmed {
                return Err(USED);
            }
            // Clicking our link proves the email is theirs, so the person record
            // may now be created or refreshed from what they typed.
            if db::registrations::confirm_person(&mut tx, &reg)
                .await?
                .is_none()
            {
                return Err(AppError::Conflict(
                    "There is already a player with this email and a different birth date. Please contact the league.",
                ));
            }
            let (to, expires) = if reg.is_minor {
                (
                    RegistrationStatus::AwaitingGuardian,
                    Some(GUARDIAN_WINDOW_SECS),
                )
            } else {
                (RegistrationStatus::after_forms(reg.fee_cents == 0), None)
            };
            if !db::registrations::move_status(&mut tx, id, from.as_db(), to.as_db(), expires)
                .await?
            {
                return Err(USED);
            }
            if reg.is_minor {
                db::jobs::enqueue(
                    &mut tx,
                    db::jobs::SEND_GUARDIAN_LINK,
                    &serde_json::json!({ "registration_id": reg.id }),
                )
                .await?;
            }
            db::audit::record(
                &mut tx,
                "public",
                "registration.email_confirmed",
                "registration",
                reg.id,
                &["status"],
                &crate::error::current_request_id(),
            )
            .await?;
            tx.commit().await?;
            Ok((StatusCode::OK, serde_json::json!({ "status": to })))
        },
    )
    .await
}
