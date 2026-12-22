//! Background worker (design C11): sends emails and expires waiting sign-ups.
//! Safe to run on every server at once.
use crate::mailer::{Mailer, OutgoingEmail};
use api::tokens::new_token;
use domain::ids::{ProgramId, RegistrationId};
use domain::status::RegistrationStatus;
use std::time::Duration;
use uuid::Uuid;

const CONFIRM_LINK_SECS: i32 = 24 * 3600;
const GUARDIAN_LINK_SECS: i32 = 7 * 24 * 3600;
const VERIFY_ACCOUNT_SECS: i32 = 24 * 3600;
const RESET_PASSWORD_SECS: i32 = 3600;

#[derive(Clone)]
pub struct Worker {
    pub pools: db::Pools,
    pub mailer: Mailer,
    pub site_url: String,
    pub league_email: String,
    /// For refunds the server has to make itself (design P4).
    pub payments: api::payments::Payments,
}

fn registration_id(payload: &serde_json::Value) -> Result<RegistrationId, String> {
    payload
        .get("registration_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(RegistrationId::from_uuid)
        .ok_or_else(|| "payload has no registration_id".to_owned())
}

fn order_id(payload: &serde_json::Value) -> Result<Uuid, String> {
    payload
        .get("order_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| "payload has no order_id".to_owned())
}

/// Whole cents as dollars, for emails: 12345 -> "$123.45".
fn dollars(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let c = cents.unsigned_abs();
    format!("{sign}${}.{:02}", c / 100, c % 100)
}

impl Worker {
    /// Claims and runs up to 10 ready jobs. Returns how many ran.
    pub async fn run_once(&self) -> Result<usize, sqlx::Error> {
        let jobs = db::jobs::claim(&self.pools.write, 10).await?;
        let n = jobs.len();
        for job in jobs {
            let result = match job.kind.as_str() {
                db::jobs::SEND_CONFIRM_LINK => self.send_confirm_link(&job.payload).await,
                db::jobs::SEND_GUARDIAN_LINK => self.send_guardian_link(&job.payload).await,
                db::jobs::NOTIFY_CONTACT => self.notify_contact(&job.payload).await,
                db::jobs::SEND_ACCOUNT_LINK => self.send_account_link(&job.payload).await,
                db::jobs::SEND_RECEIPT => self.send_receipt(&job.payload).await,
                db::jobs::NOTIFY_LEAGUE => self.notify_league(&job.payload).await,
                db::jobs::REFUND_ORDER => self.refund_order(&job.payload).await,
                other => Err(format!("unknown job kind {other}")),
            };
            match result {
                Ok(()) => db::jobs::complete(&self.pools.write, job.id).await?,
                Err(e) => {
                    tracing::warn!(job = %job.id, kind = %job.kind, error = %e, "job failed");
                    let backoff = 30_i32.saturating_mul(job.attempts.max(1));
                    db::jobs::fail(&self.pools.write, job.id, &e, backoff).await?;
                }
            }
        }
        Ok(n)
    }

    /// Housekeeping: expire waiting sign-ups (returning their spots exactly
    /// once), requeue stuck jobs, and forget old keys and counters.
    pub async fn sweep(&self) -> Result<(), sqlx::Error> {
        let mut tx = self.pools.write.begin().await?;
        let expired = db::registrations::expire_due(&mut tx, 100).await?;
        for r in &expired {
            if r.took_spot {
                db::programs::return_spot(&mut tx, ProgramId::from_uuid(r.program_id)).await?;
            }
            db::audit::record(
                &mut tx,
                "system",
                "registration.expired",
                "registration",
                r.id,
                &["status"],
                "worker",
            )
            .await?;
        }
        // Unpaid orders whose holds ran out: stock goes back exactly once (C8).
        let due = db::orders::due_to_expire(&mut tx, 100).await?;
        for id in due {
            if db::orders::expire(&mut tx, id).await? {
                db::audit::record(
                    &mut tx,
                    "system",
                    "order.expired",
                    "order",
                    id,
                    &["status"],
                    "worker",
                )
                .await?;
            }
        }
        tx.commit().await?;
        db::jobs::requeue_stale(&self.pools.write).await?;
        db::idempotency::delete_old(&self.pools.write).await?;
        db::rate_limit::delete_old(&self.pools.write).await?;
        db::accounts::delete_expired_sessions(&self.pools.write).await?;
        Ok(())
    }

    async fn send_confirm_link(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = registration_id(payload)?;
        let mut tx = self.pools.write.begin().await.map_err(|e| e.to_string())?;
        let Some(reg) = db::registrations::lock(&mut tx, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        if reg.status != RegistrationStatus::Unconfirmed.as_db() {
            return Ok(()); // already confirmed or expired: nothing to send
        }
        let (token, hash) = new_token();
        db::links::create(
            &mut tx,
            db::links::CONFIRM_REGISTRATION,
            id,
            &hash,
            CONFIRM_LINK_SECS,
        )
        .await
        .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        // Sent after the commit, never inside the transaction (design C6).
        self.mailer
            .send(OutgoingEmail {
                to: reg.email.clone(),
                subject: format!("Confirm your sign-up for {}", reg.program_name),
                body: format!(
                    "Hi {},\n\nPlease confirm your email to finish signing up for {}:\n\n{}/confirm#{}\n\nThis link works once and expires in 24 hours. If you didn't sign up, you can ignore this email.\n\nLiberty Basketball Association",
                    reg.full_name, reg.program_name, self.site_url, token
                ),
            })
            .await
    }

    async fn send_guardian_link(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = registration_id(payload)?;
        let mut tx = self.pools.write.begin().await.map_err(|e| e.to_string())?;
        let Some(reg) = db::registrations::lock(&mut tx, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        if reg.status != RegistrationStatus::AwaitingGuardian.as_db() {
            return Ok(());
        }
        let Some(guardian) = db::registrations::guardian(&mut tx, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Err("guardian missing".into());
        };
        let (token, hash) = new_token();
        db::links::create(
            &mut tx,
            db::links::GUARDIAN_CONSENT,
            id,
            &hash,
            GUARDIAN_LINK_SECS,
        )
        .await
        .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        self.mailer
            .send(OutgoingEmail {
                to: guardian.email.clone(),
                subject: format!("Your consent is needed for {}", reg.full_name),
                body: format!(
                    "Hi {},\n\n{} has signed up for {} and listed you as their parent or guardian. Players under 18 need your consent and signature:\n\n{}/guardian#{}\n\nThis link works once and expires in 7 days.\n\nLiberty Basketball Association",
                    guardian.full_name, reg.full_name, reg.program_name, self.site_url, token
                ),
            })
            .await
    }

    /// Account emails: confirm email, reset password, or "you already have an
    /// account" (sent instead of a second confirm, so sign-up never reveals
    /// whether an email is registered).
    async fn send_account_link(&self, payload: &serde_json::Value) -> Result<(), String> {
        let account = payload
            .get("account_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .map(domain::ids::AccountId::from_uuid)
            .ok_or("payload has no account_id")?;
        let purpose = payload
            .get("purpose")
            .and_then(|v| v.as_str())
            .ok_or("payload has no purpose")?;
        let (link_purpose, secs, path) = match purpose {
            "verify_account" => (
                db::accounts::VERIFY_ACCOUNT,
                VERIFY_ACCOUNT_SECS,
                "account/verify",
            ),
            "reset_password" | "already_registered" => (
                db::accounts::RESET_PASSWORD,
                RESET_PASSWORD_SECS,
                "account/reset",
            ),
            other => return Err(format!("unknown account email {other}")),
        };
        let mut tx = self.pools.write.begin().await.map_err(|e| e.to_string())?;
        let Some(email) = db::accounts::email_of(&mut *tx, account)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        // Only the newest link of each kind works.
        db::accounts::retire_links(&mut tx, account, link_purpose)
            .await
            .map_err(|e| e.to_string())?;
        let (token, hash) = new_token();
        db::accounts::create_link(&mut tx, link_purpose, account, &hash, secs)
            .await
            .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        let link = format!("{}/{path}#{token}", self.site_url);
        let (subject, body) = match purpose {
            "verify_account" => (
                "Confirm your LBA account".to_owned(),
                format!(
                    "Hi,\n\nPlease confirm your email to finish creating your LBA account:\n\n{link}\n\nThis link works once and expires in 24 hours. If you didn't create an account, you can ignore this email.\n\nLiberty Basketball Association"
                ),
            ),
            "already_registered" => (
                "You already have an LBA account".to_owned(),
                format!(
                    "Hi,\n\nSomeone tried to create an LBA account with this email, but you already have one. If it was you and you've forgotten your password, you can set a new one here:\n\n{link}\n\nThis link works once and expires in 1 hour. If it wasn't you, you can ignore this email; your account is unchanged.\n\nLiberty Basketball Association"
                ),
            ),
            _ => (
                "Reset your LBA password".to_owned(),
                format!(
                    "Hi,\n\nUse this link to set a new password:\n\n{link}\n\nThis link works once and expires in 1 hour. Setting a new password logs you out everywhere. If you didn't ask for this, you can ignore this email.\n\nLiberty Basketball Association"
                ),
            ),
        };
        self.mailer
            .send(OutgoingEmail {
                to: email,
                subject,
                body,
            })
            .await
    }

    async fn notify_contact(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = payload
            .get("contact_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or("payload has no contact_id")?;
        let Some(m) = db::contact::get(&self.pools.write, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        self.mailer
            .send(OutgoingEmail {
                to: self.league_email.clone(),
                subject: format!("Website message: {}", m.subject),
                body: format!("From: {} <{}>\n\n{}", m.full_name, m.email, m.body),
            })
            .await
    }

    async fn send_receipt(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = order_id(payload)?;
        let pool = &self.pools.write;
        let Some(to) = db::orders::owner_email(pool, id)
            .await
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        let lines = db::orders::lines(pool, id)
            .await
            .map_err(|e| e.to_string())?;
        let mut body = String::from(
            "Thank you! Your payment to the Liberty Basketball Association went through.\n\n",
        );
        let mut total: i64 = 0;
        for l in &lines {
            total = total.saturating_add(l.line_cents);
            body.push_str(&format!(
                "{} x {}  {}\n",
                l.qty,
                l.name,
                dollars(l.line_cents)
            ));
        }
        body.push_str(&format!(
            "\nTotal paid: {}\nOrder number: {id}\n\nYou can see your orders any time at {}/account\n\nLiberty Basketball Association",
            dollars(total),
            self.site_url
        ));
        self.mailer
            .send(OutgoingEmail {
                to,
                subject: "Your LBA receipt".into(),
                body,
            })
            .await
    }

    async fn notify_league(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = order_id(payload)?;
        let reason = payload.get("reason").and_then(|v| v.as_str()).unwrap_or("");
        let (subject, text) = match reason {
            "big_donation" => (
                "A donation of $1,000 or more came in",
                "A large donation was just paid. Nothing is needed; this is a heads-up.",
            ),
            _ => (
                "An order needs a look",
                "A payment didn't line up with its order (see the reason in Admin > Orders). Any refund that was needed has been started automatically.",
            ),
        };
        self.mailer
            .send(OutgoingEmail {
                to: self.league_email.clone(),
                subject: subject.into(),
                body: format!("{text}\n\nOrder number: {id}\n{}/admin", self.site_url),
            })
            .await
    }

    async fn refund_order(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = order_id(payload)?;
        let intent = payload
            .get("payment_intent")
            .and_then(|v| v.as_str())
            .ok_or("payload has no payment_intent")?;
        // The same key every time, so Stripe refunds at most once.
        self.payments
            .refund(intent, &format!("refund:{id}"))
            .await
            .map_err(|e| e.0)
    }

    /// Runs until `stop` turns true: jobs every second, housekeeping every minute.
    pub async fn run(self, mut stop: tokio::sync::watch::Receiver<bool>) {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut sweep = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = stop.changed() => break,
                _ = tick.tick() => {
                    if let Err(e) = self.run_once().await {
                        tracing::warn!(error = %e, "worker could not run jobs");
                    }
                }
                _ = sweep.tick() => {
                    if let Err(e) = self.sweep().await {
                        tracing::warn!(error = %e, "worker housekeeping failed");
                    }
                }
            }
        }
    }
}
