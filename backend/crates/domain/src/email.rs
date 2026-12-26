//! Email addresses.
use crate::error::Invalid;
use serde::Serialize;

/// A lowercase email address: at most 254 characters, one `@`, a plain ASCII
/// local part (at most 64) and a domain with a dot and a letters-only ending.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct Email(String);

const LOCAL_SPECIALS: &[u8] = b".!#$%&'*+/=?^_`{|}~-";

impl Email {
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        const BAD: Invalid = Invalid("Please enter a valid email address.");
        let s = raw.trim().to_ascii_lowercase();
        if s.len() > 254 {
            return Err(BAD);
        }
        let mut parts = s.split('@');
        let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(BAD);
        };
        let local_ok = !local.is_empty()
            && local.len() <= 64
            && !local.starts_with('.')
            && !local.ends_with('.')
            && !local.contains("..")
            && local
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || LOCAL_SPECIALS.contains(&b));
        let labels: Vec<&str> = domain.split('.').collect();
        let domain_ok = labels.len() >= 2
            && domain.len() <= 253
            && labels.iter().all(|l| {
                !l.is_empty()
                    && l.len() <= 63
                    && !l.starts_with('-')
                    && !l.ends_with('-')
                    && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
            && labels
                .last()
                .is_some_and(|tld| tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic()));
        if local_ok && domain_ok {
            Ok(Self(s))
        } else {
            Err(BAD)
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// For logs only: `b***@gmail.com` (design §11).
    pub fn masked(&self) -> String {
        let (local, domain) = self.0.split_once('@').unwrap_or(("", ""));
        let first: String = local.chars().take(1).collect();
        format!("{first}***@{domain}")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn good_and_bad() {
        assert_eq!(
            Email::parse(" Ben.W+lba@Gmail.COM ").unwrap().as_str(),
            "ben.w+lba@gmail.com"
        );
        for bad in [
            "",
            "a",
            "a@b",
            "a@b.c",
            "a@@b.co",
            "a b@c.co",
            "a@b..co",
            ".a@b.co",
            "a.@b.co",
            "a@-b.co",
            "a@b.c0",
            "x'; drop table people;--@x.co",
            "a@b.co\u{0}",
            "é@b.co",
            "a@b.co@c.co",
        ] {
            assert!(Email::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            Email::parse("ben@gmail.com").unwrap().masked(),
            "b***@gmail.com"
        );
    }

    proptest! {
        #[test]
        fn never_panics_and_is_lowercase(s in "\\PC{0,300}") {
            if let Ok(e) = Email::parse(&s) {
                prop_assert_eq!(e.as_str(), e.as_str().to_ascii_lowercase());
                prop_assert!(e.as_str().len() <= 254);
                prop_assert_eq!(e.as_str().matches('@').count(), 1);
                prop_assert_eq!(Email::parse(e.as_str()).unwrap(), e.clone());
            }
        }

        #[test]
        fn accepts_plain_addresses(l in "[a-z0-9]{1,20}", d in "[a-z0-9]{1,20}", t in "[a-z]{2,6}") {
            let e = format!("{l}@{d}.{t}");
            prop_assert!(Email::parse(&e).is_ok());
        }
    }
}
