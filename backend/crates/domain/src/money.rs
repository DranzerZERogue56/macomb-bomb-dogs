//! Money in whole cents (plan rule 3). No decimals, all maths checked.
use crate::error::Invalid;
use serde::Serialize;

/// A non-negative amount of US cents.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Cents(i64);

impl Cents {
    pub const ZERO: Cents = Cents(0);

    pub fn new(cents: i64) -> Result<Self, Invalid> {
        if cents < 0 {
            Err(Invalid("Amounts can't be negative."))
        } else {
            Ok(Self(cents))
        }
    }

    pub fn get(self) -> i64 {
        self.0
    }

    pub fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// Adds two amounts; refuses instead of overflowing.
    pub fn checked_add(self, other: Cents) -> Result<Cents, Invalid> {
        self.0
            .checked_add(other.0)
            .map(Cents)
            .ok_or(Invalid("That total is too large."))
    }

    /// Multiplies by a quantity; refuses instead of overflowing.
    pub fn checked_mul(self, qty: u32) -> Result<Cents, Invalid> {
        self.0
            .checked_mul(i64::from(qty))
            .map(Cents)
            .ok_or(Invalid("That total is too large."))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn basics() {
        assert!(Cents::new(-1).is_err());
        assert_eq!(Cents::new(250).unwrap().checked_mul(3).unwrap().get(), 750);
        assert!(
            Cents::new(i64::MAX)
                .unwrap()
                .checked_add(Cents::new(1).unwrap())
                .is_err()
        );
        assert!(Cents::new(i64::MAX).unwrap().checked_mul(2).is_err());
    }

    proptest! {
        #[test]
        fn add_matches_wide_maths(a in 0i64..=i64::MAX, b in 0i64..=i64::MAX) {
            let wide = i128::from(a) + i128::from(b);
            let r = Cents::new(a).unwrap().checked_add(Cents::new(b).unwrap());
            prop_assert_eq!(r.is_ok(), wide <= i128::from(i64::MAX));
            if let Ok(c) = r { prop_assert_eq!(i128::from(c.get()), wide); }
        }

        #[test]
        fn mul_matches_wide_maths(a in 0i64..=i64::MAX, q in 0u32..=u32::MAX) {
            let wide = i128::from(a) * i128::from(q);
            let r = Cents::new(a).unwrap().checked_mul(q);
            prop_assert_eq!(r.is_ok(), wide <= i128::from(i64::MAX));
            if let Ok(c) = r { prop_assert_eq!(i128::from(c.get()), wide); }
        }
    }
}
