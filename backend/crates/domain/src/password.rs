//! Password rules: 12 to 128 characters, and not an obviously weak choice.
//! Long passphrases beat complexity rules, so there are no "must contain a
//! symbol" rules (NIST SP 800-63B).
use crate::error::Invalid;

/// A password that passed the rules. Never logged, never serialised.
pub struct NewPassword(String);

impl std::fmt::Debug for NewPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NewPassword(***)")
    }
}

const WEAK: &[&str] = &[
    "password",
    "123456",
    "qwerty",
    "letmein",
    "welcome",
    "basketball",
    "liberty",
    "admin",
    "iloveyou",
    "monkey",
    "dragon",
    "football",
    "baseball",
    "abc123",
    "111111",
    "lba",
];

impl NewPassword {
    pub fn parse(raw: &str, email: &str) -> Result<Self, Invalid> {
        let n = raw.chars().count();
        if n < 12 {
            return Err(Invalid(
                "Passwords need at least 12 characters. A short sentence works well.",
            ));
        }
        if n > 128 {
            return Err(Invalid("Passwords can be at most 128 characters."));
        }
        if raw.chars().any(char::is_control) {
            return Err(Invalid("Passwords can't contain control characters."));
        }
        let lower = raw.to_lowercase();
        let local = email.split('@').next().unwrap_or("").to_lowercase();
        let distinct: std::collections::BTreeSet<char> = lower.chars().collect();
        if distinct.len() < 4
            || (!local.is_empty() && local.len() >= 4 && lower.contains(&local))
            || WEAK.iter().any(|w| {
                lower.trim_matches(|c: char| !c.is_alphabetic()) == *w
                    || lower.starts_with(w) && lower.len() <= w.len().saturating_add(4)
            })
        {
            return Err(Invalid(
                "That password is too easy to guess. Try a short sentence.",
            ));
        }
        Ok(Self(raw.to_owned()))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn rules() {
        assert!(NewPassword::parse("short", "a@b.co").is_err());
        assert!(NewPassword::parse("aaaaaaaaaaaaaaa", "a@b.co").is_err());
        assert!(NewPassword::parse("password1234", "a@b.co").is_err());
        assert!(NewPassword::parse("jordanrivers-2027", "jordanrivers@b.co").is_err());
        assert!(NewPassword::parse("Bomb Dogs win at home!", "a@b.co").is_ok());
        assert_eq!(
            format!(
                "{:?}",
                NewPassword::parse("Bomb Dogs win at home!", "a@b.co").unwrap()
            ),
            "NewPassword(***)"
        );
    }
}
