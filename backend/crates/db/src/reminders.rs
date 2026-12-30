//! Day-before game reminders, one-tap In / Out links and email settings
//! (design §13r).
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

pub const REMINDERS: &str = "reminders";
pub const ANNOUNCEMENTS: &str = "announcements";

/// Marks every game starting in the next 24 hours as reminded and returns
/// the ones that weren't already. Run in the transaction that queues the
/// emails, so each game is reminded once even with two servers.
pub async fn claim_due(conn: &mut PgConnection) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "INSERT INTO game_reminders (game_id)
         SELECT id FROM games
         WHERE status = 'scheduled' AND starts_at > now() AND starts_at <= now() + interval '24 hours'
         ORDER BY starts_at
         LIMIT 200
         ON CONFLICT (game_id) DO NOTHING
         RETURNING game_id"
    )
    .fetch_all(conn)
    .await
}

/// Someone to remind about a game: the player, or a parent of an under-18.
#[derive(Debug, Clone)]
pub struct Recipient {
    pub person_id: Uuid,
    pub full_name: String,
    pub email: String,
    pub guardian: bool,
    pub status: Option<String>,
    pub note: Option<String>,
}

/// Everyone rostered for the game who hasn't turned reminders off, plus the
/// consenting parent of each under-18. Walk-ons have no email.
pub async fn recipients(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<Recipient>, sqlx::Error> {
    sqlx::query_as!(
        Recipient,
        r#"SELECT person_id AS "person_id!", full_name AS "full_name!", email AS "email!",
                  guardian AS "guardian!", status, note
           FROM (
             SELECT p.id AS person_id, p.full_name, p.email, false AS guardian,
                    a.status::text AS status, a.note
             FROM games g
             JOIN roster_entries r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             JOIN people p ON p.id = r.person_id
             LEFT JOIN email_prefs e ON e.person_id = p.id
             LEFT JOIN player_availability a ON a.game_id = g.id AND a.person_id = p.id
             WHERE g.id = $1 AND p.email IS NOT NULL AND coalesce(e.reminders, true)
             UNION ALL
             SELECT p.id, p.full_name, rg.email, true, a.status::text, a.note
             FROM games g
             JOIN roster_entries r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             JOIN people p ON p.id = r.person_id
             JOIN registrations reg ON reg.person_id = r.person_id AND reg.program_id = g.program_id
             JOIN registration_guardians rg ON rg.registration_id = reg.id
             LEFT JOIN email_prefs e ON e.person_id = p.id
             LEFT JOIN player_availability a ON a.game_id = g.id AND a.person_id = p.id
             WHERE g.id = $1 AND reg.is_minor AND reg.status <> 'cancelled' AND coalesce(e.reminders, true)
           ) x
           ORDER BY email
           LIMIT 1000"#,
        game
    )
    .fetch_all(exec)
    .await
}

pub async fn add_answer_token(
    conn: &mut PgConnection,
    hash: &[u8],
    game: Uuid,
    person: Uuid,
    expires_at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO answer_tokens (token_hash, game_id, person_id, expires_at) VALUES ($1, $2, $3, $4)",
        hash,
        game,
        person,
        expires_at
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn add_unsubscribe_token(
    conn: &mut PgConnection,
    hash: &[u8],
    person: Uuid,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO unsubscribe_tokens (token_hash, person_id, kind) VALUES ($1, $2, $3)",
        hash,
        person,
        kind
    )
    .execute(conn)
    .await?;
    Ok(())
}

/// What an In / Out link is for, while it still works (until tip-off).
#[derive(Debug, Clone)]
pub struct AnswerLink {
    pub game_id: Uuid,
    pub person_id: Uuid,
    pub full_name: String,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub home_team: String,
    pub away_team: Option<String>,
    pub status: Option<String>,
    pub note: Option<String>,
}

pub async fn answer_link(
    exec: impl PgExecutor<'_>,
    hash: &[u8],
) -> Result<Option<AnswerLink>, sqlx::Error> {
    sqlx::query_as!(
        AnswerLink,
        r#"SELECT t.game_id, t.person_id, p.full_name, g.starts_at, g.venue,
                  h.name AS home_team, a.name AS "away_team?",
                  av.status::text AS "status?", av.note AS "note?"
           FROM answer_tokens t
           JOIN people p ON p.id = t.person_id
           JOIN games g ON g.id = t.game_id
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LEFT JOIN player_availability av ON av.game_id = t.game_id AND av.person_id = t.person_id
           WHERE t.token_hash = $1 AND t.expires_at > now()"#,
        hash
    )
    .fetch_optional(exec)
    .await
}

/// (reminders, announcements); both on when never set.
pub async fn prefs(exec: impl PgExecutor<'_>, person: Uuid) -> Result<(bool, bool), sqlx::Error> {
    let row = sqlx::query!(
        "SELECT reminders, announcements FROM email_prefs WHERE person_id = $1",
        person
    )
    .fetch_optional(exec)
    .await?;
    Ok(row.map_or((true, true), |r| (r.reminders, r.announcements)))
}

pub async fn set_prefs(
    exec: impl PgExecutor<'_>,
    person: Uuid,
    reminders: bool,
    announcements: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO email_prefs (person_id, reminders, announcements) VALUES ($1, $2, $3)
         ON CONFLICT (person_id) DO UPDATE SET reminders = EXCLUDED.reminders,
               announcements = EXCLUDED.announcements, updated_at = now()",
        person,
        reminders,
        announcements
    )
    .execute(exec)
    .await?;
    Ok(())
}

/// Turns one kind of email off for the link's player. Returns the kind, or
/// nothing for an unknown link. Pressing it again changes nothing.
pub async fn unsubscribe(
    conn: &mut PgConnection,
    hash: &[u8],
) -> Result<Option<String>, sqlx::Error> {
    let Some(row) = sqlx::query!(
        "SELECT person_id, kind FROM unsubscribe_tokens WHERE token_hash = $1",
        hash
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    sqlx::query!(
        "INSERT INTO email_prefs (person_id, reminders, announcements)
         VALUES ($1, $2 <> 'reminders', $2 <> 'announcements')
         ON CONFLICT (person_id) DO UPDATE SET
           reminders = email_prefs.reminders AND $2 <> 'reminders',
           announcements = email_prefs.announcements AND $2 <> 'announcements',
           updated_at = now()",
        row.person_id,
        row.kind
    )
    .execute(conn)
    .await?;
    Ok(Some(row.kind))
}

/// Housekeeping: links past tip-off, and stop links older than a year.
pub async fn forget_old(pool: &sqlx::PgPool) -> Result<(), sqlx::Error> {
    sqlx::query!("DELETE FROM answer_tokens WHERE expires_at < now() - interval '1 day'")
        .execute(pool)
        .await?;
    sqlx::query!("DELETE FROM unsubscribe_tokens WHERE created_at < now() - interval '1 year'")
        .execute(pool)
        .await?;
    Ok(())
}
