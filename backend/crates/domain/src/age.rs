//! Birth dates and the league's age rule (decided by Ben, 2026-12-21):
//! 18+ sign up on their own; 13–17 need a parent or guardian; under 13 sign up
//! through the league, not online.
use crate::error::Invalid;
use time::Date;
use time::macros::format_description;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct BirthDate(Date);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgeGroup {
    Adult,
    Minor,
    TooYoung,
}

pub const ADULT_AGE: u8 = 18;
pub const MINIMUM_ONLINE_AGE: u8 = 13;

impl BirthDate {
    /// Parses `YYYY-MM-DD`. Refuses dates in the future or before 1900.
    pub fn parse(raw: &str, today: Date) -> Result<Self, Invalid> {
        const BAD: Invalid = Invalid("Please enter a date of birth as YYYY-MM-DD.");
        let d = Date::parse(raw.trim(), format_description!("[year]-[month]-[day]"))
            .map_err(|_| BAD)?;
        if d > today {
            return Err(Invalid("Date of birth can't be in the future."));
        }
        if d.year() <= 1900 {
            return Err(BAD);
        }
        Ok(Self(d))
    }

    pub fn from_date(d: Date) -> Self {
        Self(d)
    }

    pub fn date(self) -> Date {
        self.0
    }

    /// Whole years old on `on`. None if `on` is before the birth date.
    pub fn age_on(self, on: Date) -> Option<u8> {
        let years = on.year().checked_sub(self.0.year())?;
        let had_birthday = (on.month(), on.day()) >= (self.0.month(), self.0.day());
        let age = if had_birthday {
            years
        } else {
            years.checked_sub(1)?
        };
        u8::try_from(age).ok()
    }

    /// The age group on the program's start date.
    pub fn group_on(self, on: Date) -> AgeGroup {
        match self.age_on(on) {
            Some(a) if a >= ADULT_AGE => AgeGroup::Adult,
            Some(a) if a >= MINIMUM_ONLINE_AGE => AgeGroup::Minor,
            _ => AgeGroup::TooYoung,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use time::macros::date;

    #[test]
    fn birthdays() {
        let today = date!(2026 - 12 - 21);
        let b = BirthDate::parse("2009-04-05", today).unwrap();
        assert_eq!(b.age_on(date!(2027 - 04 - 04)), Some(17));
        assert_eq!(b.age_on(date!(2027 - 04 - 05)), Some(18));
        assert_eq!(b.group_on(date!(2027 - 04 - 05)), AgeGroup::Adult);
        assert_eq!(b.group_on(date!(2027 - 04 - 04)), AgeGroup::Minor);
        assert_eq!(
            BirthDate::parse("2015-01-01", today)
                .unwrap()
                .group_on(date!(2027 - 04 - 05)),
            AgeGroup::TooYoung
        );
        let leap = BirthDate::parse("2008-02-29", today).unwrap();
        assert_eq!(leap.age_on(date!(2026 - 02 - 28)), Some(17));
        assert_eq!(leap.age_on(date!(2026 - 03 - 01)), Some(18));
        for bad in [
            "2030-01-01",
            "1899-01-01",
            "2001-13-01",
            "01/02/2001",
            "",
            "2001-02-30",
        ] {
            assert!(BirthDate::parse(bad, today).is_err(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn age_never_goes_backwards(y in 1901i32..2026, m in 1u8..=12, d in 1u8..=28, later in 0i64..40000) {
            let born = Date::from_calendar_date(y, time::Month::try_from(m).unwrap(), d).unwrap();
            let b = BirthDate::from_date(born);
            let on = born.checked_add(time::Duration::days(later)).unwrap();
            let next = on.next_day().unwrap();
            prop_assert!(b.age_on(next).unwrap() >= b.age_on(on).unwrap());
        }
    }
}
