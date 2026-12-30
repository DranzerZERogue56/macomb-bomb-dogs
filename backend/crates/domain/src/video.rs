//! YouTube videos (design §13m). The site never stores a link as typed: it
//! keeps only the 11-character video ID, and builds the player and thumbnail
//! addresses itself, so a pasted link can't point the page anywhere else.
use crate::error::Invalid;
use serde::Serialize;

const BAD: Invalid = Invalid("Paste a YouTube link, like https://youtu.be/abc123XYZ_-");

/// A YouTube video ID: exactly 11 of `A-Z a-z 0-9 _ -`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct YouTubeId(String);

fn is_id(s: &str) -> bool {
    s.len() == 11
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl YouTubeId {
    /// Accepts a bare ID or a link in any of YouTube's usual shapes:
    /// `youtube.com/watch?v=ID`, `youtu.be/ID`, `youtube.com/shorts/ID`,
    /// `/embed/ID`, `/live/ID`, `/v/ID`, with or without `https://`, `www.`
    /// or `m.`, and with extra bits like `&t=30s` or `?si=...` after.
    pub fn parse(raw: &str) -> Result<Self, Invalid> {
        let s = raw.trim();
        if s.len() > 300 {
            return Err(BAD);
        }
        if is_id(s) {
            return Ok(Self(s.to_owned()));
        }
        let rest = s
            .strip_prefix("https://")
            .or_else(|| s.strip_prefix("http://"))
            .unwrap_or(s);
        let (host, path) = rest.split_once('/').ok_or(BAD)?;
        let host = host.to_ascii_lowercase();
        let host = host
            .strip_prefix("www.")
            .or_else(|| host.strip_prefix("m."))
            .unwrap_or(&host);
        // The part before any `?` or `#`, and the query after `?`.
        let (route, query) = match path.split_once('?') {
            Some((r, q)) => (r, q.split('#').next().unwrap_or("")),
            None => (path.split('#').next().unwrap_or(""), ""),
        };
        let route = route.trim_end_matches('/');
        let id = match host {
            "youtu.be" => route,
            "youtube.com" | "youtube-nocookie.com" => {
                if route == "watch" {
                    query
                        .split('&')
                        .find_map(|kv| kv.strip_prefix("v="))
                        .ok_or(BAD)?
                } else {
                    let (kind, id) = route.split_once('/').ok_or(BAD)?;
                    if !matches!(kind, "shorts" | "embed" | "live" | "v") {
                        return Err(BAD);
                    }
                    id
                }
            }
            _ => return Err(BAD),
        };
        if is_id(id) {
            Ok(Self(id.to_owned()))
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
    fn link_shapes() {
        for ok in [
            "dQw4w9WgXcQ",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com/watch?feature=share&v=dQw4w9WgXcQ&t=30s",
            "youtube.com/watch?v=dQw4w9WgXcQ#comments",
            "http://m.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://youtu.be/dQw4w9WgXcQ?si=abcdef",
            "https://www.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube.com/embed/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
            "https://www.youtube.com/live/dQw4w9WgXcQ?feature=share",
            "  https://WWW.YouTube.com/watch?v=dQw4w9WgXcQ  ",
        ] {
            assert_eq!(
                YouTubeId::parse(ok).unwrap().as_str(),
                "dQw4w9WgXcQ",
                "{ok}"
            );
        }
        for bad in [
            "",
            "dQw4w9WgXc",
            "dQw4w9WgXcQQ",
            "dQw4w9WgX<Q",
            "https://evil.com/watch?v=dQw4w9WgXcQ",
            "https://youtube.com.evil.com/watch?v=dQw4w9WgXcQ",
            "https://evil.com/youtu.be/dQw4w9WgXcQ",
            "https://youtube.com/watch?x=dQw4w9WgXcQ",
            "https://youtube.com/channel/dQw4w9WgXcQ",
            "https://youtube.com/shorts/dQw4w9WgXcQ/extra",
            "javascript:alert(1)//youtu.be/dQw4w9WgXcQ",
            "https://youtu.be/../dQw4w9WgXcQ",
        ] {
            assert!(YouTubeId::parse(bad).is_err(), "{bad}");
        }
    }

    proptest! {
        #[test]
        fn only_ever_holds_a_clean_id(s in "\\PC{0,80}") {
            if let Ok(id) = YouTubeId::parse(&s) {
                prop_assert!(is_id(id.as_str()));
            }
        }

        #[test]
        fn any_clean_id_works_in_every_shape(id in "[A-Za-z0-9_-]{11}") {
            for link in [
                id.clone(),
                format!("https://www.youtube.com/watch?v={id}&t=1s"),
                format!("https://youtu.be/{id}"),
                format!("https://youtube.com/shorts/{id}"),
            ] {
                let got = YouTubeId::parse(&link).unwrap();
                prop_assert_eq!(got.as_str(), id.as_str());
            }
        }
    }
}
