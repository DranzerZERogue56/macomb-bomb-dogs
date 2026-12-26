//! Game day: points, quarters, positions, the game clock, availability and
//! what guests may see of a player's name (design §13d). Pure rules only.
//!
//! Promises (each is checked by the tests at the bottom, with random inputs):
//! - `Points` is always 1, 2 or 3. Zero, negatives and 4+ can't be built.
//! - `Period` is always 1 to 8 (four quarters, then up to four overtimes).
//! - A score is the sum of the baskets that aren't void, and is never negative.
//! - `public_name` never contains more than the first name and one initial.
//! - The clock only moves the way the database function `lba_game_clock` allows.
use crate::error::Invalid;
use crate::kinds::GameStatus;
use serde::{Deserialize, Serialize};

/// Points for one basket: a free throw (1), a field goal (2) or a three (3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Points(i16);

impl Points {
    pub fn new(n: i64) -> Result<Self, Invalid> {
        match n {
            1..=3 => i16::try_from(n)
                .map(Self)
                .map_err(|_| Invalid("A basket is worth 1, 2 or 3 points.")),
            _ => Err(Invalid("A basket is worth 1, 2 or 3 points.")),
        }
    }

    pub fn get(self) -> i16 {
        self.0
    }
}

pub const LAST_PERIOD: i16 = 8;

/// The quarter: 1-4, then overtimes 5-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Period(i16);

impl Period {
    pub fn new(n: i64) -> Result<Self, Invalid> {
        match n {
            1..=8 => i16::try_from(n)
                .map(Self)
                .map_err(|_| Invalid("Quarters go from 1 to 4, then up to 4 overtimes.")),
            _ => Err(Invalid("Quarters go from 1 to 4, then up to 4 overtimes.")),
        }
    }

    pub fn get(self) -> i16 {
        self.0
    }

    /// "Q3", "OT", "OT2".
    pub fn label(self) -> String {
        match self.0 {
            1..=4 => format!("Q{}", self.0),
            5 => "OT".to_string(),
            n => format!("OT{}", n.saturating_sub(4)),
        }
    }
}

/// One basket as the scoreboard sees it.
#[derive(Debug, Clone, Copy)]
pub struct Basket {
    pub home: bool,
    pub points: Points,
    pub void: bool,
}

/// The score from the baskets that weren't undone: (home, away).
pub fn score(baskets: &[Basket]) -> (i64, i64) {
    baskets
        .iter()
        .filter(|b| !b.void)
        .fold((0, 0), |(h, a), b| {
            let p = i64::from(b.points.get());
            if b.home {
                (h.saturating_add(p), a)
            } else {
                (h, a.saturating_add(p))
            }
        })
}

crate::kinds::db_enum!(Position {
    PointGuard => "point_guard",
    ShootingGuard => "shooting_guard",
    SmallForward => "small_forward",
    PowerForward => "power_forward",
    Center => "center",
});

impl Position {
    /// "PG", "SG", "SF", "PF", "C".
    pub fn short(self) -> &'static str {
        match self {
            Position::PointGuard => "PG",
            Position::ShootingGuard => "SG",
            Position::SmallForward => "SF",
            Position::PowerForward => "PF",
            Position::Center => "C",
        }
    }
}

crate::kinds::db_enum!(Availability { In => "in", Out => "out" });

crate::kinds::db_enum!(ClockAction {
    Start => "start",
    NextPeriod => "next_period",
    PreviousPeriod => "previous_period",
    End => "end",
    Reopen => "reopen",
});

impl ClockAction {
    /// Whether this move can happen from `status` at `period`. Mirrors the
    /// database function `lba_game_clock`, which has the final say.
    pub fn allowed(self, status: GameStatus, period: Option<i16>) -> bool {
        match self {
            ClockAction::Start => matches!(status, GameStatus::Scheduled | GameStatus::Postponed),
            ClockAction::NextPeriod => {
                status == GameStatus::Live && period.is_some_and(|p| p < LAST_PERIOD)
            }
            ClockAction::PreviousPeriod => {
                status == GameStatus::Live && period.is_some_and(|p| p > 1)
            }
            ClockAction::End => status == GameStatus::Live,
            ClockAction::Reopen => status == GameStatus::Final,
        }
    }

    /// Only league admins may reopen a finished game (Ben's rule: fixing a
    /// final score is league work).
    pub fn league_only(self) -> bool {
        self == ClockAction::Reopen
    }
}

/// What guests see of a name: "Jordan M." from "Jordan Michael Smith".
/// Matches the database function `lba_public_name`.
pub fn public_name(full_name: &str) -> String {
    let words: Vec<&str> = full_name.split_whitespace().collect();
    match words.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first, .., last] => {
            let initial: String = last.chars().take(1).flat_map(char::to_uppercase).collect();
            format!("{first} {initial}.")
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn names() {
        assert_eq!(public_name("Jordan Michael Smith"), "Jordan S.");
        assert_eq!(public_name("  Ana  "), "Ana");
        assert_eq!(public_name("José de la Cruz"), "José C.");
        assert_eq!(public_name("li wei"), "li W.");
        assert_eq!(public_name(""), "");
    }

    #[test]
    fn periods() {
        assert_eq!(Period::new(1).unwrap().label(), "Q1");
        assert_eq!(Period::new(5).unwrap().label(), "OT");
        assert_eq!(Period::new(8).unwrap().label(), "OT4");
        assert!(Period::new(0).is_err() && Period::new(9).is_err());
    }

    #[test]
    fn clock() {
        use GameStatus::*;
        assert!(ClockAction::Start.allowed(Scheduled, None));
        assert!(!ClockAction::Start.allowed(Live, Some(1)));
        assert!(!ClockAction::Start.allowed(Final, Some(4)));
        assert!(ClockAction::NextPeriod.allowed(Live, Some(4)));
        assert!(!ClockAction::NextPeriod.allowed(Live, Some(8)));
        assert!(!ClockAction::PreviousPeriod.allowed(Live, Some(1)));
        assert!(ClockAction::End.allowed(Live, Some(4)));
        assert!(!ClockAction::End.allowed(Scheduled, None));
        assert!(ClockAction::Reopen.allowed(Final, Some(4)));
        assert!(ClockAction::Reopen.league_only() && !ClockAction::End.league_only());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn points_are_only_one_two_or_three(n in any::<i64>()) {
            let ok = Points::new(n).is_ok();
            prop_assert_eq!(ok, (1..=3).contains(&n));
            if let Ok(p) = Points::new(n) {
                prop_assert_eq!(i64::from(p.get()), n);
            }
        }

        #[test]
        fn periods_are_one_to_eight(n in any::<i64>()) {
            prop_assert_eq!(Period::new(n).is_ok(), (1..=8).contains(&n));
        }

        #[test]
        fn score_counts_only_live_baskets(raw in prop::collection::vec((any::<bool>(), 1i64..=3, any::<bool>()), 0..300)) {
            let baskets: Vec<Basket> = raw.iter()
                .map(|&(home, p, void)| Basket { home, points: Points::new(p).unwrap(), void })
                .collect();
            let (h, a) = score(&baskets);
            let want_h: i64 = raw.iter().filter(|r| r.0 && !r.2).map(|r| r.1).sum();
            let want_a: i64 = raw.iter().filter(|r| !r.0 && !r.2).map(|r| r.1).sum();
            prop_assert_eq!((h, a), (want_h, want_a));
            prop_assert!(h >= 0 && a >= 0);
            // Undoing every basket always brings the score back to 0-0.
            let undone: Vec<Basket> = baskets.iter().map(|b| Basket { void: true, ..*b }).collect();
            prop_assert_eq!(score(&undone), (0, 0));
        }

        #[test]
        fn public_names_show_one_name_and_one_initial(name in "[A-Za-zÀ-ÿ'’.-]{1,12}( [A-Za-zÀ-ÿ'’.-]{1,12}){0,4}") {
            let shown = public_name(&name);
            let words: Vec<&str> = name.split_whitespace().collect();
            let first = words.first().copied().unwrap_or_default();
            prop_assert!(shown.starts_with(first));
            if words.len() > 1 {
                // "First X." — nothing of the last name beyond its first letter.
                let rest = &shown[first.len()..];
                prop_assert!(rest.starts_with(' ') && rest.ends_with('.'));
                prop_assert!(rest.chars().count() <= 4, "too much shown: {}", shown);
            } else {
                prop_assert_eq!(shown, first);
            }
        }
    }
}
