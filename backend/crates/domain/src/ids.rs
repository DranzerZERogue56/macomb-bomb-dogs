//! A separate ID type per table, so one kind of ID can't be passed where
//! another belongs (design I3). IDs are UUIDv7 and are never treated as secrets.
use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id_type {
    ($($name:ident),* $(,)?) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// A fresh, time-ordered ID.
            pub fn new() -> Self { Self(Uuid::now_v7()) }
            pub fn from_uuid(u: Uuid) -> Self { Self(u) }
            pub fn uuid(self) -> Uuid { self.0 }
        }

        impl Default for $name {
            fn default() -> Self { Self::new() }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { self.0.fmt(f) }
        }
    )*};
}

id_type!(
    ProgramId,
    TeamId,
    GameId,
    PersonId,
    RegistrationId,
    DocumentId,
    SignatureId,
    LinkId,
    ContactId,
    JobId,
    AuditId,
    AccountId,
    RoleId,
    RecoveryCodeId,
    AccountLinkId,
    ProductId,
    PhotoId,
    RosterEntryId,
    OrderId,
    OrderLineId,
    HoldId,
    LedgerId,
    ScoreEventId,
    NoteId,
    CorrectionId,
    RequestId,
    OfferId,
    MoveId,
    ProposalId,
    FixRequestId,
    VideoId,
);
