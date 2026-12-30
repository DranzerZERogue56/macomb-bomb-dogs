//! Database access. Rules (design §4):
//! - SQL is fixed text; values always travel separately (R1).
//! - Columns are always named; selecting every column is banned (R4).
//! - Every list is limited (R3).
//! - "Check then change" happens in one statement (C7).
pub mod accounts;
pub mod admin;
pub mod announcements;
pub mod audit;
pub mod calendar;
pub mod coach_requests;
pub mod contact;
pub mod documents;
pub mod game_day;
pub mod idempotency;
pub mod jobs;
pub mod links;
pub mod moves;
pub mod offers;
pub mod orders;
pub mod players;
pub mod pool;
pub mod programs;
pub mod public;
pub mod rate_limit;
pub mod registrations;
pub mod reminders;
pub mod schedule;
pub mod standings;
pub mod uploads;
pub mod videos;

pub use pool::{Pools, connect};
pub use sqlx::{PgConnection, PgPool, Postgres, Transaction};

/// Table changes, embedded in the program. Run only by `server migrate` (design S7).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");
