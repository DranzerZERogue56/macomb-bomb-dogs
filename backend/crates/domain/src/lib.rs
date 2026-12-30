//! LBA domain rules: checked types that can only hold valid data (design §5, I3)
//! and the pure rules around them. Nothing here touches the network or database.
//!
//! Promise for every type: the only way to build one is its `parse`/`new`
//! function, which checks the value first. Code holding an `Email` therefore
//! holds a valid email, and so on.
#![deny(clippy::arithmetic_side_effects, clippy::float_arithmetic)]

pub mod age;
pub mod body;
pub mod email;
pub mod error;
pub mod game;
pub mod ical;
pub mod ids;
pub mod kinds;
pub mod leaders;
pub mod money;
pub mod order;
pub mod password;
pub mod phone;
pub mod recap;
pub mod schedule;
pub mod standings;
pub mod status;
pub mod text;
pub mod video;

pub use age::{AgeGroup, BirthDate};
pub use email::Email;
pub use error::Invalid;
pub use money::Cents;
pub use phone::PhoneUs;
pub use text::{FreeText, PersonName, Slug};
