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

#[derive(Clone)]
pub struct Worker {
    pub pools: db::Pools,
    pub mailer: Mailer,
    pub site_url: String,
    pub league_email: String,
}

fn registration_id(payload: &serde_json::Value) -> Result<RegistrationId, String> {
    payload
        .get("registration_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(RegistrationId::from_uuid)
        .ok_or_else(|| "payload has no registration_id".to_owned())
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
        tx.commit().await?;
        db::jobs::requeue_stale(&self.pools.write).await?;
        db::idempotency::delete_old(&self.pools.write).await?;
        db::rate_limit::delete_old(&self.pools.write).await?;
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
