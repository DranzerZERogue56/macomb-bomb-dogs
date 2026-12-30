//! Purchases: quantities, prices, donations, order totals and order status
//! (design §7). Pure rules only: no database, no network.
//!
//! Promises (each is checked by the tests at the bottom, with random inputs):
//! - A `Quantity` is always 1 to `MAX_QTY`. Zero and negative numbers can't be built.
//! - A `Price` is always at least 1 cent and at most Stripe's ceiling.
//! - A `Donation` is always $1 to Stripe's ceiling, in whole cents.
//! - A line's total is exactly price × quantity, and is never zero or negative.
//! - An order total is exactly the sum of its lines, and inside Stripe's range.
//! - Order and hold statuses only move forward; a paid order never moves again.
use crate::error::Invalid;
use crate::money::Cents;
use serde::Serialize;
use uuid::Uuid;

/// Most of one thing in one order (a game's own ticket limit can be lower).
pub const MAX_QTY: i64 = 50;
/// Most separate items in one order.
pub const MAX_ITEMS: usize = 10;
/// Stripe won't charge less than 50 cents.
pub const STRIPE_MIN_CENTS: i64 = 50;
/// Stripe's ceiling for one payment: $999,999.99.
pub const STRIPE_MAX_CENTS: i64 = 99_999_999;
/// Smallest donation: $1. The league sets no upper limit (design P1).
pub const DONATION_MIN_CENTS: i64 = 100;
/// Donations of this size or more email the league a heads-up: $1,000.
pub const BIG_DONATION_CENTS: i64 = 100_000;

/// How many of one item. Always 1 or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Quantity(u8);

impl Quantity {
    pub const ONE: Quantity = Quantity(1);

    /// Needs: any whole number. Gives: a quantity from 1 to `MAX_QTY`, or a
    /// plain-words refusal. Negative numbers and zero are refused.
    pub fn new(n: i64) -> Result<Self, Invalid> {
        if n < 1 {
            return Err(Invalid("Please choose at least 1."));
        }
        if n > MAX_QTY {
            return Err(Invalid("That's more than one order can hold."));
        }
        u8::try_from(n)
            .map(Self)
            .map_err(|_| Invalid("That's more than one order can hold."))
    }

    pub fn get(self) -> u32 {
        u32::from(self.0)
    }

    pub fn as_i32(self) -> i32 {
        i32::from(self.0)
    }
}

/// A price for one item: at least 1 cent, at most Stripe's ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Price(Cents);

impl Price {
    /// Needs: a whole number of cents. Gives: a price that is more than zero
    /// and no more than Stripe allows. Free and negative prices are refused,
    /// because free things never go through checkout.
    pub fn new(cents: i64) -> Result<Self, Invalid> {
        if cents < 1 {
            return Err(Invalid("This item isn't for sale online."));
        }
        if cents > STRIPE_MAX_CENTS {
            return Err(Invalid("That price is more than one payment can be."));
        }
        Cents::new(cents).map(Self)
    }

    pub fn cents(self) -> Cents {
        self.0
    }
}

/// A donation amount: $1 or more, whole cents, at most one Stripe payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Donation(Price);

impl Donation {
    /// Needs: a whole number of cents. Gives: an amount from $1 up to Stripe's
    /// ceiling. Zero and negative amounts are refused.
    pub fn new(cents: i64) -> Result<Self, Invalid> {
        if cents < DONATION_MIN_CENTS {
            return Err(Invalid("Donations start at $1."));
        }
        if cents > STRIPE_MAX_CENTS {
            return Err(Invalid(
                "One payment can be at most $999,999.99. Please contact the league for larger gifts.",
            ));
        }
        Price::new(cents).map(Self)
    }

    pub fn price(self) -> Price {
        self.0
    }

    /// Big enough that the league gets a heads-up email (never blocked).
    pub fn is_big(self) -> bool {
        self.0.cents().get() >= BIG_DONATION_CENTS
    }
}

/// What an order line is for. Mirrors the database enum `line_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    Product,
    Ticket,
    RegistrationFee,
    Donation,
}

impl LineKind {
    pub fn as_db(self) -> &'static str {
        match self {
            LineKind::Product => "product",
            LineKind::Ticket => "ticket",
            LineKind::RegistrationFee => "registration_fee",
            LineKind::Donation => "donation",
        }
    }
}

/// One thing someone asked to buy, before prices are looked up. `target` is
/// the product, game or registration; donations have none.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CartItem {
    pub kind: LineKind,
    pub target: Option<Uuid>,
    pub qty: Quantity,
}

/// Needs: the items in a request. Gives: Ok only when there is 1 to
/// `MAX_ITEMS` items, nothing is listed twice, there's at most one donation,
/// fees and donations have a quantity of exactly 1, and every item except a
/// donation names what it's for.
pub fn check_cart(items: &[CartItem]) -> Result<(), Invalid> {
    if items.is_empty() {
        return Err(Invalid("Your cart is empty."));
    }
    if items.len() > MAX_ITEMS {
        return Err(Invalid("One order can hold at most 10 items."));
    }
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let needs_target = item.kind != LineKind::Donation;
        if needs_target != item.target.is_some() {
            return Err(Invalid("Something in your cart isn't valid."));
        }
        if matches!(item.kind, LineKind::RegistrationFee | LineKind::Donation)
            && item.qty != Quantity::ONE
        {
            return Err(Invalid("Fees and donations are paid once."));
        }
        if !seen.insert((item.kind, item.target)) {
            return Err(Invalid("Something is in your cart twice."));
        }
    }
    Ok(())
}

/// Needs: a price and a quantity (both already checked). Gives: exactly
/// price × quantity, or a refusal if that is beyond one Stripe payment.
pub fn line_total(unit: Price, qty: Quantity) -> Result<Cents, Invalid> {
    let total = unit.cents().checked_mul(qty.get())?;
    if total.get() > STRIPE_MAX_CENTS {
        return Err(Invalid("That's more than one payment can be."));
    }
    Ok(total)
}

/// What an order charges in total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct OrderTotal(Cents);

impl OrderTotal {
    pub fn cents(self) -> Cents {
        self.0
    }
}

/// Needs: each line's total (from `line_total`). Gives: their exact sum, if
/// there is at least one line and the sum is inside what Stripe can charge.
pub fn order_total(line_totals: &[Cents]) -> Result<OrderTotal, Invalid> {
    if line_totals.is_empty() {
        return Err(Invalid("Your cart is empty."));
    }
    let mut sum = Cents::ZERO;
    for t in line_totals {
        if t.is_zero() {
            return Err(Invalid("Something in your cart isn't for sale online."));
        }
        sum = sum.checked_add(*t)?;
    }
    if sum.get() < STRIPE_MIN_CENTS {
        return Err(Invalid("Orders must be at least 50 cents."));
    }
    if sum.get() > STRIPE_MAX_CENTS {
        return Err(Invalid(
            "That's more than one payment can be. Please split it into smaller orders.",
        ));
    }
    Ok(OrderTotal(sum))
}

/// An order's status. Mirrors the database enum and its trigger `orders_check_move`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    /// Waiting for Stripe; stock is held.
    Pending,
    /// Stripe's signed message said it was paid. Frozen from here on.
    Paid,
    /// Timed out or cancelled before paying; held stock went back.
    Expired,
    /// Something didn't add up; a person must look at it. Frozen.
    NeedsReview,
}

use OrderStatus::*;

impl OrderStatus {
    pub const ALL: [OrderStatus; 4] = [Pending, Paid, Expired, NeedsReview];

    pub fn as_db(self) -> &'static str {
        match self {
            Pending => "pending",
            Paid => "paid",
            Expired => "expired",
            NeedsReview => "needs_review",
        }
    }

    pub fn from_db(s: &str) -> Result<Self, Invalid> {
        Self::ALL
            .into_iter()
            .find(|v| v.as_db() == s)
            .ok_or(Invalid("Unknown status."))
    }

    /// The only moves allowed. A payment can still arrive after an order
    /// timed out (Stripe is slow, or the buyer paid at the last second), so
    /// expired may become paid if the stock can be taken again.
    pub fn can_move(self, to: OrderStatus) -> bool {
        matches!(
            (self, to),
            (Pending, Paid | Expired | NeedsReview) | (Expired, Paid | NeedsReview)
        )
    }
}

/// A hold on stock while someone pays (design C8). Mirrors `holds_check_move`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldStatus {
    Active,
    Converted,
    Released,
}

impl HoldStatus {
    pub const ALL: [HoldStatus; 3] = [
        HoldStatus::Active,
        HoldStatus::Converted,
        HoldStatus::Released,
    ];

    /// Active holds become sales or are released exactly once. A released
    /// hold can become a sale only if its stock is taken again first.
    pub fn can_move(self, to: HoldStatus) -> bool {
        matches!(
            (self, to),
            (
                HoldStatus::Active,
                HoldStatus::Converted | HoldStatus::Released
            ) | (HoldStatus::Released, HoldStatus::Converted)
        )
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing
)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn negative_and_zero_are_refused_everywhere() {
        for n in [i64::MIN, -100, -1, 0] {
            assert!(Quantity::new(n).is_err());
            assert!(Price::new(n).is_err());
            assert!(Donation::new(n).is_err());
        }
        assert!(Donation::new(99).is_err());
        assert!(Donation::new(100).is_ok());
        assert!(Donation::new(STRIPE_MAX_CENTS).is_ok());
        assert!(Donation::new(STRIPE_MAX_CENTS + 1).is_err());
        assert!(Donation::new(BIG_DONATION_CENTS).unwrap().is_big());
        assert!(!Donation::new(BIG_DONATION_CENTS - 1).unwrap().is_big());
    }

    #[test]
    fn totals_add_up() {
        let a = line_total(Price::new(2500).unwrap(), Quantity::new(2).unwrap()).unwrap();
        let b = line_total(Price::new(1000).unwrap(), Quantity::ONE).unwrap();
        assert_eq!(order_total(&[a, b]).unwrap().cents().get(), 6000);
        assert!(order_total(&[]).is_err());
        assert!(order_total(&[Cents::new(49).unwrap()]).is_err());
        assert!(order_total(&[Cents::ZERO, Cents::new(500).unwrap()]).is_err());
    }

    #[test]
    fn cart_rules() {
        let id = Uuid::nil();
        let product = CartItem {
            kind: LineKind::Product,
            target: Some(id),
            qty: Quantity::new(2).unwrap(),
        };
        let donation = CartItem {
            kind: LineKind::Donation,
            target: None,
            qty: Quantity::ONE,
        };
        assert!(check_cart(&[product, donation]).is_ok());
        assert!(check_cart(&[]).is_err());
        assert!(check_cart(&[product, product]).is_err(), "same thing twice");
        assert!(check_cart(&[donation, donation]).is_err(), "two donations");
        let fee_x2 = CartItem {
            kind: LineKind::RegistrationFee,
            target: Some(id),
            qty: Quantity::new(2).unwrap(),
        };
        assert!(check_cart(&[fee_x2]).is_err(), "a fee paid twice in one go");
        let no_target = CartItem {
            kind: LineKind::Ticket,
            target: None,
            qty: Quantity::ONE,
        };
        assert!(check_cart(&[no_target]).is_err());
        let donation_for_x = CartItem {
            kind: LineKind::Donation,
            target: Some(id),
            qty: Quantity::ONE,
        };
        assert!(check_cart(&[donation_for_x]).is_err());
        assert!(check_cart(&vec![donation; 11]).is_err());
    }

    #[test]
    fn paid_and_review_never_move() {
        for to in OrderStatus::ALL {
            assert!(!Paid.can_move(to));
            assert!(!NeedsReview.can_move(to));
            assert!(!to.can_move(Pending));
        }
        for to in HoldStatus::ALL {
            assert!(!HoldStatus::Converted.can_move(to));
            assert!(!to.can_move(HoldStatus::Active));
        }
    }

    #[test]
    fn status_names_round_trip() {
        for s in OrderStatus::ALL {
            assert_eq!(OrderStatus::from_db(s.as_db()).unwrap(), s);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn quantity_accepts_exactly_1_to_max(n in any::<i64>()) {
            let q = Quantity::new(n);
            prop_assert_eq!(q.is_ok(), (1..=MAX_QTY).contains(&n));
            if let Ok(q) = q { prop_assert_eq!(i64::from(q.get()), n); }
        }

        #[test]
        fn donation_accepts_exactly_1_dollar_to_ceiling(n in any::<i64>()) {
            let d = Donation::new(n);
            prop_assert_eq!(d.is_ok(), (DONATION_MIN_CENTS..=STRIPE_MAX_CENTS).contains(&n));
            if let Ok(d) = d { prop_assert_eq!(d.price().cents().get(), n); }
        }

        #[test]
        fn line_total_is_exact_and_positive(unit in any::<i64>(), qty in any::<i64>()) {
            if let (Ok(p), Ok(q)) = (Price::new(unit), Quantity::new(qty)) {
                let wide = i128::from(unit) * i128::from(qty);
                match line_total(p, q) {
                    Ok(t) => {
                        prop_assert_eq!(i128::from(t.get()), wide);
                        prop_assert!(t.get() >= 1);
                    }
                    Err(_) => prop_assert!(wide > i128::from(STRIPE_MAX_CENTS)),
                }
            }
        }

        #[test]
        fn order_total_is_the_exact_sum(lines in proptest::collection::vec(1i64..=STRIPE_MAX_CENTS, 0..12)) {
            let cents: Vec<Cents> = lines.iter().map(|c| Cents::new(*c).unwrap()).collect();
            let wide: i128 = lines.iter().map(|c| i128::from(*c)).sum();
            match order_total(&cents) {
                Ok(t) => {
                    prop_assert_eq!(i128::from(t.cents().get()), wide);
                    prop_assert!((STRIPE_MIN_CENTS..=STRIPE_MAX_CENTS).contains(&t.cents().get()));
                }
                Err(_) => prop_assert!(lines.is_empty()
                    || wide < i128::from(STRIPE_MIN_CENTS)
                    || wide > i128::from(STRIPE_MAX_CENTS)),
            }
        }
    }
}
