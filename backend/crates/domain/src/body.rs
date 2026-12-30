//! Height and weight (design §13f). Pure rules only.
//!
//! Promises (checked by the tests at the bottom, with random inputs):
//! - `Height` is always 48 to 96 inches (4 ft to 8 ft). The database checks the same.
//! - `Weight` is always 60 to 450 pounds. The database checks the same.
//! - `Height::label` always reads back as the inches it was built from.
use crate::error::Invalid;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Height(i16);

impl Height {
    pub fn new(inches: i64) -> Result<Self, Invalid> {
        match inches {
            48..=96 => i16::try_from(inches)
                .map(Self)
                .map_err(|_| Invalid("Height goes from 4 ft to 8 ft.")),
            _ => Err(Invalid("Height goes from 4 ft to 8 ft.")),
        }
    }

    pub fn inches(self) -> i16 {
        self.0
    }

    /// 6 ft 2 in reads as `6' 2"`.
    pub fn label(self) -> String {
        format!("{}' {}\"", self.0.div_euclid(12), self.0.rem_euclid(12))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Weight(i16);

impl Weight {
    pub fn new(pounds: i64) -> Result<Self, Invalid> {
        match pounds {
            60..=450 => i16::try_from(pounds)
                .map(Self)
                .map_err(|_| Invalid("Weight goes from 60 to 450 lb.")),
            _ => Err(Invalid("Weight goes from 60 to 450 lb.")),
        }
    }

    pub fn pounds(self) -> i16 {
        self.0
    }
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5000))]

        #[test]
        fn height_is_only_four_to_eight_feet(n in any::<i64>()) {
            prop_assert_eq!(Height::new(n).is_ok(), (48..=96).contains(&n));
        }

        #[test]
        fn weight_is_only_60_to_450(n in any::<i64>()) {
            prop_assert_eq!(Weight::new(n).is_ok(), (60..=450).contains(&n));
        }

        #[test]
        fn height_label_reads_back(n in 48i64..=96) {
            let label = Height::new(n).unwrap().label();
            let (ft, rest) = label.split_once("' ").unwrap();
            let inches: i64 = rest.trim_end_matches('"').parse().unwrap();
            prop_assert_eq!(ft.parse::<i64>().unwrap() * 12 + inches, n);
        }
    }
}
