//! Admin changes (design D11). Every admin write runs in a transaction begun by
//! [`begin`], which tells Postgres who is acting. The row-level security
//! policies in migration 0002 then refuse any write outside that admin's teams,
//! even if the server's own check had a bug (the "second lock").
//!
//! A write that the policies refuse simply changes no rows, so functions here
//! return `Option`/`bool` and the caller turns "nothing changed" into
//! "not found or not yours".
use domain::ids::{DocumentId, GameId, PhotoId, ProductId, RoleId, RosterEntryId, TeamId};
use sqlx::{PgConnection, PgExecutor, PgPool, Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

/// Who is acting, as the database's second lock sees it.
#[derive(Debug, Clone)]
pub struct Scope {
    pub league: bool,
    pub team_ids: Vec<Uuid>,
    pub mfa: bool,
}

/// Starts an admin transaction. The settings last only for this transaction
/// (`set_config(..., true)`), so a pooled connection never carries them over.
pub async fn begin(
    pool: &PgPool,
    scope: &Scope,
) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let role = if scope.league {
        "league_admin"
    } else {
        "team_admin"
    };
    let teams = scope
        .team_ids
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mfa = if scope.mfa { "true" } else { "false" };
    sqlx::query!(
        r#"SELECT set_config('lba.role', $1, true) AS "a!", set_config('lba.team_ids', $2, true) AS "b!",
                  set_config('lba.mfa', $3, true) AS "c!""#,
        role,
        teams,
        mfa,
    )
    .fetch_one(&mut *tx)
    .await?;
    Ok(tx)
}

// ---------- teams ----------

pub async fn create_team(
    conn: &mut PgConnection,
    slug: &str,
    name: &str,
    accent_hex: Option<&str>,
) -> Result<TeamId, sqlx::Error> {
    let id = TeamId::new();
    sqlx::query!(
        "INSERT INTO teams (id, slug, name, accent_hex) VALUES ($1, $2, $3, $4)",
        id.uuid(),
        slug,
        name,
        accent_hex,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

pub async fn update_team(
    conn: &mut PgConnection,
    id: TeamId,
    name: &str,
    accent_hex: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE teams SET name = $2, accent_hex = $3 WHERE id = $1",
        id.uuid(),
        name,
        accent_hex,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

// ---------- games and ticket caps ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminGame {
    pub id: Uuid,
    pub program_id: Uuid,
    pub home_team_id: Uuid,
    pub away_team_id: Option<Uuid>,
    pub home_team: String,
    pub away_team: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub status: String,
    pub period: Option<i16>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
    pub ticket_capacity: Option<i32>,
    pub tickets_available: Option<i32>,
    pub max_per_order: Option<i32>,
    pub ticket_price_cents: Option<i64>,
}

/// Games involving any of these teams (all games for league admins), newest
/// first, from 60 days ago onward.
pub async fn games(
    exec: impl PgExecutor<'_>,
    all: bool,
    team_ids: &[Uuid],
) -> Result<Vec<AdminGame>, sqlx::Error> {
    sqlx::query_as!(
        AdminGame,
        r#"SELECT g.id, g.program_id, g.home_team_id, g.away_team_id, h.name AS home_team, a.name AS "away_team?",
                  g.starts_at, g.venue, g.status::text AS "status!", g.period, g.home_score, g.away_score,
                  t.capacity AS "ticket_capacity?", t.available AS "tickets_available?",
                  t.max_per_order AS "max_per_order?", t.price_cents AS "ticket_price_cents?"
           FROM games g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LEFT JOIN ticket_inventory t ON t.game_id = g.id
           WHERE ($1 OR g.home_team_id = ANY($2) OR g.away_team_id = ANY($2))
             AND g.starts_at > now() - interval '60 days'
           ORDER BY g.starts_at, g.id
           LIMIT 300"#,
        all,
        team_ids,
    )
    .fetch_all(exec)
    .await
}

pub struct GameFields<'a> {
    pub program_id: Uuid,
    pub home_team_id: Uuid,
    pub away_team_id: Option<Uuid>,
    pub starts_at: OffsetDateTime,
    pub venue: &'a str,
}

pub async fn create_game(
    conn: &mut PgConnection,
    g: &GameFields<'_>,
) -> Result<GameId, sqlx::Error> {
    let id = GameId::new();
    sqlx::query!(
        "INSERT INTO games (id, program_id, home_team_id, away_team_id, starts_at, venue)
         VALUES ($1, $2, $3, $4, $5, $6)",
        id.uuid(),
        g.program_id,
        g.home_team_id,
        g.away_team_id,
        g.starts_at,
        g.venue,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

pub struct GameUpdate<'a> {
    pub away_team_id: Option<Uuid>,
    pub starts_at: OffsetDateTime,
    pub venue: &'a str,
    pub status: &'a str,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
}

pub async fn update_game(
    conn: &mut PgConnection,
    id: GameId,
    g: &GameUpdate<'_>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE games SET away_team_id = $2, starts_at = $3, venue = $4, status = ($5::text)::game_status,
                          home_score = $6, away_score = $7,
                          period = CASE WHEN $5 IN ('live', 'final') THEN coalesce(period, 1) ELSE period END
         WHERE id = $1",
        id.uuid(),
        g.away_team_id,
        g.starts_at,
        g.venue,
        g.status,
        g.home_score,
        g.away_score,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

pub enum CapResult {
    Saved {
        capacity: i32,
        available: i32,
    },
    /// More tickets are already sold than the new cap allows (design P1a).
    BelowSold,
}

/// Sets a game's ticket cap. Tickets already sold are kept: the number left
/// moves by the same amount as the cap, and the cap can't go below what's sold.
/// One statement, so a sale at the same moment can't slip past the check.
pub async fn set_ticket_caps(
    conn: &mut PgConnection,
    game: GameId,
    capacity: i32,
    max_per_order: i32,
    price_cents: i64,
) -> Result<Option<CapResult>, sqlx::Error> {
    // Is the game there and ours? (Row security hides it otherwise.)
    let visible = sqlx::query_scalar!(
        r#"SELECT (lba_is_admin_for(home_team_id) OR lba_is_admin_for(away_team_id)) AS "ok!"
           FROM games WHERE id = $1"#,
        game.uuid()
    )
    .fetch_optional(&mut *conn)
    .await?;
    if visible != Some(true) {
        return Ok(None);
    }
    let row = sqlx::query!(
        "INSERT INTO ticket_inventory (game_id, capacity, available, max_per_order, price_cents)
         VALUES ($1, $2, $2, $3, $4)
         ON CONFLICT (game_id) DO UPDATE
           SET capacity = EXCLUDED.capacity,
               available = ticket_inventory.available + (EXCLUDED.capacity - ticket_inventory.capacity),
               max_per_order = EXCLUDED.max_per_order,
               price_cents = EXCLUDED.price_cents
           WHERE ticket_inventory.capacity - ticket_inventory.available <= EXCLUDED.capacity
         RETURNING capacity, available",
        game.uuid(),
        capacity,
        max_per_order,
        price_cents,
    )
    .fetch_optional(conn)
    .await?;
    Ok(Some(match row {
        Some(r) => CapResult::Saved {
            capacity: r.capacity,
            available: r.available,
        },
        None => CapResult::BelowSold,
    }))
}

// ---------- rosters ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct RosterRow {
    pub id: Uuid,
    pub person_id: Uuid,
    pub full_name: String,
    /// Empty for walk-ons.
    pub email: Option<String>,
    /// Empty for walk-ons.
    pub phone: Option<String>,
    pub walk_on: bool,
    pub jersey_number: Option<i16>,
    pub position: Option<String>,
    pub height_in: Option<i16>,
    pub weight_lb: Option<i16>,
    /// 18 or over: gets a public card, so a highlight clip can be set.
    pub adult: bool,
    pub highlight_youtube_id: Option<String>,
    pub highlight_title: Option<String>,
}

/// A team's roster for one program, with contact details. Only call this for
/// a team the admin manages.
pub async fn roster(
    exec: impl PgExecutor<'_>,
    team: TeamId,
    program: Uuid,
) -> Result<Vec<RosterRow>, sqlx::Error> {
    sqlx::query_as!(
        RosterRow,
        r#"SELECT r.id, p.id AS person_id, p.full_name, p.email, p.phone, p.walk_on, r.jersey_number,
                r.position::text AS "position?", p.height_in, p.weight_lb,
                (p.walk_on OR coalesce(p.date_of_birth <= current_date - interval '18 years', false)) AS "adult!",
                h.youtube_id AS "highlight_youtube_id?", h.title AS "highlight_title?"
         FROM roster_entries r JOIN people p ON p.id = r.person_id
         LEFT JOIN player_highlights h ON h.person_id = r.person_id AND h.program_id = r.program_id
         WHERE r.team_id = $1 AND r.program_id = $2
         ORDER BY r.jersey_number NULLS LAST, p.full_name
         LIMIT 200"#,
        team.uuid(),
        program,
    )
    .fetch_all(exec)
    .await
}

pub async fn remove_from_roster(
    conn: &mut PgConnection,
    entry: RosterEntryId,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM roster_entries WHERE id = $1 RETURNING team_id",
        entry.uuid()
    )
    .fetch_optional(conn)
    .await
}

// ---------- products (league admins) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Product {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub price_cents: i64,
    pub active: bool,
    pub stock: Option<i32>,
}

pub async fn products(exec: impl PgExecutor<'_>) -> Result<Vec<Product>, sqlx::Error> {
    sqlx::query_as!(
        Product,
        "SELECT id, slug, name, description, price_cents, active, stock FROM products ORDER BY name, id LIMIT 200"
    )
    .fetch_all(exec)
    .await
}

pub struct ProductFields<'a> {
    pub name: &'a str,
    pub description: &'a str,
    pub price_cents: i64,
    pub active: bool,
    pub stock: Option<i32>,
}

pub async fn create_product(
    conn: &mut PgConnection,
    slug: &str,
    p: &ProductFields<'_>,
) -> Result<ProductId, sqlx::Error> {
    let id = ProductId::new();
    sqlx::query!(
        "INSERT INTO products (id, slug, name, description, price_cents, active, stock)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        id.uuid(),
        slug,
        p.name,
        p.description,
        p.price_cents,
        p.active,
        p.stock,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

pub async fn update_product(
    conn: &mut PgConnection,
    id: ProductId,
    p: &ProductFields<'_>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE products SET name = $2, description = $3, price_cents = $4, active = $5, stock = $6 WHERE id = $1",
        id.uuid(),
        p.name,
        p.description,
        p.price_cents,
        p.active,
        p.stock,
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

// ---------- programs (league admins; checked by the server, see migration 0002) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminProgram {
    pub id: Uuid,
    pub kind: String,
    pub slug: String,
    pub name: String,
    pub status: String,
    #[serde(serialize_with = "crate::schedule::ymd")]
    pub starts_on: Date,
    #[serde(with = "time::serde::rfc3339")]
    pub registration_opens_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub registration_closes_at: OffsetDateTime,
    pub fee_cents: i64,
    pub capacity: Option<i32>,
    pub spots_left: Option<i32>,
    pub venue: Option<String>,
    pub details: Option<String>,
    pub required_documents: Vec<String>,
}

pub async fn programs(exec: impl PgExecutor<'_>) -> Result<Vec<AdminProgram>, sqlx::Error> {
    sqlx::query_as!(
        AdminProgram,
        r#"SELECT p.id, p.kind::text AS "kind!", p.slug, p.name, p.status::text AS "status!", p.starts_on,
                  p.registration_opens_at, p.registration_closes_at, p.fee_cents, p.capacity, p.spots_left,
                  p.venue, p.details,
                  coalesce((SELECT array_agg(d.document_kind::text ORDER BY d.document_kind)
                            FROM program_required_documents d WHERE d.program_id = p.id), '{}') AS "required_documents!"
           FROM programs p
           ORDER BY p.starts_on DESC, p.id
           LIMIT 200"#
    )
    .fetch_all(exec)
    .await
}

pub struct ProgramFields<'a> {
    pub name: &'a str,
    pub status: &'a str,
    pub starts_on: Date,
    pub opens_at: OffsetDateTime,
    pub closes_at: OffsetDateTime,
    pub fee_cents: i64,
    pub capacity: Option<i32>,
    pub venue: Option<&'a str>,
    pub details: Option<&'a str>,
}

pub async fn create_program(
    conn: &mut PgConnection,
    kind: &str,
    slug: &str,
    p: &ProgramFields<'_>,
) -> Result<Uuid, sqlx::Error> {
    let id = domain::ids::ProgramId::new().uuid();
    sqlx::query!(
        "INSERT INTO programs (id, kind, slug, name, status, starts_on, registration_opens_at, registration_closes_at,
                               fee_cents, capacity, spots_left, venue, details)
         VALUES ($1, ($2::text)::program_kind, $3, $4, ($5::text)::program_status, $6, $7, $8, $9, $10, $10, $11, $12)",
        id,
        kind,
        slug,
        p.name,
        p.status,
        p.starts_on,
        p.opens_at,
        p.closes_at,
        p.fee_cents,
        p.capacity,
        p.venue,
        p.details,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

pub enum ProgramUpdate {
    Saved,
    NotFound,
    /// The new cap is below the spots already taken, or tries to add or
    /// remove a cap after sign-ups started.
    CapacityConflict,
}

/// Changes a program. Spots already taken are kept: spots left moves by the
/// same amount as the cap, all in one statement (design C7).
pub async fn update_program(
    conn: &mut PgConnection,
    id: Uuid,
    p: &ProgramFields<'_>,
) -> Result<ProgramUpdate, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE programs SET name = $2, status = ($3::text)::program_status, starts_on = $4,
                registration_opens_at = $5, registration_closes_at = $6, fee_cents = $7,
                capacity = $8, venue = $9, details = $10,
                spots_left = CASE WHEN $8::int IS NULL THEN NULL
                                  WHEN capacity IS NULL THEN $8
                                  ELSE spots_left + ($8 - capacity) END
         WHERE id = $1
           AND (($8::int IS NULL AND capacity IS NULL)
                OR ($8::int IS NOT NULL AND capacity IS NOT NULL AND capacity - spots_left <= $8)
                OR (NOT EXISTS (SELECT 1 FROM registrations r WHERE r.program_id = $1)))",
        id,
        p.name,
        p.status,
        p.starts_on,
        p.opens_at,
        p.closes_at,
        p.fee_cents,
        p.capacity,
        p.venue,
        p.details,
    )
    .execute(&mut *conn)
    .await?;
    if done.rows_affected() == 1 {
        return Ok(ProgramUpdate::Saved);
    }
    let exists = sqlx::query_scalar!(r#"SELECT 1 AS "one!" FROM programs WHERE id = $1"#, id)
        .fetch_optional(conn)
        .await?;
    Ok(if exists.is_some() {
        ProgramUpdate::CapacityConflict
    } else {
        ProgramUpdate::NotFound
    })
}

pub async fn require_document(
    conn: &mut PgConnection,
    program: Uuid,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO program_required_documents (program_id, document_kind)
         VALUES ($1, ($2::text)::document_kind) ON CONFLICT DO NOTHING",
        program,
        kind,
    )
    .execute(conn)
    .await?;
    Ok(())
}

pub async fn unrequire_document(
    conn: &mut PgConnection,
    program: Uuid,
    kind: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM program_required_documents WHERE program_id = $1 AND document_kind = ($2::text)::document_kind",
        program,
        kind,
    )
    .execute(conn)
    .await?;
    Ok(())
}

// ---------- documents (league admins) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct DocumentRow {
    pub id: Uuid,
    pub kind: String,
    pub version: i32,
    pub title: String,
    pub body_text: String,
    #[serde(with = "time::serde::rfc3339")]
    pub published_at: OffsetDateTime,
}

/// The newest version of each form.
pub async fn current_documents(exec: impl PgExecutor<'_>) -> Result<Vec<DocumentRow>, sqlx::Error> {
    sqlx::query_as!(
        DocumentRow,
        r#"SELECT DISTINCT ON (kind) id, kind::text AS "kind!", version, title, body_text, published_at
           FROM documents ORDER BY kind, version DESC
           LIMIT 20"#
    )
    .fetch_all(exec)
    .await
}

/// Publishes a new version. Old versions stay exactly as they were, because
/// people signed them (design F1). Two publishes at once: one wins, the
/// other gets a "busy, try again" from the unique (kind, version) rule.
pub async fn publish_document(
    conn: &mut PgConnection,
    kind: &str,
    title: &str,
    body: &str,
) -> Result<(DocumentId, i32), sqlx::Error> {
    let id = DocumentId::new();
    let version = sqlx::query_scalar!(
        "INSERT INTO documents (id, kind, version, title, body_text, body_sha256)
         SELECT $1, ($2::text)::document_kind, coalesce(max(version), 0) + 1, $3, $4, sha256(convert_to($4, 'UTF8'))
         FROM documents WHERE kind = ($2::text)::document_kind
         RETURNING version",
        id.uuid(),
        kind,
        title,
        body,
    )
    .fetch_one(conn)
    .await?;
    Ok((id, version))
}

// ---------- photos ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Photo {
    pub id: Uuid,
    pub team_id: Uuid,
    pub storage_key: String,
    pub width: i32,
    pub height: i32,
    pub alt_text: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn team_photos(
    exec: impl PgExecutor<'_>,
    team: TeamId,
) -> Result<Vec<Photo>, sqlx::Error> {
    sqlx::query_as!(
        Photo,
        "SELECT id, team_id, storage_key, width, height, alt_text, created_at
         FROM photos WHERE team_id = $1 ORDER BY created_at DESC, id LIMIT 60",
        team.uuid(),
    )
    .fetch_all(exec)
    .await
}

pub struct NewPhoto<'a> {
    pub team: TeamId,
    pub storage_key: &'a str,
    pub width: i32,
    pub height: i32,
    pub bytes: i32,
    pub alt_text: &'a str,
    pub uploaded_by: Uuid,
    /// The game it's from, if any; must be one of the team's games.
    pub game: Option<Uuid>,
}

pub async fn insert_photo(
    conn: &mut PgConnection,
    p: &NewPhoto<'_>,
) -> Result<PhotoId, sqlx::Error> {
    let id = PhotoId::new();
    sqlx::query!(
        "INSERT INTO photos (id, team_id, storage_key, width, height, bytes, alt_text, uploaded_by, game_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
        id.uuid(),
        p.team.uuid(),
        p.storage_key,
        p.width,
        p.height,
        p.bytes,
        p.alt_text,
        p.uploaded_by,
        p.game,
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// Removes a photo's record and returns its file name, so the file can be
/// deleted after the commit.
pub async fn delete_photo(
    conn: &mut PgConnection,
    id: PhotoId,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM photos WHERE id = $1 RETURNING storage_key",
        id.uuid()
    )
    .fetch_optional(conn)
    .await
}

pub async fn photo_exists(
    exec: impl PgExecutor<'_>,
    storage_key: &str,
) -> Result<bool, sqlx::Error> {
    let found = sqlx::query_scalar!(
        r#"SELECT 1 AS "one!" FROM photos WHERE storage_key = $1"#,
        storage_key
    )
    .fetch_optional(exec)
    .await?;
    Ok(found.is_some())
}

// ---------- admin roles (league admins) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct AdminRow {
    pub id: Uuid,
    pub email: String,
    pub role: String,
    pub team_id: Option<Uuid>,
    pub team_name: Option<String>,
    pub mfa_enabled: bool,
    pub it_admin: bool,
}

pub async fn admins(exec: impl PgExecutor<'_>) -> Result<Vec<AdminRow>, sqlx::Error> {
    sqlx::query_as!(
        AdminRow,
        r#"SELECT r.id, a.email, r.role::text AS "role!", r.team_id, t.name AS "team_name?",
                  EXISTS (SELECT 1 FROM mfa_totp m WHERE m.account_id = a.id AND m.enabled_at IS NOT NULL) AS "mfa_enabled!",
                  EXISTS (SELECT 1 FROM it_admins i WHERE i.account_id = a.id) AS "it_admin!"
           FROM account_roles r JOIN accounts a ON a.id = r.account_id LEFT JOIN teams t ON t.id = r.team_id
           ORDER BY a.email, r.role
           LIMIT 500"#
    )
    .fetch_all(exec)
    .await
}

pub enum Grant {
    Granted(Uuid),
    AlreadyHad(Uuid),
    NoAccount,
}

/// Gives an account an admin role.
pub async fn grant_role(
    conn: &mut PgConnection,
    email: &str,
    league: bool,
    team: Option<Uuid>,
    granted_by: &str,
) -> Result<Grant, sqlx::Error> {
    let Some(account) = sqlx::query_scalar!(
        "SELECT id FROM accounts WHERE email = $1 AND email_verified_at IS NOT NULL",
        email
    )
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(Grant::NoAccount);
    };
    let role = if league { "league_admin" } else { "team_admin" };
    let added = sqlx::query!(
        "INSERT INTO account_roles (id, account_id, role, team_id, granted_by)
         VALUES ($1, $2, ($3::text)::admin_role, $4, $5)
         ON CONFLICT (account_id, role, team_id) DO NOTHING",
        RoleId::new().uuid(),
        account,
        role,
        team,
        granted_by,
    )
    .execute(conn)
    .await?;
    Ok(if added.rows_affected() == 1 {
        Grant::Granted(account)
    } else {
        Grant::AlreadyHad(account)
    })
}

/// The team a role is for (empty for league roles).
pub async fn role_team(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT team_id FROM account_roles WHERE id = $1"#, id)
        .fetch_optional(conn)
        .await
        .map(Option::flatten)
}

/// Whose role this is, and whether they're an IT admin.
pub async fn role_owner(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(Uuid, String, bool)>, sqlx::Error> {
    let row = sqlx::query!(
        r#"SELECT r.account_id, r.role::text AS "role!",
                  EXISTS (SELECT 1 FROM it_admins i WHERE i.account_id = r.account_id) AS "it_admin!"
           FROM account_roles r WHERE r.id = $1"#,
        id
    )
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|r| (r.account_id, r.role, r.it_admin)))
}

/// Makes an account an IT admin (and a league admin). Only for the
/// `lba-server grant-admin <email> it` command, which uses the owner login.
pub async fn bootstrap_it_admin(
    owner_pool: &PgPool,
    email: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut tx = owner_pool.begin().await?;
    let Some(account) = sqlx::query_scalar!(
        "SELECT id FROM accounts WHERE email = $1 AND email_verified_at IS NOT NULL",
        email
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    sqlx::query!(
        "INSERT INTO account_roles (id, account_id, role, team_id, granted_by)
         VALUES ($1, $2, 'league_admin', NULL, 'command line')
         ON CONFLICT (account_id, role, team_id) DO NOTHING",
        RoleId::new().uuid(),
        account,
    )
    .execute(&mut *tx)
    .await?;
    sqlx::query!(
        "INSERT INTO it_admins (account_id) VALUES ($1) ON CONFLICT DO NOTHING",
        account
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(account))
}

/// Removes a role and returns whose it was.
pub async fn revoke_role(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "DELETE FROM account_roles WHERE id = $1 RETURNING account_id",
        id
    )
    .fetch_optional(conn)
    .await
}

pub async fn league_admin_count(exec: impl PgExecutor<'_>) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT count(DISTINCT account_id) AS "n!" FROM account_roles WHERE role = 'league_admin'"#)
        .fetch_one(exec)
        .await
}

/// Makes the very first admin. Only for the `lba-server grant-admin`
/// command, which connects as the table owner (MIGRATE_DATABASE_URL), so
/// the second lock doesn't apply. The web server can't call this: its login
/// isn't the owner.
pub async fn bootstrap_grant(
    owner_pool: &PgPool,
    email: &str,
    team_slug: Option<&str>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let role = if team_slug.is_some() {
        "team_admin"
    } else {
        "league_admin"
    };
    let mut tx = owner_pool.begin().await?;
    let Some(account) = sqlx::query_scalar!(
        "SELECT id FROM accounts WHERE email = $1 AND email_verified_at IS NOT NULL",
        email
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(None);
    };
    let team = match team_slug {
        Some(slug) => {
            let Some(t) = sqlx::query_scalar!("SELECT id FROM teams WHERE slug = $1", slug)
                .fetch_optional(&mut *tx)
                .await?
            else {
                return Ok(None);
            };
            Some(t)
        }
        None => None,
    };
    sqlx::query!(
        "INSERT INTO account_roles (id, account_id, role, team_id, granted_by)
         VALUES ($1, $2, ($3::text)::admin_role, $4, 'command line')
         ON CONFLICT (account_id, role, team_id) DO NOTHING",
        RoleId::new().uuid(),
        account,
        role,
        team,
    )
    .execute(&mut *tx)
    .await?;
    crate::audit::record(
        &mut tx,
        "command line",
        "role.granted",
        "account",
        account,
        &["role", "team_id"],
        "cli",
    )
    .await?;
    tx.commit().await?;
    Ok(Some(account))
}
