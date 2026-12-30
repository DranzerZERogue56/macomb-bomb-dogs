//! US phone numbers.
use crate::error::Invalid;
use serde::Serialize;

/// A US phone number stored as `+1` and 10 digits. Accepts common ways of
/// typing one: `(586) 555-0123`, `586.555.0123`, `+1 586 555 0123`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PhoneUs(String);

impl PhoneUs {
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        const BAD: Invalid = Invalid("Please enter a 10-digit US phone number.");
        let s = raw.trim();
        if s.len() > 25
            || !s
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '(' | ')' | '-' | '.' | '+'))
        {
            return Err(BAD);
        }
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        let ten = match digits.len() {
            10 => digits.as_str(),
            11 if digits.starts_with('1') => digits.get(1..).ok_or(BAD)?,
            _ => return Err(BAD),
        };
        let b = ten.as_bytes();
        // North American numbering: area code and exchange can't start with 0 or 1.
        let valid = matches!(b.first(), Some(b'2'..=b'9')) && matches!(b.get(3), Some(b'2'..=b'9'));
        if valid {
            Ok(Self(format!("+1{ten}")))
        } else {
            Err(BAD)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn formats() {
        for ok in [
            "(586) 555-0123",
            "586.555.0123",
            "+1 586 555 0123",
            "15865550123",
            "5865550123",
        ] {
            assert_eq!(PhoneUs::parse(ok).unwrap().as_str(), "+15865550123", "{ok}");
        }
        for bad in [
            "",
            "555-0123",
            "(086) 555-0123",
            "586 155 0123",
            "586-555-012a",
            "25865550123",
            "+44 20 7946 0958",
        ] {
            assert!(PhoneUs::parse(bad).is_err(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn output_shape(s in "\\PC{0,30}") {
            if let Ok(p) = PhoneUs::parse(&s) {
                let v = p.as_str();
                prop_assert_eq!(v.len(), 12);
                prop_assert!(v.starts_with("+1"));
                prop_assert!(v.get(2..).unwrap().bytes().all(|b| b.is_ascii_digit()));
            }
        }
    }
}
