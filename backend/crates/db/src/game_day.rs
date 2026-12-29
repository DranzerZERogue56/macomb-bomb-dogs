//! Game day (design §13d): game pages, box scores, team pages, live scoring,
//! scorekeepers, availability and team notes.
//!
//! Guests only ever get names from the `public_roster` view ("Jordan S."), which
//! the read login can see without seeing the `people` table. Full names come
//! from [`full_names`], which only the team's own players and admins reach.
use domain::ids::{NoteId, ScoreEventId};
use sqlx::{PgConnection, PgExecutor};
use time::OffsetDateTime;
use uuid::Uuid;

// ---------- public: one game ----------

#[derive(Debug, Clone)]
pub struct GameDetail {
    pub id: Uuid,
    pub program_id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub status: String,
    pub period: Option<i16>,
    pub home_team_id: Uuid,
    pub home_slug: String,
    pub home_team: String,
    pub away_team_id: Option<Uuid>,
    pub away_slug: Option<String>,
    pub away_team: Option<String>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
}

/// Is this game part of a season that hasn't been announced yet?
pub async fn is_draft(exec: impl PgExecutor<'_>, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM games g JOIN programs p ON p.id = g.program_id
             WHERE g.id = $1 AND p.status = 'draft') AS "draft!""#,
        id
    )
    .fetch_one(exec)
    .await
}

pub async fn game(exec: impl PgExecutor<'_>, id: Uuid) -> Result<Option<GameDetail>, sqlx::Error> {
    sqlx::query_as!(
        GameDetail,
        r#"SELECT g.id, g.program_id, g.starts_at, g.venue, g.status::text AS "status!", g.period,
                  g.home_team_id, h.slug AS home_slug, h.name AS home_team,
                  g.away_team_id, a.slug AS "away_slug?", a.name AS "away_team?",
                  g.home_score, g.away_score
           FROM games g
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.id = $1"#,
        id
    )
    .fetch_optional(exec)
    .await
}

/// One player's line: free throws, 2-pointers, 3-pointers and points.
#[derive(Debug, Clone)]
pub struct StatLine {
    pub roster_id: Uuid,
    pub team_id: Uuid,
    pub person_id: Uuid,
    pub public_name: String,
    pub jersey_number: Option<i16>,
    pub position: Option<String>,
    /// Only for players 18 and over (the view hides it for younger players).
    pub height_in: Option<i16>,
    pub weight_lb: Option<i16>,
    /// 18 or over: gets a public player card.
    pub adult: bool,
    pub ftm: i64,
    pub fg2: i64,
    pub fg3: i64,
    pub points: i64,
}

/// Both teams' players in this game, with what each scored (undone baskets don't count).
pub async fn box_score(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<StatLine>, sqlx::Error> {
    sqlx::query_as!(
        StatLine,
        r#"SELECT r.id AS "roster_id!", r.team_id AS "team_id!", r.person_id AS "person_id!",
                  r.public_name AS "public_name!", r.jersey_number, r.position,
                  r.height_in, r.weight_lb, coalesce(r.adult, false) AS "adult!",
                  count(s.id) FILTER (WHERE s.points = 1) AS "ftm!",
                  count(s.id) FILTER (WHERE s.points = 2) AS "fg2!",
                  count(s.id) FILTER (WHERE s.points = 3) AS "fg3!",
                  coalesce(sum(s.points), 0)::bigint AS "points!"
           FROM games g
           JOIN public_roster r ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
           LEFT JOIN score_events s ON s.game_id = g.id AND s.team_id = r.team_id
                                   AND s.person_id = r.person_id AND s.voided_at IS NULL
           WHERE g.id = $1
           GROUP BY r.id, r.team_id, r.person_id, r.public_name, r.jersey_number, r.position, r.height_in, r.weight_lb, r.adult
           ORDER BY r.jersey_number NULLS LAST, r.public_name
           LIMIT 200"#,
        game
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct PeriodPoints {
    pub team_id: Uuid,
    pub period: i16,
    pub points: i64,
}

/// Points per team per quarter (every basket, credited to a player or not).
pub async fn period_line(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<PeriodPoints>, sqlx::Error> {
    sqlx::query_as!(
        PeriodPoints,
        r#"SELECT team_id, period, sum(points)::bigint AS "points!"
           FROM score_events WHERE game_id = $1 AND voided_at IS NULL
           GROUP BY team_id, period ORDER BY period, team_id"#,
        game
    )
    .fetch_all(exec)
    .await
}

// ---------- public: one team ----------

#[derive(Debug, Clone)]
pub struct TeamRow {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub accent_hex: Option<String>,
}

pub async fn team(exec: impl PgExecutor<'_>, slug: &str) -> Result<Option<TeamRow>, sqlx::Error> {
    sqlx::query_as!(
        TeamRow,
        "SELECT id, slug, name, accent_hex FROM teams WHERE slug = $1",
        slug
    )
    .fetch_optional(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct ProgramRow {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
}

/// The team's current program: the latest one (not a draft) it has players or games in.
pub async fn team_program(
    exec: impl PgExecutor<'_>,
    team: Uuid,
) -> Result<Option<ProgramRow>, sqlx::Error> {
    sqlx::query_as!(
        ProgramRow,
        "SELECT p.id, p.slug, p.name FROM programs p
         WHERE p.status <> 'draft'
           AND (EXISTS (SELECT 1 FROM roster_entries r WHERE r.program_id = p.id AND r.team_id = $1)
                OR EXISTS (SELECT 1 FROM games g WHERE g.program_id = p.id AND $1 IN (g.home_team_id, g.away_team_id)))
         ORDER BY p.starts_on DESC, p.id
         LIMIT 1",
        team
    )
    .fetch_optional(exec)
    .await
}

/// Each player's season totals for one team and program.
pub async fn season_stats(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
) -> Result<Vec<StatLine>, sqlx::Error> {
    sqlx::query_as!(
        StatLine,
        r#"SELECT r.id AS "roster_id!", r.team_id AS "team_id!", r.person_id AS "person_id!",
                  r.public_name AS "public_name!", r.jersey_number, r.position,
                  r.height_in, r.weight_lb, coalesce(r.adult, false) AS "adult!",
                  count(s.id) FILTER (WHERE s.points = 1) AS "ftm!",
                  count(s.id) FILTER (WHERE s.points = 2) AS "fg2!",
                  count(s.id) FILTER (WHERE s.points = 3) AS "fg3!",
                  coalesce(sum(s.points), 0)::bigint AS "points!"
           FROM public_roster r
           LEFT JOIN score_events s ON s.person_id = r.person_id AND s.team_id = r.team_id AND s.voided_at IS NULL
                AND s.game_id IN (SELECT g.id FROM games g WHERE g.program_id = r.program_id)
           WHERE r.team_id = $1 AND r.program_id = $2
           GROUP BY r.id, r.team_id, r.person_id, r.public_name, r.jersey_number, r.position, r.height_in, r.weight_lb, r.adult
           ORDER BY r.jersey_number NULLS LAST, r.public_name
           LIMIT 200"#,
        team,
        program
    )
    .fetch_all(exec)
    .await
}

/// Games the team has played (live or finished) in the program.
pub async fn games_played(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM games
           WHERE program_id = $2 AND $1 IN (home_team_id, away_team_id) AND status IN ('live', 'final')"#,
        team,
        program
    )
    .fetch_one(exec)
    .await
}

// ---------- the team's own players ----------

/// The player record for a logged-in account: same email, account confirmed.
pub async fn person_for_account(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT p.id FROM accounts a JOIN people p ON p.email = a.email
         WHERE a.id = $1 AND a.email_verified_at IS NOT NULL",
        account
    )
    .fetch_optional(exec)
    .await
}

/// The player's roster entry on this team for this program, if they're on it.
pub async fn membership(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
    person: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM roster_entries WHERE team_id = $1 AND program_id = $2 AND person_id = $3",
        team,
        program,
        person
    )
    .fetch_optional(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct FullName {
    pub roster_id: Uuid,
    pub full_name: String,
}

/// Whole names for the team's own players and admins only.
pub async fn full_names(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
) -> Result<Vec<FullName>, sqlx::Error> {
    sqlx::query_as!(
        FullName,
        "SELECT r.id AS roster_id, p.full_name FROM roster_entries r JOIN people p ON p.id = r.person_id
         WHERE r.team_id = $1 AND r.program_id = $2 LIMIT 200",
        team,
        program
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Note {
    pub id: Uuid,
    pub game_id: Option<Uuid>,
    pub body: String,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

pub async fn notes(exec: impl PgExecutor<'_>, team: Uuid) -> Result<Vec<Note>, sqlx::Error> {
    sqlx::query_as!(
        Note,
        "SELECT id, game_id, body, created_at FROM team_notes WHERE team_id = $1
         ORDER BY created_at DESC, id LIMIT 30",
        team
    )
    .fetch_all(exec)
    .await
}

/// Admin transaction only: row security refuses other teams.
pub async fn add_note(
    conn: &mut PgConnection,
    team: Uuid,
    game: Option<Uuid>,
    body: &str,
    by: Uuid,
) -> Result<NoteId, sqlx::Error> {
    let id = NoteId::new();
    sqlx::query!(
        "INSERT INTO team_notes (id, team_id, game_id, body, created_by) VALUES ($1, $2, $3, $4, $5)",
        id.uuid(),
        team,
        game,
        body,
        by
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// Admin transaction only. Returns the team, or nothing if it isn't the admin's.
pub async fn delete_note(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!("DELETE FROM team_notes WHERE id = $1 RETURNING team_id", id)
        .fetch_optional(conn)
        .await
}

#[derive(Debug, Clone)]
pub struct UpcomingGame {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub home_team_id: Uuid,
    pub home_team: String,
    pub away_team: Option<String>,
}

/// The team's next games (scheduled or postponed, not started), soonest first.
pub async fn upcoming(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
) -> Result<Vec<UpcomingGame>, sqlx::Error> {
    sqlx::query_as!(
        UpcomingGame,
        r#"SELECT g.id, g.starts_at, g.venue, g.home_team_id, h.name AS home_team, a.name AS "away_team?"
           FROM games g JOIN teams h ON h.id = g.home_team_id LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE g.program_id = $2 AND $1 IN (g.home_team_id, g.away_team_id)
             AND g.status IN ('scheduled', 'postponed') AND g.starts_at > now()
           ORDER BY g.starts_at, g.id LIMIT 12"#,
        team,
        program
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct Answer {
    pub game_id: Uuid,
    pub person_id: Uuid,
    pub status: String,
    pub note: Option<String>,
}

/// Who said in or out for these games, limited to this team's players.
pub async fn answers(
    exec: impl PgExecutor<'_>,
    team: Uuid,
    program: Uuid,
    games: &[Uuid],
) -> Result<Vec<Answer>, sqlx::Error> {
    sqlx::query_as!(
        Answer,
        r#"SELECT a.game_id, a.person_id, a.status::text AS "status!", a.note
           FROM player_availability a
           JOIN roster_entries r ON r.person_id = a.person_id AND r.team_id = $1 AND r.program_id = $2
           WHERE a.game_id = ANY($3)"#,
        team,
        program,
        games
    )
    .fetch_all(exec)
    .await
}

/// Whether this player is on a team in this upcoming game.
pub async fn can_answer(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    person: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM games g JOIN roster_entries r
               ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             WHERE g.id = $1 AND r.person_id = $2
               AND g.status IN ('scheduled', 'postponed') AND g.starts_at > now()) AS "ok!""#,
        game,
        person
    )
    .fetch_one(exec)
    .await
}

/// In or out, with an optional short note, for the player's own answer.
/// The database checks the player is in this game.
pub async fn set_answer(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    person: Uuid,
    status: &str,
    note: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO player_availability (game_id, person_id, status, note) VALUES ($1, $2, ($3::text)::availability, $4)
         ON CONFLICT (game_id, person_id) DO UPDATE SET status = EXCLUDED.status, note = EXCLUDED.note",
        game,
        person,
        status,
        note
    )
    .execute(exec)
    .await?;
    Ok(())
}

// ---------- live scoring ----------

/// Scorekeeper for this game, admin of either team, or league admin.
pub async fn can_score(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    account: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT lba_can_score($1, $2) AS "ok!""#, game, account)
        .fetch_one(exec)
        .await
}

/// Admin of either team, or league admin (they must also pass two-step login).
pub async fn is_game_admin(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    account: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT lba_is_game_admin($1, $2) AS "ok!""#,
        game,
        account
    )
    .fetch_one(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct GameLock {
    pub status: String,
    pub period: Option<i16>,
    pub program_id: Uuid,
    pub home_team_id: Uuid,
    pub away_team_id: Option<Uuid>,
}

/// Locks the game row so a basket and "end game" can't cross each other.
pub async fn lock_game(
    conn: &mut PgConnection,
    game: Uuid,
) -> Result<Option<GameLock>, sqlx::Error> {
    sqlx::query_as!(
        GameLock,
        r#"SELECT status::text AS "status!", period, program_id AS "program_id!",
                  home_team_id AS "home_team_id!", away_team_id
           FROM lba_lock_game($1)"#,
        game
    )
    .fetch_optional(conn)
    .await
}

/// The player behind a roster entry, only if it's on this team in this program.
pub async fn roster_person(
    conn: &mut PgConnection,
    roster_id: Uuid,
    team: Uuid,
    program: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT person_id FROM roster_entries WHERE id = $1 AND team_id = $2 AND program_id = $3",
        roster_id,
        team,
        program
    )
    .fetch_optional(conn)
    .await
}

pub struct NewBasket {
    pub game: Uuid,
    pub team: Uuid,
    pub person: Option<Uuid>,
    pub points: i16,
    pub period: i16,
    pub by: Uuid,
}

pub async fn add_basket(
    conn: &mut PgConnection,
    b: &NewBasket,
) -> Result<ScoreEventId, sqlx::Error> {
    let id = ScoreEventId::new();
    sqlx::query!(
        "INSERT INTO score_events (id, game_id, team_id, person_id, points, period, created_by)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
        id.uuid(),
        b.game,
        b.team,
        b.person,
        b.points,
        b.period,
        b.by
    )
    .execute(conn)
    .await?;
    Ok(id)
}

/// Marks a basket void, once. False if it isn't in this game or was already undone.
pub async fn undo_basket(
    conn: &mut PgConnection,
    game: Uuid,
    event: Uuid,
    by: Uuid,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "UPDATE score_events SET voided_at = now(), voided_by = $3
         WHERE id = $1 AND game_id = $2 AND voided_at IS NULL",
        event,
        game,
        by
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Start, next or previous quarter, end, reopen. False if not allowed from here.
pub async fn clock(
    conn: &mut PgConnection,
    game: Uuid,
    account: Uuid,
    action: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT lba_game_clock($1, $2, $3) AS "ok!""#,
        game,
        account,
        action
    )
    .fetch_one(conn)
    .await
}

#[derive(Debug, Clone)]
pub struct BasketRow {
    pub id: Uuid,
    pub team_id: Uuid,
    pub roster_id: Option<Uuid>,
    pub public_name: Option<String>,
    pub jersey_number: Option<i16>,
    pub points: i16,
    pub period: i16,
    pub created_at: OffsetDateTime,
    pub void: bool,
}

/// The last 40 baskets, newest first, for the scorebook's undo list.
pub async fn recent_baskets(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<BasketRow>, sqlx::Error> {
    sqlx::query_as!(
        BasketRow,
        r#"SELECT s.id, s.team_id, r.id AS "roster_id?", r.public_name AS "public_name?", r.jersey_number AS "jersey_number?",
                  s.points, s.period, s.created_at, (s.voided_at IS NOT NULL) AS "void!"
           FROM score_events s
           JOIN games g ON g.id = s.game_id
           LEFT JOIN public_roster r ON r.person_id = s.person_id AND r.team_id = s.team_id AND r.program_id = g.program_id
           WHERE s.game_id = $1
           ORDER BY s.created_at DESC, s.id DESC LIMIT 40"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// Whether any basket was ever recorded for this game.
pub async fn has_baskets(exec: impl PgExecutor<'_>, game: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM score_events WHERE game_id = $1) AS "yes!""#,
        game
    )
    .fetch_one(exec)
    .await
}

// ---------- scorekeepers (admins hand them out) ----------

#[derive(Debug, Clone, serde::Serialize)]
pub struct Scorekeeper {
    pub account_id: Uuid,
    pub email: String,
}

pub async fn scorekeepers(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<Scorekeeper>, sqlx::Error> {
    sqlx::query_as!(
        Scorekeeper,
        "SELECT s.account_id, a.email FROM game_scorekeepers s JOIN accounts a ON a.id = s.account_id
         WHERE s.game_id = $1 ORDER BY a.email LIMIT 20",
        game
    )
    .fetch_all(exec)
    .await
}

/// A confirmed account with this email.
pub async fn confirmed_account(
    exec: impl PgExecutor<'_>,
    email: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT id FROM accounts WHERE email = $1 AND email_verified_at IS NOT NULL",
        email
    )
    .fetch_optional(exec)
    .await
}

/// Admin transaction only. False if they were already a scorekeeper.
pub async fn add_scorekeeper(
    conn: &mut PgConnection,
    game: Uuid,
    account: Uuid,
    by: Uuid,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "INSERT INTO game_scorekeepers (game_id, account_id, added_by) VALUES ($1, $2, $3)
         ON CONFLICT DO NOTHING",
        game,
        account,
        by
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Admin transaction only: row security hides other teams' games.
pub async fn remove_scorekeeper(
    conn: &mut PgConnection,
    game: Uuid,
    account: Uuid,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query!(
        "DELETE FROM game_scorekeepers WHERE game_id = $1 AND account_id = $2",
        game,
        account
    )
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Someone who stops managing a team stops keeping score for its games too.
pub async fn drop_scorekeeper_for_team(
    conn: &mut PgConnection,
    account: Uuid,
    team: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "DELETE FROM game_scorekeepers s USING games g
         WHERE s.game_id = g.id AND s.account_id = $1
           AND (g.home_team_id = $2 OR g.away_team_id = $2)
           AND g.status IN ('scheduled', 'live')",
        account,
        team
    )
    .execute(conn)
    .await
    .map(|_| ())
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScoringGame {
    pub id: Uuid,
    #[serde(with = "time::serde::rfc3339")]
    pub starts_at: OffsetDateTime,
    pub status: String,
    pub home_team: String,
    pub away_team: Option<String>,
}

/// Games this account can keep score for, from yesterday to two weeks out.
pub async fn my_scoring_games(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Vec<ScoringGame>, sqlx::Error> {
    sqlx::query_as!(
        ScoringGame,
        r#"SELECT g.id, g.starts_at, g.status::text AS "status!", h.name AS home_team, a.name AS "away_team?"
           FROM games g JOIN teams h ON h.id = g.home_team_id LEFT JOIN teams a ON a.id = g.away_team_id
           WHERE (g.status = 'live' OR g.starts_at BETWEEN now() - interval '1 day' AND now() + interval '14 days')
             AND g.status NOT IN ('cancelled')
             AND lba_can_score(g.id, $1)
           ORDER BY g.starts_at, g.id LIMIT 20"#,
        account
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct MyTeam {
    pub slug: String,
    pub name: String,
}

/// Teams this account plays on (confirmed email matches a rostered player) or manages.
pub async fn my_teams(
    exec: impl PgExecutor<'_>,
    account: Uuid,
) -> Result<Vec<MyTeam>, sqlx::Error> {
    sqlx::query_as!(
        MyTeam,
        "SELECT t.slug, t.name FROM teams t
         WHERE t.id IN (
           SELECT r.team_id FROM roster_entries r
             JOIN people p ON p.id = r.person_id
             JOIN accounts a ON a.email = p.email AND a.email_verified_at IS NOT NULL
           WHERE a.id = $1
           UNION
           SELECT team_id FROM account_roles WHERE account_id = $1 AND team_id IS NOT NULL)
         ORDER BY t.name LIMIT 20",
        account
    )
    .fetch_all(exec)
    .await
}

// ---------- roster details (admins) ----------

/// Admin transaction only. Returns the team, or nothing if it isn't the admin's.
pub async fn update_roster_entry(
    conn: &mut PgConnection,
    id: Uuid,
    jersey: Option<i16>,
    position: Option<&str>,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "UPDATE roster_entries SET jersey_number = $2, position = ($3::text)::player_position
         WHERE id = $1 RETURNING team_id",
        id,
        jersey,
        position
    )
    .fetch_optional(conn)
    .await
}

/// One basket on the play-by-play, oldest first. Taken-away baskets are left out.
#[derive(Debug, Clone)]
pub struct Play {
    pub id: Uuid,
    pub team_id: Uuid,
    pub period: i16,
    pub points: i16,
    /// Empty for points credited to the team, not a player.
    pub roster_id: Option<Uuid>,
    pub public_name: Option<String>,
    pub created_at: OffsetDateTime,
}

pub async fn plays(exec: impl PgExecutor<'_>, game: Uuid) -> Result<Vec<Play>, sqlx::Error> {
    sqlx::query_as!(
        Play,
        r#"SELECT s.id, s.team_id, s.period, s.points, r.id AS "roster_id?", r.public_name AS "public_name?", s.created_at
           FROM score_events s
           JOIN games g ON g.id = s.game_id
           LEFT JOIN public_roster r ON r.person_id = s.person_id AND r.team_id = s.team_id
                                    AND r.program_id = g.program_id
           WHERE s.game_id = $1 AND s.voided_at IS NULL
           ORDER BY s.created_at, s.id
           LIMIT 1000"#,
        game
    )
    .fetch_all(exec)
    .await
}

/// A photo from one game.
#[derive(Debug, Clone)]
pub struct GamePhoto {
    pub id: Uuid,
    pub storage_key: String,
    pub width: i32,
    pub height: i32,
    pub alt_text: String,
}

pub async fn game_photos(
    exec: impl PgExecutor<'_>,
    game: Uuid,
) -> Result<Vec<GamePhoto>, sqlx::Error> {
    sqlx::query_as!(
        GamePhoto,
        "SELECT id, storage_key, width, height, alt_text FROM photos
         WHERE game_id = $1 ORDER BY created_at, id LIMIT 60",
        game
    )
    .fetch_all(exec)
    .await
}

/// Whether the team plays in the game.
pub async fn game_has_team(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    team: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM games WHERE id = $1 AND $2 IN (home_team_id, away_team_id)) AS "yes!""#,
        game,
        team
    )
    .fetch_one(exec)
    .await
}

// ---------- check-in and "your next game" (design §13t) ----------

/// The check-in window is open for this player and game.
pub async fn checkin_open(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    person: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(r#"SELECT lba_checkin_open($1, $2) AS "ok!""#, game, person)
        .fetch_one(exec)
        .await
}

/// Checks the player in. Tapping twice keeps the first time.
pub async fn check_in(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    person: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "INSERT INTO game_checkins (game_id, person_id) VALUES ($1, $2)
         ON CONFLICT (game_id, person_id) DO NOTHING",
        game,
        person
    )
    .execute(exec)
    .await
    .map(|_| ())
}

/// Who has checked in for a game.
pub async fn checked_in(exec: impl PgExecutor<'_>, game: Uuid) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar!(
        "SELECT person_id FROM game_checkins WHERE game_id = $1 ORDER BY checked_in_at LIMIT 200",
        game
    )
    .fetch_all(exec)
    .await
}

#[derive(Debug, Clone)]
pub struct NextGame {
    pub id: Uuid,
    pub starts_at: OffsetDateTime,
    pub venue: String,
    pub status: String,
    pub period: Option<i16>,
    pub home_team: String,
    pub home_slug: String,
    pub away_team: Option<String>,
    pub away_slug: Option<String>,
    pub home_score: Option<i32>,
    pub away_score: Option<i32>,
    pub my_team_id: Uuid,
    pub my_slug: String,
    pub mine: Option<String>,
    pub my_note: Option<String>,
    pub in_count: i64,
    pub out_count: i64,
    pub checked_in: bool,
}

/// The player's live game, or else their next one (a game that was due to
/// start in the last 3 hours still counts, so the card doesn't vanish at
/// tip-off before a scorer starts the clock).
pub async fn next_game(
    exec: impl PgExecutor<'_>,
    person: Uuid,
) -> Result<Option<NextGame>, sqlx::Error> {
    sqlx::query_as!(
        NextGame,
        r#"SELECT g.id, g.starts_at, g.venue, g.status::text AS "status!", g.period,
                  h.name AS home_team, h.slug AS home_slug,
                  a.name AS "away_team?", a.slug AS "away_slug?",
                  g.home_score, g.away_score,
                  r.team_id AS my_team_id, t.slug AS my_slug,
                  pa.status::text AS mine, pa.note AS my_note,
                  (SELECT count(*) FROM player_availability x
                     JOIN roster_entries xr ON xr.person_id = x.person_id
                      AND xr.program_id = g.program_id AND xr.team_id = r.team_id
                   WHERE x.game_id = g.id AND x.status = 'in') AS "in_count!",
                  (SELECT count(*) FROM player_availability x
                     JOIN roster_entries xr ON xr.person_id = x.person_id
                      AND xr.program_id = g.program_id AND xr.team_id = r.team_id
                   WHERE x.game_id = g.id AND x.status = 'out') AS "out_count!",
                  EXISTS (SELECT 1 FROM game_checkins c
                          WHERE c.game_id = g.id AND c.person_id = $1) AS "checked_in!"
           FROM roster_entries r
           JOIN programs pr ON pr.id = r.program_id AND pr.status <> 'archived'
           JOIN games g ON g.program_id = r.program_id
                       AND r.team_id IN (g.home_team_id, g.away_team_id)
           JOIN teams t ON t.id = r.team_id
           JOIN teams h ON h.id = g.home_team_id
           LEFT JOIN teams a ON a.id = g.away_team_id
           LEFT JOIN player_availability pa ON pa.game_id = g.id AND pa.person_id = $1
           WHERE r.person_id = $1
             AND (g.status = 'live'
                  OR (g.status IN ('scheduled', 'postponed') AND g.starts_at > now() - interval '3 hours'))
           ORDER BY (g.status = 'live') DESC, g.starts_at
           LIMIT 1"#,
        person
    )
    .fetch_optional(exec)
    .await
}

/// The person is on either team's roster for this game.
pub async fn plays_in(
    exec: impl PgExecutor<'_>,
    game: Uuid,
    person: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM games g JOIN roster_entries r
               ON r.program_id = g.program_id AND r.team_id IN (g.home_team_id, g.away_team_id)
             WHERE g.id = $1 AND r.person_id = $2) AS "ok!""#,
        game,
        person
    )
    .fetch_one(exec)
    .await
}
