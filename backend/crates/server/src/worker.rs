//! Background worker (design C11): sends emails and expires waiting sign-ups.
//! Safe to run on every server at once.
use crate::mailer::{Mailer, OutgoingEmail};
use api::tokens::new_token;
use domain::ids::{ProgramId, RegistrationId};
use domain::schedule::Change;
use domain::status::RegistrationStatus;
use std::time::Duration;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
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
    /// Where finished uploads are saved (design §18).
    pub media: api::media::MediaStore,
    /// So a finished upload shows on public pages at once.
    pub cache: api::cache::Cache,
}

fn registration_id(payload: &serde_json::Value) -> Result<RegistrationId, String> {
    payload
        .get("registration_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .map(RegistrationId::from_uuid)
        .ok_or_else(|| "payload has no registration_id".to_owned())
}

fn game_id(payload: &serde_json::Value) -> Result<Uuid, String> {
    payload
        .get("game_id")
        .and_then(|v| v.as_str())
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| "payload has no game_id".to_owned())
}

/// Percent-encodes everything but letters, digits and `-._~`, for a link.
fn url_encode(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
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
                db::jobs::NOTIFY_GAME_CHANGE => self.notify_game_change(&job.payload).await,
                db::jobs::REFUND_GAME_TICKETS => self.refund_game_tickets(&job.payload).await,
                db::jobs::NOTIFY_OFFER => self.notify_offer(&job.payload).await,
                db::jobs::NOTIFY_OFFER_GUARDIAN => self.notify_offer_guardian(&job.payload).await,
                db::jobs::NOTIFY_ADDED => self.notify_added(&job.payload).await,
                db::jobs::NOTIFY_MOVE => self.notify_move(&job.payload).await,
                db::jobs::NOTIFY_ADMINS => self.notify_admins(&job.payload).await,
                db::jobs::SEND_GAME_REMINDER => self.send_game_reminder(&job.payload).await,
                db::jobs::SEND_ANNOUNCEMENT => self.send_announcement(&job.payload).await,
                db::jobs::PROCESS_UPLOAD => self.process_upload(&job.payload).await,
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
        // Day-before reminders: each game is marked in the same step its
        // email is queued, so it goes out once even with two servers.
        for game in db::reminders::claim_due(&mut tx).await? {
            db::jobs::enqueue(
                &mut tx,
                db::jobs::SEND_GAME_REMINDER,
                &serde_json::json!({ "game_id": game }),
            )
            .await?;
        }
        tx.commit().await?;
        db::reminders::forget_old(&self.pools.write).await?;
        db::uploads::tidy(&self.pools.write).await?;
        db::jobs::requeue_stale(&self.pools.write).await?;
        db::idempotency::delete_old(&self.pools.write).await?;
        db::rate_limit::delete_old(&self.pools.write).await?;
        db::accounts::delete_expired_sessions(&self.pools.write).await?;
        // Ben's rule: unfinished sign-ups are erased after 30 days.
        let erased = db::registrations::erase_unfinished(&self.pools.write, 30).await?;
        if erased > 0 {
            tracing::info!(erased, "erased unfinished sign-ups");
        }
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

    /// A game was moved, postponed or cancelled: email both teams' players,
    /// the guardians of players under 18, and everyone with tickets.
    /// A team wants a free agent: tell the player, who answers on their account page.
    async fn notify_offer(&self, payload: &serde_json::Value) -> Result<(), String> {
        let text = |k: &str| {
            payload
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .ok_or(format!("payload has no {k}"))
        };
        let (to, name, team, program) = (
            text("email")?,
            text("full_name")?,
            text("team")?,
            text("program")?,
        );
        let minor = payload
            .get("minor")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let guardian = if minor {
            " Because you're under 18, your parent or guardian will be asked to approve after you say yes."
        } else {
            ""
        };
        let body = format!(
            "Hi {name},\n\nThe {team} would like you on their team for {program}.\n\n\
             You're not on the team until you say yes.{guardian} Accept or decline on your account page:\n\
             {}/account\n\nLiberty Basketball Association",
            self.site_url
        );
        self.mailer
            .send(OutgoingEmail {
                to,
                subject: format!("{team} want you on their team"),
                body,
            })
            .await
    }

    /// The coach added an adult player to the team: let them know.
    async fn notify_added(&self, payload: &serde_json::Value) -> Result<(), String> {
        let text = |k: &str| {
            payload
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .ok_or(format!("payload has no {k}"))
        };
        let (to, name, team, program) = (
            text("email")?,
            text("full_name")?,
            text("team")?,
            text("program")?,
        );
        let body = format!(
            "Hi {name},\n\nThe coach of the {team} added you to their team for {program}.\n\n\
             See your team and games on your profile. If this is a mistake, you can ask to leave there:\n\
             {}/profile\n\nLiberty Basketball Association",
            self.site_url
        );
        self.mailer
            .send(OutgoingEmail {
                to,
                subject: format!("You're on the {team}"),
                body,
            })
            .await
    }

    /// A player under 18 said yes to a team: ask their parent or guardian to approve.
    async fn notify_offer_guardian(&self, payload: &serde_json::Value) -> Result<(), String> {
        let offer = payload
            .get("offer_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or("payload has no offer_id")?;
        // The coach added the player by hand (design §13k), rather than the player saying yes.
        let coach_added = payload
            .get("coach_added")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let to = db::offers::offer_guardians(&self.pools.write, offer)
            .await
            .map_err(|e| e.to_string())?;
        for g in to {
            let what = if coach_added {
                format!(
                    "The coach of the {} would like to add {} to the team",
                    g.team_name, g.player_name
                )
            } else {
                format!(
                    "{} has said yes to joining the {}",
                    g.player_name, g.team_name
                )
            };
            let body = format!(
                "Hi {},\n\n{what} for {}. Because they're under 18, \
                 they join only once you approve.\n\n\
                 Log in with this email address to approve or decline:\n{}/account\n\n\
                 Liberty Basketball Association",
                g.guardian_name, g.program_name, self.site_url
            );
            self.mailer
                .send(OutgoingEmail {
                    to: g.email,
                    subject: format!(
                        "Please approve: {} wants to join the {}",
                        g.player_name, g.team_name
                    ),
                    body,
                })
                .await?;
        }
        Ok(())
    }

    /// A player asked to leave or move teams, or the request was settled:
    /// tell the player, both teams' managers and (under 18) the guardian.
    async fn notify_move(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = payload
            .get("move_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or("payload has no move_id")?;
        let event = payload
            .get("event")
            .and_then(|v| v.as_str())
            .ok_or("payload has no event")?;
        let people = db::moves::people(&self.pools.write, id)
            .await
            .map_err(|e| e.to_string())?;
        for p in people {
            let what = match &p.to_team {
                Some(to) => format!("move from the {} to the {}", p.from_team, to),
                None => format!("leave the {}", p.from_team),
            };
            let (subject, line) = match event {
                "requested" => (
                    format!("{} asked to {what}", p.player_name),
                    match p.who.as_str() {
                        "player" => "We've sent your request to the team managers. You can cancel it on your profile until it's approved.".to_owned(),
                        "guardian" => format!("Because they're under 18, it needs your approval too. Log in to approve or decline:\n{}/profile", self.site_url),
                        _ => format!("Approve or decline it in the admin area, on the team's roster:\n{}/admin", self.site_url),
                    },
                ),
                "approved" => (
                    format!("Approved: {} will {what}", p.player_name),
                    "Everyone approved, and the roster has been updated. Points already scored stay with the old team.".to_owned(),
                ),
                "declined" => (
                    format!("Not approved: {}'s request to {what}", p.player_name),
                    "The request was turned down, so nothing changes.".to_owned(),
                ),
                "cancelled" => (
                    format!("Cancelled: {}'s request to {what}", p.player_name),
                    "The player took the request back, so nothing changes.".to_owned(),
                ),
                other => return Err(format!("unknown move event {other}")),
            };
            let body = format!(
                "Hi,\n\n{} asked to {what}.\n\n{line}\n\nLiberty Basketball Association",
                p.player_name
            );
            self.mailer
                .send(OutgoingEmail {
                    to: p.email,
                    subject,
                    body,
                })
                .await?;
        }
        Ok(())
    }

    /// A coach proposed a game or asked for a score fix, or the league
    /// answered: tell the named teams' coaches, and the league if asked.
    async fn notify_admins(&self, payload: &serde_json::Value) -> Result<(), String> {
        let text = |k: &str| {
            payload
                .get(k)
                .and_then(|v| v.as_str())
                .map(str::to_owned)
                .ok_or(format!("payload has no {k}"))
        };
        let (subject, body) = (text("subject")?, text("body")?);
        let teams: Vec<Uuid> = payload
            .get("teams")
            .and_then(|v| v.as_array())
            .ok_or("payload has no teams")?
            .iter()
            .filter_map(|v| v.as_str().and_then(|s| Uuid::parse_str(s).ok()))
            .collect();
        let mut to = db::coach_requests::manager_emails(&self.pools.write, &teams)
            .await
            .map_err(|e| e.to_string())?;
        if payload.get("league").and_then(|v| v.as_bool()) == Some(true) {
            to.push(self.league_email.clone());
        }
        to.sort();
        to.dedup();
        for email in to {
            self.mailer
                .send(OutgoingEmail {
                    to: email,
                    subject: subject.clone(),
                    body: format!(
                        "Hi,\n\n{body}\n\n{}/admin\n\nLiberty Basketball Association",
                        self.site_url
                    ),
                })
                .await?;
        }
        Ok(())
    }

    /// The day-before reminder: game, time, gym and map, the player's answer,
    /// one-tap In / Out links and a link to stop these emails.
    async fn send_game_reminder(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = game_id(payload)?;
        let pool = &self.pools.write;
        let e = |e: sqlx::Error| e.to_string();
        let Some(g) = db::game_day::game(pool, id).await.map_err(e)? else {
            return Ok(());
        };
        if g.status != "scheduled" || g.starts_at <= OffsetDateTime::now_utc() {
            return Ok(());
        }
        let when = db::schedule::local_label(pool, g.starts_at)
            .await
            .map_err(e)?;
        let matchup = format!(
            "{} vs {}",
            g.home_team,
            g.away_team.as_deref().unwrap_or("TBA")
        );
        let map = format!(
            "https://www.google.com/maps/search/?api=1&query={}",
            url_encode(&g.venue)
        );
        for r in db::reminders::recipients(pool, id).await.map_err(e)? {
            // Fresh links for each email; only fingerprints are saved.
            let (answer, answer_hash) = new_token();
            let (stop, stop_hash) = new_token();
            let mut tx = pool.begin().await.map_err(e)?;
            db::reminders::add_answer_token(&mut tx, &answer_hash, id, r.person_id, g.starts_at)
                .await
                .map_err(e)?;
            db::reminders::add_unsubscribe_token(
                &mut tx,
                &stop_hash,
                r.person_id,
                db::reminders::REMINDERS,
            )
            .await
            .map_err(e)?;
            tx.commit().await.map_err(e)?;
            let first = r.full_name.split_whitespace().next().unwrap_or("there");
            let said = match (r.status.as_deref(), r.note.as_deref()) {
                (Some("in"), Some(n)) => format!("Right now you're in (\"{n}\")."),
                (Some("in"), None) => "Right now you're in.".to_owned(),
                (Some("out"), Some(n)) => format!("Right now you're out (\"{n}\")."),
                (Some("out"), None) => "Right now you're out.".to_owned(),
                _ => "You haven't said yet whether you're coming.".to_owned(),
            };
            let (hello, who) = if r.guardian {
                ("Hi,".to_owned(), format!("{first} has a game coming up."))
            } else {
                (
                    format!("Hi {first},"),
                    "You have a game coming up.".to_owned(),
                )
            };
            let said = if r.guardian {
                said.replace("you're", &format!("{first} is"))
                    .replace("You haven't said", &format!("{first} hasn't said"))
            } else {
                said
            };
            let site = &self.site_url;
            let body = format!(
                "{hello}\n\n{who}\n\n{matchup}\n{when}\n{}\nMap: {map}\n\n{said}\n\nI'm in: {site}/answer#{answer}&in\nI'm out: {site}/answer#{answer}&out\n\nGame page: {site}/game?id={id}\nPut every game in your phone's calendar from your profile: {site}/profile\n\nStop game reminders: {site}/unsubscribe#{stop}\n\nLiberty Basketball Association",
                g.venue
            );
            self.mailer
                .send(OutgoingEmail {
                    to: r.email.clone(),
                    subject: format!("Game reminder: {matchup}, {when}"),
                    body,
                })
                .await?;
        }
        Ok(())
    }

    /// An emailed announcement, to the team's players (everyone's, for league
    /// posts) with news emails on, with a link to stop these emails.
    async fn send_announcement(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = payload
            .get("announcement_id")
            .and_then(|v| v.as_str())
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or("payload has no announcement_id")?;
        let pool = &self.pools.write;
        let e = |e: sqlx::Error| e.to_string();
        // Taken down before it went out: send nothing.
        let Some(post) = db::announcements::get(pool, id).await.map_err(e)? else {
            return Ok(());
        };
        let from = post
            .team_name
            .clone()
            .unwrap_or_else(|| "The LBA".to_owned());
        let page = match &post.team_slug {
            Some(slug) => format!("{}/team?slug={slug}", self.site_url),
            None => format!("{}/", self.site_url),
        };
        for r in db::announcements::readers(pool, post.team_id)
            .await
            .map_err(e)?
        {
            let (stop, stop_hash) = new_token();
            let mut tx = pool.begin().await.map_err(e)?;
            db::reminders::add_unsubscribe_token(
                &mut tx,
                &stop_hash,
                r.person_id,
                db::reminders::ANNOUNCEMENTS,
            )
            .await
            .map_err(e)?;
            tx.commit().await.map_err(e)?;
            let first = r.full_name.split_whitespace().next().unwrap_or("there");
            let hello = if r.guardian {
                format!("Hi,\n\nNews for {first}'s team:")
            } else {
                format!("Hi {first},")
            };
            self.mailer
                .send(OutgoingEmail {
                    to: r.email.clone(),
                    subject: format!("{from}: {}", post.title),
                    body: format!(
                        "{hello}\n\n{}\n\n{}\n\n{page}\n\nStop league and team news: {}/unsubscribe#{stop}\n\nLiberty Basketball Association",
                        post.title, post.body, self.site_url
                    ),
                })
                .await?;
        }
        Ok(())
    }

    async fn notify_game_change(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = game_id(payload)?;
        let change = payload
            .get("change")
            .and_then(|v| v.as_str())
            .and_then(Change::parse)
            .ok_or("payload has no change")?;
        let pool = &self.pools.write;
        let e = |e: sqlx::Error| e.to_string();
        let Some(g) = db::game_day::game(pool, id).await.map_err(e)? else {
            return Ok(());
        };
        let was_at = payload
            .get("was_starts_at")
            .and_then(|v| v.as_str())
            .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
            .unwrap_or(g.starts_at);
        let was_venue = payload
            .get("was_venue")
            .and_then(|v| v.as_str())
            .unwrap_or(&g.venue)
            .to_owned();
        let was = db::schedule::local_label(pool, was_at).await.map_err(e)?;
        let now = db::schedule::local_label(pool, g.starts_at)
            .await
            .map_err(e)?;
        let matchup = format!(
            "{} vs {}",
            g.home_team,
            g.away_team.as_deref().unwrap_or("TBA")
        );
        let (subject, what) = match change {
            Change::Moved => (
                format!("Game moved: {matchup}"),
                format!(
                    "The {matchup} game on {was} at {was_venue} has moved.\n\nNew time: {now}\nPlace: {}",
                    g.venue
                ),
            ),
            Change::Postponed => (
                format!("Game postponed: {matchup}"),
                format!(
                    "The {matchup} game on {was} at {was_venue} has been postponed. We'll email you when it has a new date."
                ),
            ),
            Change::Cancelled => (
                format!("Game cancelled: {matchup}"),
                format!("The {matchup} game on {was} at {was_venue} has been cancelled."),
            ),
        };
        let tickets = match change {
            Change::Cancelled => {
                "Your tickets for this game are being refunded to the card you paid with. It can take 5 to 10 days to show up."
            }
            _ => "Your tickets are still good. Bring them to the new date.",
        };
        let team = db::schedule::team_emails(pool, id).await.map_err(e)?;
        let buyers = db::schedule::ticket_buyer_emails(pool, id)
            .await
            .map_err(e)?;
        let mut everyone: Vec<&String> = team.iter().chain(buyers.iter()).collect();
        everyone.sort();
        everyone.dedup();
        for to in everyone {
            let mut body = what.clone();
            if buyers.contains(to) {
                body.push_str("\n\n");
                body.push_str(tickets);
            }
            body.push_str(&format!(
                "\n\nGame page: {}/game?id={id}\n\nLiberty Basketball Association",
                self.site_url
            ));
            self.mailer
                .send(OutgoingEmail {
                    to: to.clone(),
                    subject: subject.clone(),
                    body,
                })
                .await?;
        }
        Ok(())
    }

    /// A cancelled game: refund each order's tickets for it through Stripe.
    /// The amount is saved before Stripe is asked, so a retry asks for the very
    /// same refund and Stripe refunds it once. The ledger is written when
    /// Stripe confirms the refund (Stripe is the source of truth).
    async fn refund_game_tickets(&self, payload: &serde_json::Value) -> Result<(), String> {
        let id = game_id(payload)?;
        let pool = &self.pools.write;
        let e = |e: sqlx::Error| e.to_string();
        let owed = db::schedule::ticket_refunds(pool, id).await.map_err(e)?;
        let fixed = db::schedule::fixed_refunds(pool, id).await.map_err(e)?;
        for o in owed {
            let amount = match fixed.iter().find(|(order, _)| *order == o.order_id) {
                Some((_, cents)) => *cents,
                None => {
                    let room = o.paid_cents.saturating_sub(o.refunded_cents);
                    let cents = o.ticket_cents.min(room);
                    if cents < 1 {
                        continue;
                    }
                    let mut conn = pool.acquire().await.map_err(e)?;
                    db::schedule::fix_refund(&mut conn, id, o.order_id, cents)
                        .await
                        .map_err(e)?
                }
            };
            let key = format!("game-refund:{id}:{}", o.order_id);
            if self.payments.is_fake() {
                // No Stripe account yet: the stand-in confirms at once.
                let mut conn = pool.acquire().await.map_err(e)?;
                db::orders::add_ledger(&mut conn, o.order_id, "refund", amount, &key)
                    .await
                    .map_err(e)?;
                continue;
            }
            let Some(intent) = o.payment_intent.as_deref() else {
                return Err(format!("order {} has no Stripe payment", o.order_id));
            };
            self.payments
                .refund_cents(intent, Some(amount), &key)
                .await
                .map_err(|e| e.0)?;
        }
        Ok(())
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
