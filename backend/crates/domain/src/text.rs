//! Names, free text and slugs.
use crate::error::Invalid;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The only "repair" we ever do (design I4): trim the ends and normalise Unicode (NFC).
pub fn clean(raw: &str) -> String {
    raw.trim().nfc().collect()
}

fn char_count(s: &str) -> usize {
    s.chars().count()
}

/// A person's name. 1–80 characters: letters (any language), accents, single
/// spaces and ' - . ’. Must contain a letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct PersonName(String);

impl PersonName {
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        let s = clean(raw);
        let n = char_count(&s);
        if n == 0 {
            return Err(Invalid("Please enter a name."));
        }
        if n > 80 {
            return Err(Invalid("Names can be at most 80 characters."));
        }
        let allowed = |c: char| {
            c.is_alphabetic() || is_combining_mark(c) || matches!(c, ' ' | '\'' | '-' | '.' | '’')
        };
        if !s.chars().all(allowed) {
            return Err(Invalid(
                "Names can only use letters, spaces, apostrophes, dashes and dots.",
            ));
        }
        if s.contains("  ") {
            return Err(Invalid("Please use single spaces in names."));
        }
        if !s.chars().any(char::is_alphabetic) {
            return Err(Invalid("Please enter a name."));
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// True when a typed signature matches this name, ignoring capitals and
    /// spacing differences (design F2).
    pub fn matches_signature(&self, typed: &PersonName) -> bool {
        let fold = |s: &str| {
            s.split_whitespace()
                .map(str::to_lowercase)
                .collect::<Vec<_>>()
                .join(" ")
        };
        fold(&self.0) == fold(&typed.0)
    }
}

/// Free text such as a contact message: 1..=MAX characters, no control
/// characters except line breaks and tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct FreeText<const MAX: usize>(String);

impl<const MAX: usize> FreeText<MAX> {
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        let s = clean(raw);
        let n = char_count(&s);
        if n == 0 {
            return Err(Invalid("This can't be empty."));
        }
        if n > MAX {
            return Err(Invalid("This is too long."));
        }
        if s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(Invalid("This contains characters that aren't allowed."));
        }
        Ok(Self(s))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A web-address-safe name: lowercase letters, digits and single dashes, at most 60.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Slug(String);

impl Slug {
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        let ok = !raw.is_empty()
            && raw.len() <= 60
            && raw
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !raw.starts_with('-')
            && !raw.ends_with('-')
            && !raw.contains("--");
        if ok {
            Ok(Self(raw.to_owned()))
        } else {
            Err(Invalid("That isn't a valid address."))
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
    fn names() {
        assert_eq!(
            PersonName::parse("  José O’Brien-Smith ").unwrap().as_str(),
            "José O’Brien-Smith"
        );
        assert!(PersonName::parse("Robert'); DROP TABLE people;--").is_err());
        assert!(PersonName::parse("<script>").is_err());
        assert!(PersonName::parse("   ").is_err());
        assert!(PersonName::parse("---").is_err());
        assert!(PersonName::parse("a  b").is_err());
        assert!(PersonName::parse(&"a".repeat(81)).is_err());
        assert!(PersonName::parse(&"a".repeat(80)).is_ok());
    }

    #[test]
    fn signature_match() {
        let a = PersonName::parse("Ben Wrenn").unwrap();
        assert!(a.matches_signature(&PersonName::parse("ben wrenn").unwrap()));
        assert!(a.matches_signature(&PersonName::parse("BEN WRENN").unwrap()));
        assert!(!a.matches_signature(&PersonName::parse("Ben Wren").unwrap()));
    }

    #[test]
    fn free_text() {
        assert!(FreeText::<10>::parse("hi\nthere").is_ok());
        assert!(FreeText::<10>::parse("bell\u{7}").is_err());
        assert!(FreeText::<3>::parse("long").is_err());
        assert!(FreeText::<3>::parse(" ").is_err());
    }

    #[test]
    fn slugs() {
        assert!(Slug::parse("spring-2027").is_ok());
        for bad in ["", "-a", "a-", "a--b", "A", "a b", "../x", "a/b", "é"] {
            assert!(Slug::parse(bad).is_err(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn name_never_panics_and_round_trips(s in "\\PC{0,120}") {
            if let Ok(n) = PersonName::parse(&s) {
                prop_assert_eq!(PersonName::parse(n.as_str()).unwrap(), n.clone());
                prop_assert!(n.as_str().chars().count() <= 80);
                prop_assert!(!n.as_str().chars().any(char::is_control));
            }
        }

        #[test]
        fn free_text_never_holds_control_chars(s in "\\PC{0,300}|[\\x00-\\x1f]{1,5}") {
            if let Ok(t) = FreeText::<200>::parse(&s) {
                prop_assert!(!t.as_str().chars().any(|c| c.is_control() && c != '\n' && c != '\t'));
                prop_assert!(t.as_str().chars().count() <= 200);
            }
        }

        #[test]
        fn slug_round_trips(s in "[a-z0-9-]{0,70}") {
            if let Ok(x) = Slug::parse(&s) {
                prop_assert_eq!(Slug::parse(x.as_str()).unwrap(), x);
            }
        }
    }
}
