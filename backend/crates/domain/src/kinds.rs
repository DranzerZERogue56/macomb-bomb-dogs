//! Fixed lists that mirror the database's enum types. The database names are
//! the `as_db` strings; anything else is refused.
use crate::error::Invalid;
use serde::{Deserialize, Serialize};

macro_rules! db_enum {
    ($name:ident { $($variant:ident => $text:literal),* $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $( #[serde(rename = $text)] $variant ),* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            pub fn as_db(self) -> &'static str {
                match self { $($name::$variant => $text),* }
            }

            pub fn from_db(s: &str) -> Result<Self, Invalid> {
                match s {
                    $($text => Ok($name::$variant),)*
                    _ => Err(Invalid("Unknown value.")),
                }
            }
        }
    };
}

pub(crate) use db_enum;

db_enum!(ProgramKind { Season => "season", Tryout => "tryout", Camp => "camp", Clinic => "clinic" });
db_enum!(ProgramStatus { Draft => "draft", Open => "open", Closed => "closed", Archived => "archived" });
db_enum!(GameStatus {
    Scheduled => "scheduled", Live => "live", Final => "final",
    Postponed => "postponed", Cancelled => "cancelled",
});
db_enum!(DocumentKind {
    Waiver => "waiver", CodeOfConduct => "code_of_conduct",
    PhotoRelease => "photo_release", GuardianConsent => "guardian_consent",
});
db_enum!(GuardianRelationship { Parent => "parent", LegalGuardian => "legal_guardian" });
db_enum!(SignerRole { SelfSigned => "self", Guardian => "guardian" });

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for k in DocumentKind::ALL {
            assert_eq!(DocumentKind::from_db(k.as_db()).unwrap(), *k);
        }
        assert!(GameStatus::from_db("SCHEDULED").is_err());
    }
}
