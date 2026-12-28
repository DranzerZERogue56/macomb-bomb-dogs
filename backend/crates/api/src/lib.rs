//! The LBA web API. Every request goes through the same steps in the same
//! order (design §2): request ID, logging, time limit, size limit, overload
//! protection, CORS, security headers, cross-site check, rate limit, exact
//! request shape, checked types, permission check, one transaction, reply shape.
pub mod cache;
pub mod config;
pub mod crypto;
pub mod error;
pub mod extract;
pub mod idempotent;
pub mod media;
pub mod middleware;
pub mod payments;
pub mod routes;
pub mod session;
pub mod state;
pub mod tokens;
pub mod turnstile;

pub use config::{Config, Environment, Limits};
pub use error::AppError;
pub use routes::router;
pub use state::AppState;
