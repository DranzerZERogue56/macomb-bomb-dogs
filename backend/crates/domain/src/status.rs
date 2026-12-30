//! Registration status and the only moves it may make (design C9).
//! The database trigger `registrations_check_move` enforces the same table.
use crate::error::Invalid;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RegistrationStatus {
    Unconfirmed,
    AwaitingGuardian,
    PendingPayment,
    Confirmed,
    Expired,
    Cancelled,
}

use RegistrationStatus::*;

impl RegistrationStatus {
    pub const ALL: [RegistrationStatus; 6] = [
        Unconfirmed,
        AwaitingGuardian,
        PendingPayment,
        Confirmed,
        Expired,
        Cancelled,
    ];

    pub fn as_db(self) -> &'static str {
        match self {
            Unconfirmed => "unconfirmed",
            AwaitingGuardian => "awaiting_guardian",
            PendingPayment => "pending_payment",
            Confirmed => "confirmed",
            Expired => "expired",
            Cancelled => "cancelled",
        }
    }

    pub fn from_db(s: &str) -> Result<Self, Invalid> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_db() == s)
            .ok_or(Invalid("Unknown status."))
    }

    /// Whether a registration may move from `self` to `to`. Moving to the same
    /// status is not a move.
    pub fn can_move(self, to: RegistrationStatus) -> bool {
        matches!(
            (self, to),
            (
                Unconfirmed,
                AwaitingGuardian | PendingPayment | Confirmed | Expired | Cancelled
            ) | (
                AwaitingGuardian,
                PendingPayment | Confirmed | Expired | Cancelled
            ) | (PendingPayment, Confirmed | Expired | Cancelled)
                | (Confirmed, Cancelled)
        )
    }

    /// Where a registration goes once nothing else is needed from the player
    /// or guardian: straight to confirmed if free, otherwise waiting for payment.
    pub fn after_forms(fee_is_zero: bool) -> RegistrationStatus {
        if fee_is_zero {
            Confirmed
        } else {
            PendingPayment
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn finished_statuses_never_move() {
        for to in RegistrationStatus::ALL {
            assert!(!Expired.can_move(to));
            assert!(!Cancelled.can_move(to));
            assert!(!to.can_move(Unconfirmed));
        }
        assert!(!Confirmed.can_move(PendingPayment));
    }

    #[test]
    fn db_names_round_trip() {
        for s in RegistrationStatus::ALL {
            assert_eq!(RegistrationStatus::from_db(s.as_db()).unwrap(), s);
        }
    }
}
