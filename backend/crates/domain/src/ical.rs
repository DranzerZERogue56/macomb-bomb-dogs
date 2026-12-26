//! Calendar feeds (design §13n). Writes the small part of the iCalendar
//! format (RFC 5545) that phone and web calendars need for a game list.
//!
//! Promises: every line ends in CRLF; no line is longer than 75 bytes (longer
//! ones are folded at a character boundary); text never contains a raw
//! newline, comma, semicolon or backslash, so a team or gym name can't break
//! the file or add its own fields.
use time::OffsetDateTime;
use time::macros::format_description;

/// One game on the calendar.
pub struct Event<'a> {
    /// Stable across changes, so calendars update the event instead of adding one.
    pub uid: String,
    pub start: OffsetDateTime,
    pub end: OffsetDateTime,
    pub summary: &'a str,
    pub location: &'a str,
    pub description: &'a str,
    pub url: &'a str,
    pub cancelled: bool,
    /// Goes up when the game changes, so calendars notice.
    pub sequence: i64,
}

const MAX_LINE: usize = 75;

/// Escapes text for a TEXT value: `\` `;` `,` and newlines; drops other
/// control characters.
pub fn escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Folds one content line to at most 75 bytes per line, never splitting a
/// character; continuation lines start with a space. Ends with CRLF.
pub fn fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len().saturating_add(8));
    let mut used = 0usize;
    for c in line.chars() {
        let n = c.len_utf8();
        if used.saturating_add(n) > MAX_LINE {
            out.push_str("\r\n ");
            used = 1;
        }
        out.push(c);
        used = used.saturating_add(n);
    }
    out.push_str("\r\n");
    out
}

fn stamp(t: OffsetDateTime) -> String {
    t.to_offset(time::UtcOffset::UTC)
        .format(format_description!(
            "[year][month][day]T[hour][minute][second]Z"
        ))
        .unwrap_or_default()
}

/// The whole calendar file.
pub fn calendar(name: &str, now: OffsetDateTime, events: &[Event<'_>]) -> String {
    let mut out = String::new();
    let mut line = |s: &str| out.push_str(&fold(s));
    line("BEGIN:VCALENDAR");
    line("VERSION:2.0");
    line("PRODID:-//Liberty Basketball Association//Schedule//EN");
    line("CALSCALE:GREGORIAN");
    line("METHOD:PUBLISH");
    line(&format!("X-WR-CALNAME:{}", escape(name)));
    line("REFRESH-INTERVAL;VALUE=DURATION:PT1H");
    line("X-PUBLISHED-TTL:PT1H");
    for e in events {
        line("BEGIN:VEVENT");
        line(&format!("UID:{}", escape(&e.uid)));
        line(&format!("DTSTAMP:{}", stamp(now)));
        line(&format!("DTSTART:{}", stamp(e.start)));
        line(&format!("DTEND:{}", stamp(e.end)));
        line(&format!("SEQUENCE:{}", e.sequence.max(0)));
        line(&format!("SUMMARY:{}", escape(e.summary)));
        line(&format!("LOCATION:{}", escape(e.location)));
        line(&format!("DESCRIPTION:{}", escape(e.description)));
        line(&format!("URL:{}", escape(e.url)));
        line(if e.cancelled {
            "STATUS:CANCELLED"
        } else {
            "STATUS:CONFIRMED"
        });
        line("END:VEVENT");
    }
    line("END:VCALENDAR");
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn event<'a>(summary: &'a str, location: &'a str) -> Event<'a> {
        Event {
            uid: "game-1@lba".into(),
            start: time::macros::datetime!(2027-01-05 19:00 -5),
            end: time::macros::datetime!(2027-01-05 21:00 -5),
            summary,
            location,
            description: "Game page",
            url: "https://example.test/game?id=1",
            cancelled: false,
            sequence: 3,
        }
    }

    #[test]
    fn writes_a_game() {
        let e = event("Bomb Dogs vs Falcons", "Macomb Sports Center, Gym 2");
        let ics = calendar("LBA", time::macros::datetime!(2027-01-01 0:00 UTC), &[e]);
        assert!(ics.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(ics.ends_with("END:VCALENDAR\r\n"));
        assert!(ics.contains("DTSTART:20270106T000000Z\r\n"));
        assert!(ics.contains("LOCATION:Macomb Sports Center\\, Gym 2\r\n"));
        assert!(ics.contains("STATUS:CONFIRMED"));
    }

    #[test]
    fn names_cant_add_fields() {
        let e = event("X\r\nBEGIN:VEVENT\nSUMMARY:fake;a,b\\", "gym");
        let ics = calendar("LBA", OffsetDateTime::UNIX_EPOCH, &[e]);
        let starts = ics.replace("\r\n ", "");
        assert_eq!(
            starts
                .lines()
                .filter(|l| l.starts_with("BEGIN:VEVENT"))
                .count(),
            1,
            "{ics}"
        );
        assert!(starts.contains("SUMMARY:X\\nBEGIN:VEVENT\\nSUMMARY:fake\\;a\\,b\\\\\r\n"));
    }

    #[test]
    fn folds_long_lines_on_char_boundaries() {
        let long = "é".repeat(100);
        let f = fold(&format!("SUMMARY:{long}"));
        for l in f.split("\r\n").filter(|l| !l.is_empty()) {
            assert!(l.len() <= MAX_LINE, "{}", l.len());
        }
        let joined: String = f.replace("\r\n ", "");
        assert_eq!(joined, format!("SUMMARY:{long}\r\n"));
    }

    proptest! {
        #[test]
        fn every_line_is_safe(s in "\\PC{0,200}|[\\x00-\\x1f;,\\\\]{1,20}") {
            let e = event(&s, &s);
            let ics = calendar(&s, OffsetDateTime::UNIX_EPOCH, &[e]);
            prop_assert!(ics.ends_with("\r\n"));
            // No bare LF or CR anywhere: only CRLF pairs.
            prop_assert!(!ics.replace("\r\n", "").contains(['\r', '\n']));
            for l in ics.split("\r\n") {
                prop_assert!(l.len() <= MAX_LINE);
            }
            let unfolded = ics.replace("\r\n ", "");
            prop_assert_eq!(unfolded.lines().filter(|l| l.starts_with("BEGIN:VEVENT")).count(), 1);
        }
    }
}
