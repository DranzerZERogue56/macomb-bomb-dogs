//! The standings table for the Teams page, and one team's place in it
//! (design §13g). Public, on the read pool.
use super::PUBLIC_CACHE;
use super::public::GameOut;
use crate::{AppError, AppState};
use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use db::public::Team;
use domain::standings::{Final, Row, last_five, table};
use serde::Serialize;
use serde_json::json;
use sqlx::PgPool;
use std::collections::HashMap;
use uuid::Uuid;

#[derive(Serialize)]
pub struct StandingOut {
    pub rank: u32,
    pub slug: String,
    pub name: String,
    pub accent_hex: Option<String>,
    pub wins: u32,
    pub losses: u32,
    pub ties: u32,
    pub points_for: u64,
    pub points_against: u64,
    pub diff: i64,
    /// Thousandths (667 is .667); empty before the first game.
    pub pct: Option<u32>,
    /// Half games (3 is 1.5 games behind).
    pub behind_halves: i64,
    pub next_game: Option<GameOut>,
    /// Last five results, newest first: "W", "L" or "T".
    pub last5: Vec<&'static str>,
}

fn out(
    row: &Row<usize>,
    team: &Team,
    next: Option<GameOut>,
    last5: Vec<&'static str>,
) -> StandingOut {
    StandingOut {
        rank: row.rank,
        slug: team.slug.clone(),
        name: team.name.clone(),
        accent_hex: team.accent_hex.clone(),
        wins: row.wins,
        losses: row.losses,
        ties: row.ties,
        points_for: row.points_for,
        points_against: row.points_against,
        diff: row.diff(),
        pct: row.pct_thousandths,
        behind_halves: row.behind_halves,
        next_game: next,
        last5,
    }
}

/// The ranked table for one program. Teams are given by name, so full ties
/// stay in name order.
pub async fn table_for(pool: &PgPool, program: Uuid) -> Result<Vec<StandingOut>, AppError> {
    let teams = db::standings::teams(pool, program).await?;
    let index: HashMap<Uuid, usize> = teams.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
    let finals: Vec<Final<usize>> = db::standings::finals(pool, program)
        .await?
        .into_iter()
        .filter_map(|g| {
            Some(Final {
                home: *index.get(&g.home)?,
                away: *index.get(&g.away)?,
                home_score: u32::try_from(g.home_score).ok()?,
                away_score: u32::try_from(g.away_score).ok()?,
            })
        })
        .collect();
    let mut next: HashMap<Uuid, GameOut> = db::standings::next_games(pool, program)
        .await?
        .into_iter()
        .map(|n| (n.team, GameOut::from(n.game)))
        .collect();
    let order: Vec<usize> = (0..teams.len()).collect();
    Ok(table(&order, &finals)
        .iter()
        .filter_map(|row| {
            let team = teams.get(row.team)?;
            Some(out(
                row,
                team,
                next.remove(&team.id),
                last_five(row.team, &finals),
            ))
        })
        .collect())
}

/// GET /standings: the current program's table, best first. With no program
/// yet, every team is listed at 0-0 in name order.
pub async fn standings(State(state): State<AppState>) -> Result<Response, AppError> {
    let pool = &state.pools.read;
    let program = db::standings::current_program(pool).await?;
    let rows = match &program {
        Some(p) => table_for(pool, p.id).await?,
        None => {
            let teams = db::public::teams(pool).await?;
            let order: Vec<usize> = (0..teams.len()).collect();
            table(&order, &[])
                .iter()
                .filter_map(|row| Some(out(row, teams.get(row.team)?, None, Vec::new())))
                .collect()
        }
    };
    Ok((
        [PUBLIC_CACHE],
        Json(json!({
            "program": program.map(|p| json!({ "slug": p.slug, "name": p.name })),
            "standings": rows,
        })),
    )
        .into_response())
}
