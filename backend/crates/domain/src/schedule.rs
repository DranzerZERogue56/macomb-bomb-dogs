//! The season schedule: who plays whom each night, and spotting clashes
//! (design §13e). Pure rules only.
//!
//! Promises (each is checked by the tests at the bottom, with random inputs):
//! - In one round, every pair of teams meets exactly once.
//! - Over two rounds, every team hosts every other team exactly once.
//! - No team plays twice on one night.
//! - Over one round, each team's home and away games differ by at most one.
//! - A night never gets more games than it has game times; asking for more is
//!   an error, never a game quietly dropped.
//! - `clashes` reports a team playing two games on one day, and a gym with two
//!   games starting less than 90 minutes apart.
use crate::error::Invalid;
use crate::kinds::GameStatus;
use serde::Serialize;
use time::{Date, OffsetDateTime};

pub const MAX_TEAMS: usize = 30;
pub const MAX_NIGHTS: usize = 60;
pub const MAX_SLOTS_PER_NIGHT: usize = 20;
/// Two games in one gym closer together than this overlap.
pub const GAME_SECONDS: u64 = 90 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Pairing<T> {
    pub home: T,
    pub away: T,
}

impl<T: Copy> Pairing<T> {
    fn swapped(self) -> Self {
        Self {
            home: self.away,
            away: self.home,
        }
    }
}

/// One round, by the circle method: each team meets each other team once.
/// With an odd number of teams, one team sits out each night.
pub fn round_robin<T: Copy>(teams: &[T]) -> Vec<Vec<Pairing<T>>> {
    // `None` is the empty seat for odd numbers. It never moves, so every team
    // sits out exactly once and the home/away split stays even.
    let mut seats: Vec<Option<T>> = Vec::with_capacity(teams.len().saturating_add(1));
    if !teams.len().is_multiple_of(2) {
        seats.push(None);
    }
    seats.extend(teams.iter().copied().map(Some));
    let m = seats.len();
    if m < 2 {
        return Vec::new();
    }
    let half = m.div_euclid(2);
    let last = m.saturating_sub(1);
    let mut nights = Vec::with_capacity(last);
    for round in 0..last {
        let mut night = Vec::with_capacity(half);
        for i in 0..half {
            let x = seats.get(i).copied().flatten();
            let y = seats.get(last.saturating_sub(i)).copied().flatten();
            if let (Some(x), Some(y)) = (x, y) {
                // The fixed seat swaps home and away each night; the others
                // are at home in the top half of the circle.
                let x_home = i != 0 || round.is_multiple_of(2);
                let p = Pairing { home: x, away: y };
                night.push(if x_home { p } else { p.swapped() });
            }
        }
        nights.push(night);
        if let Some(moving) = seats.get_mut(1..) {
            moving.rotate_right(1);
        }
    }
    nights
}

/// Games for `nights` nights in a row: round after round, with home and away
/// swapped every second round.
pub fn season<T: Copy>(teams: &[T], nights: usize) -> Vec<Vec<Pairing<T>>> {
    let one = round_robin(teams);
    let len = one.len();
    (0..nights)
        .map(|k| {
            let cycle = k.checked_div(len).unwrap_or(0);
            let r = k.checked_rem(len).unwrap_or(0);
            let swap = !cycle.is_multiple_of(2);
            one.get(r)
                .map(|night| {
                    night
                        .iter()
                        .map(|p| if swap { p.swapped() } else { *p })
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect()
}

/// A night that needs more game times than it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooFewSlots {
    /// Counting from 1, the way people do.
    pub night: usize,
    pub need: usize,
    pub have: usize,
}

/// Puts each night's games into that night's game times, in order.
pub fn place<T: Copy, S: Clone>(
    slots: &[Vec<S>],
    games: &[Vec<Pairing<T>>],
) -> Result<Vec<(Pairing<T>, S)>, TooFewSlots> {
    let mut out = Vec::new();
    for (k, (times, night)) in slots.iter().zip(games).enumerate() {
        if night.len() > times.len() {
            return Err(TooFewSlots {
                night: k.saturating_add(1),
                need: night.len(),
                have: times.len(),
            });
        }
        out.extend(night.iter().copied().zip(times.iter().cloned()));
    }
    Ok(out)
}

/// The sizes the builder accepts, checked before any work is done.
pub fn check_sizes(teams: usize, nights: usize, longest_night: usize) -> Result<(), Invalid> {
    if !(2..=MAX_TEAMS).contains(&teams) {
        return Err(Invalid("Pick between 2 and 30 teams."));
    }
    if !(1..=MAX_NIGHTS).contains(&nights) {
        return Err(Invalid("Pick between 1 and 60 game nights."));
    }
    if !(1..=MAX_SLOTS_PER_NIGHT).contains(&longest_night) {
        return Err(Invalid("Give each night between 1 and 20 game times."));
    }
    Ok(())
}

/// One game on the calendar, as far as clashes go.
#[derive(Debug, Clone)]
pub struct Booking<K, T> {
    pub id: K,
    pub home: T,
    pub away: Option<T>,
    /// The game's day in the league's own time zone.
    pub day: Date,
    pub starts: OffsetDateTime,
    pub venue: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ClashKind {
    /// One team has two games on the same day.
    TeamTwice,
    /// One gym has two games less than 90 minutes apart.
    GymBusy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Clash<K> {
    pub kind: ClashKind,
    pub first: K,
    pub second: K,
}

fn same_gym(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn share_team<K, T: Copy + Eq>(a: &Booking<K, T>, b: &Booking<K, T>) -> bool {
    let a_teams = [Some(a.home), a.away];
    [Some(b.home), b.away]
        .iter()
        .any(|t| t.is_some() && a_teams.contains(t))
}

/// Every clash between two of these games. Callers leave out cancelled and
/// postponed games, which don't take up a team or a gym.
pub fn clashes<K: Copy, T: Copy + Eq>(games: &[Booking<K, T>]) -> Vec<Clash<K>> {
    let mut out = Vec::new();
    for (i, a) in games.iter().enumerate() {
        for b in games.iter().skip(i.saturating_add(1)) {
            if a.day == b.day && share_team(a, b) {
                out.push(Clash {
                    kind: ClashKind::TeamTwice,
                    first: a.id,
                    second: b.id,
                });
            }
            let apart = a
                .starts
                .unix_timestamp()
                .abs_diff(b.starts.unix_timestamp());
            if apart < GAME_SECONDS && same_gym(&a.venue, &b.venue) {
                out.push(Clash {
                    kind: ClashKind::GymBusy,
                    first: a.id,
                    second: b.id,
                });
            }
        }
    }
    out
}

/// What people are told about when a game changes (Ben's rule: players,
/// guardians of players under 18, and ticket buyers hear about all three).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Moved,
    Postponed,
    Cancelled,
}

impl Change {
    pub fn as_str(self) -> &'static str {
        match self {
            Change::Moved => "moved",
            Change::Postponed => "postponed",
            Change::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "moved" => Some(Change::Moved),
            "postponed" => Some(Change::Postponed),
            "cancelled" => Some(Change::Cancelled),
            _ => None,
        }
    }
}

/// A game's status, time and gym, before or after a change.
#[derive(Debug, Clone, Copy)]
pub struct Slot<'a> {
    pub status: GameStatus,
    pub starts: OffsetDateTime,
    pub venue: &'a str,
}

/// Whether a change to a game is one people must hear about, and which.
/// Score and quarter changes aren't; nor is anything after the game started.
pub fn change_kind(was: Slot<'_>, now: Slot<'_>) -> Option<Change> {
    use GameStatus::{Cancelled, Postponed, Scheduled};
    let upcoming = |s: GameStatus| matches!(s, Scheduled | Postponed);
    if now.status == Cancelled && was.status != Cancelled {
        return Some(Change::Cancelled);
    }
    if !upcoming(was.status) || !upcoming(now.status) {
        return None;
    }
    if now.status == Postponed && was.status != Postponed {
        return Some(Change::Postponed);
    }
    if was.starts != now.starts || was.venue.trim() != now.venue.trim() {
        return Some(Change::Moved);
    }
    None
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::{HashMap, HashSet};

    fn ordered(p: Pairing<usize>) -> (usize, usize) {
        (p.home.min(p.away), p.home.max(p.away))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        #[test]
        fn one_round_meets_every_pair_once_and_nobody_twice_a_night(n in 2usize..=MAX_TEAMS) {
            let teams: Vec<usize> = (0..n).collect();
            let nights = round_robin(&teams);
            let mut met: HashMap<(usize, usize), usize> = HashMap::new();
            for night in &nights {
                let mut playing = HashSet::new();
                for p in night {
                    prop_assert_ne!(p.home, p.away);
                    prop_assert!(playing.insert(p.home), "team {} twice in a night", p.home);
                    prop_assert!(playing.insert(p.away), "team {} twice in a night", p.away);
                    *met.entry(ordered(*p)).or_default() += 1;
                }
            }
            let pairs = n * (n - 1) / 2;
            prop_assert_eq!(met.len(), pairs);
            prop_assert!(met.values().all(|&c| c == 1));
        }

        #[test]
        fn home_and_away_differ_by_at_most_one(n in 2usize..=MAX_TEAMS) {
            let teams: Vec<usize> = (0..n).collect();
            let mut home = vec![0i64; n];
            let mut away = vec![0i64; n];
            for night in round_robin(&teams) {
                for p in night {
                    if let Some(h) = home.get_mut(p.home) { *h += 1; }
                    if let Some(a) = away.get_mut(p.away) { *a += 1; }
                }
            }
            for (h, a) in home.iter().zip(&away) {
                prop_assert!((h - a).abs() <= 1, "home {} away {}", h, a);
            }
        }

        #[test]
        fn two_rounds_host_every_team_once(n in 2usize..=MAX_TEAMS) {
            let teams: Vec<usize> = (0..n).collect();
            let per_round = round_robin(&teams).len();
            let mut hosted: HashSet<(usize, usize)> = HashSet::new();
            for night in season(&teams, per_round * 2) {
                for p in night {
                    prop_assert!(hosted.insert((p.home, p.away)), "{} hosted {} twice", p.home, p.away);
                }
            }
            prop_assert_eq!(hosted.len(), n * (n - 1));
        }

        #[test]
        fn placing_never_drops_a_game(n in 2usize..=12, nights in 1usize..=12, times in 0usize..=8) {
            let teams: Vec<usize> = (0..n).collect();
            let games = season(&teams, nights);
            let slots: Vec<Vec<usize>> = (0..nights).map(|_| (0..times).collect()).collect();
            let total: usize = games.iter().map(Vec::len).sum();
            match place(&slots, &games) {
                Ok(placed) => prop_assert_eq!(placed.len(), total),
                Err(e) => {
                    prop_assert!(e.need > e.have);
                    prop_assert!(e.have == times);
                }
            }
        }

        #[test]
        fn a_copied_game_always_clashes_and_spread_out_games_never_do(
            n in 1usize..=20, minutes in 0i64..=89,
        ) {
            let base = OffsetDateTime::UNIX_EPOCH + time::Duration::days(20_000);
            // Each game: its own day, its own teams, its own gym.
            let mut games: Vec<Booking<usize, usize>> = (0..n)
                .map(|i| {
                    let starts = base + time::Duration::days(i64::try_from(i).unwrap_or(0));
                    Booking { id: i, home: 2 * i, away: Some(2 * i + 1), day: starts.date(), starts, venue: format!("Gym {i}") }
                })
                .collect();
            prop_assert!(clashes(&games).is_empty());
            if let Some(first) = games.first().cloned() {
                let starts = first.starts + time::Duration::minutes(minutes);
                games.push(Booking { id: n, starts, day: starts.date(), venue: format!(" {} ", first.venue.to_uppercase()), ..first });
                let found = clashes(&games);
                let gym = Clash { kind: ClashKind::GymBusy, first: 0, second: n };
                prop_assert!(found.contains(&gym));
                if starts.date() == first.day {
                    let twice = Clash { kind: ClashKind::TeamTwice, first: 0, second: n };
                    prop_assert!(found.contains(&twice));
                }
            }
        }
    }

    #[test]
    fn only_moves_postponements_and_cancellations_are_told() {
        use GameStatus::*;
        let t = OffsetDateTime::UNIX_EPOCH;
        let later = t + time::Duration::hours(2);
        let slot = |status, starts, venue| Slot {
            status,
            starts,
            venue,
        };
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Scheduled, t, "A")),
            None
        );
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Scheduled, later, "A")),
            Some(Change::Moved)
        );
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Scheduled, t, "B")),
            Some(Change::Moved)
        );
        assert_eq!(
            change_kind(slot(Postponed, t, "A"), slot(Scheduled, later, "A")),
            Some(Change::Moved)
        );
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Postponed, t, "A")),
            Some(Change::Postponed)
        );
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Cancelled, t, "A")),
            Some(Change::Cancelled)
        );
        assert_eq!(
            change_kind(slot(Live, t, "A"), slot(Cancelled, t, "A")),
            Some(Change::Cancelled)
        );
        assert_eq!(
            change_kind(slot(Cancelled, t, "A"), slot(Cancelled, later, "B")),
            None
        );
        assert_eq!(
            change_kind(slot(Live, t, "A"), slot(Final, later, "A")),
            None
        );
        assert_eq!(
            change_kind(slot(Scheduled, t, "A"), slot(Live, t, "A")),
            None
        );
        for c in [Change::Moved, Change::Postponed, Change::Cancelled] {
            assert_eq!(Change::parse(c.as_str()), Some(c));
        }
    }

    #[test]
    fn too_few_teams_or_nights_are_refused() {
        assert!(check_sizes(1, 5, 2).is_err());
        assert!(check_sizes(31, 5, 2).is_err());
        assert!(check_sizes(6, 0, 2).is_err());
        assert!(check_sizes(6, 61, 2).is_err());
        assert!(check_sizes(6, 5, 0).is_err());
        assert!(check_sizes(6, 5, 3).is_ok());
    }
}
