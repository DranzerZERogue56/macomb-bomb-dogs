//! The standings table: wins, losses, points and rank from final scores
//! (design §13g). Pure rules only.
//!
//! Promises (each is checked by the tests at the bottom, with random inputs):
//! - Every team asked about is in the table exactly once, even with no games.
//! - Each final game counts once for each of its two teams: a team's wins,
//!   losses and ties add up to the finals it played.
//! - Across the table, wins equal losses and points scored equal points let in.
//! - The table is in order: a team never sits above a team with a better
//!   winning record. Ties on record go to more wins, then the bigger points
//!   difference, then the order the teams were given in (by name).
//! - Rank 1 is first; teams share a rank only when record, wins and points
//!   difference are all equal; the leader is never "games behind".
//! - A game with a team not in the list, or a team playing itself, is skipped.
use serde::Serialize;
use std::cmp::Ordering;

/// One finished game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Final<T> {
    pub home: T,
    pub away: T,
    pub home_score: u32,
    pub away_score: u32,
}

/// One line of the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row<T> {
    pub team: T,
    pub rank: u32,
    pub wins: u32,
    pub losses: u32,
    pub ties: u32,
    pub points_for: u64,
    pub points_against: u64,
    /// Winning record in thousandths (667 is .667); empty before the first game.
    pub pct_thousandths: Option<u32>,
    /// Games behind the leader, in half games (3 means 1.5).
    pub behind_halves: i64,
}

impl<T> Row<T> {
    pub fn played(&self) -> u32 {
        self.wins
            .saturating_add(self.losses)
            .saturating_add(self.ties)
    }

    pub fn diff(&self) -> i64 {
        let pf = i64::try_from(self.points_for).unwrap_or(i64::MAX);
        let pa = i64::try_from(self.points_against).unwrap_or(i64::MAX);
        pf.saturating_sub(pa)
    }

    /// The winning record as a fraction, a tie counting as half a win.
    /// Before the first game a team counts as .500, so 0-0 sits above 0-3.
    fn record(&self) -> (u128, u128) {
        let games = u128::from(self.played());
        if games == 0 {
            return (1, 2);
        }
        let num = u128::from(self.wins)
            .saturating_mul(2)
            .saturating_add(u128::from(self.ties));
        (num, games.saturating_mul(2))
    }

    fn cmp_record(&self, other: &Self) -> Ordering {
        let (an, ad) = self.record();
        let (bn, bd) = other.record();
        an.saturating_mul(bd).cmp(&bn.saturating_mul(ad))
    }

    /// Best first.
    fn cmp_place(&self, other: &Self) -> Ordering {
        other
            .cmp_record(self)
            .then(other.wins.cmp(&self.wins))
            .then(other.diff().cmp(&self.diff()))
    }
}

fn add(total: &mut u32) {
    *total = total.saturating_add(1);
}

/// Builds the table. `teams` should be sorted by name: that order breaks
/// ties that nothing else does.
pub fn table<T: Copy + Eq>(teams: &[T], games: &[Final<T>]) -> Vec<Row<T>> {
    let mut rows: Vec<Row<T>> = teams
        .iter()
        .map(|&team| Row {
            team,
            rank: 0,
            wins: 0,
            losses: 0,
            ties: 0,
            points_for: 0,
            points_against: 0,
            pct_thousandths: None,
            behind_halves: 0,
        })
        .collect();
    for g in games {
        if g.home == g.away {
            continue;
        }
        let home = rows.iter().position(|r| r.team == g.home);
        let away = rows.iter().position(|r| r.team == g.away);
        let (Some(home), Some(away)) = (home, away) else {
            continue;
        };
        for (at, scored, let_in) in [
            (home, g.home_score, g.away_score),
            (away, g.away_score, g.home_score),
        ] {
            let Some(row) = rows.get_mut(at) else {
                continue;
            };
            match scored.cmp(&let_in) {
                Ordering::Greater => add(&mut row.wins),
                Ordering::Less => add(&mut row.losses),
                Ordering::Equal => add(&mut row.ties),
            }
            row.points_for = row.points_for.saturating_add(u64::from(scored));
            row.points_against = row.points_against.saturating_add(u64::from(let_in));
        }
    }
    // A stable sort keeps the given (name) order for full ties.
    rows.sort_by(|a, b| a.cmp_place(b));

    let (lead_w, lead_l) = rows
        .first()
        .map(|r| (i64::from(r.wins), i64::from(r.losses)))
        .unwrap_or((0, 0));
    let mut prev: Option<usize> = None;
    for at in 0..rows.len() {
        let same_as_prev = match (prev.and_then(|p| rows.get(p)), rows.get(at)) {
            (Some(p), Some(r)) => p.cmp_place(r) == Ordering::Equal,
            _ => false,
        };
        let rank = if same_as_prev {
            prev.and_then(|p| rows.get(p)).map_or(1, |p| p.rank)
        } else {
            u32::try_from(at).unwrap_or(u32::MAX).saturating_add(1)
        };
        if let Some(row) = rows.get_mut(at) {
            row.rank = rank;
            row.behind_halves = lead_w
                .saturating_sub(i64::from(row.wins))
                .saturating_add(i64::from(row.losses).saturating_sub(lead_l));
            let (num, den) = row.record();
            row.pct_thousandths = if row.played() == 0 {
                None
            } else {
                num.saturating_mul(1000)
                    .saturating_add(den / 2)
                    .checked_div(den)
                    .and_then(|p| u32::try_from(p).ok())
            };
        }
        prev = Some(at);
    }
    // The leader is never behind itself; a team further down with fewer
    // games may be "ahead" on games behind, so the first row is set exactly.
    if let Some(first) = rows.first_mut() {
        first.behind_halves = 0;
    }
    rows
}

/// A team's last five results, newest first ("W", "L" or "T"). `games`
/// must be oldest first.
pub fn last_five<T: Copy + Eq>(team: T, games: &[Final<T>]) -> Vec<&'static str> {
    games
        .iter()
        .rev()
        .filter(|g| g.home != g.away && (g.home == team || g.away == team))
        .take(5)
        .map(|g| {
            let (us, them) = if g.home == team {
                (g.home_score, g.away_score)
            } else {
                (g.away_score, g.home_score)
            };
            match us.cmp(&them) {
                Ordering::Greater => "W",
                Ordering::Less => "L",
                Ordering::Equal => "T",
            }
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::HashMap;

    fn fin(home: usize, away: usize, hs: u32, aws: u32) -> Final<usize> {
        Final {
            home,
            away,
            home_score: hs,
            away_score: aws,
        }
    }

    #[test]
    fn a_small_season() {
        // 0 beats 1 and 2; 1 beats 2; team 3 hasn't played.
        let games = [fin(0, 1, 60, 50), fin(2, 0, 40, 45), fin(1, 2, 70, 68)];
        let t = table(&[0, 1, 2, 3], &games);
        let order: Vec<usize> = t.iter().map(|r| r.team).collect();
        // 1 (1-1) and 3 (not played, counted as .500) tie on record; 1 has more wins.
        assert_eq!(order, vec![0, 1, 3, 2]);
        let first = &t[0];
        assert_eq!((first.wins, first.losses, first.rank), (2, 0, 1));
        assert_eq!(first.pct_thousandths, Some(1000));
        assert_eq!((first.points_for, first.points_against), (105, 90));
        let fresh = &t[2];
        assert_eq!((fresh.played(), fresh.pct_thousandths), (0, None));
        let last = &t[3];
        assert_eq!((last.wins, last.losses, last.behind_halves), (0, 2, 4));
        assert_eq!(t[1].pct_thousandths, Some(500));
    }

    #[test]
    fn equal_teams_share_a_rank_and_keep_name_order() {
        let games = [fin(0, 2, 50, 40), fin(1, 3, 50, 40)];
        let t = table(&[0, 1, 2, 3], &games);
        let ranks: Vec<(usize, u32)> = t.iter().map(|r| (r.team, r.rank)).collect();
        assert_eq!(ranks, vec![(0, 1), (1, 1), (2, 3), (3, 3)]);
    }

    #[test]
    fn odd_games_are_skipped() {
        let games = [fin(0, 0, 50, 40), fin(0, 9, 50, 40)];
        let t = table(&[0, 1], &games);
        assert!(t.iter().all(|r| r.played() == 0));
    }

    fn games_strategy() -> impl Strategy<Value = (usize, Vec<Final<usize>>)> {
        (1usize..=12).prop_flat_map(|n| {
            let game = (0..n + 1, 0..n + 1, 0u32..150, 0u32..150)
                .prop_map(|(h, a, hs, aws)| fin(h, a, hs, aws));
            (Just(n), prop::collection::vec(game, 0..80))
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(500))]

        #[test]
        fn the_table_keeps_its_promises((n, games) in games_strategy()) {
            let teams: Vec<usize> = (0..n).collect();
            let t = table(&teams, &games);

            // Every team once.
            prop_assert_eq!(t.len(), n);
            let mut seen = t.iter().map(|r| r.team).collect::<Vec<_>>();
            seen.sort_unstable();
            prop_assert_eq!(&seen, &teams);

            // Each counted game once per team.
            let counted: Vec<&Final<usize>> = games
                .iter()
                .filter(|g| g.home != g.away && g.home < n && g.away < n)
                .collect();
            let mut played: HashMap<usize, u32> = HashMap::new();
            for g in &counted {
                *played.entry(g.home).or_default() += 1;
                *played.entry(g.away).or_default() += 1;
            }
            for r in &t {
                prop_assert_eq!(r.played(), played.get(&r.team).copied().unwrap_or(0));
            }

            // Wins match losses, points match.
            let wins: u32 = t.iter().map(|r| r.wins).sum();
            let losses: u32 = t.iter().map(|r| r.losses).sum();
            prop_assert_eq!(wins, losses);
            let pf: u64 = t.iter().map(|r| r.points_for).sum();
            let pa: u64 = t.iter().map(|r| r.points_against).sum();
            prop_assert_eq!(pf, pa);

            // In order, ranks sensible, leader not behind.
            for (i, pair) in t.windows(2).enumerate() {
                let (a, b) = (&pair[0], &pair[1]);
                prop_assert!(a.cmp_place(b) != Ordering::Greater, "row {} out of order", i);
                prop_assert!(a.cmp_record(b) != Ordering::Less);
                if a.cmp_place(b) == Ordering::Equal {
                    prop_assert_eq!(a.rank, b.rank);
                } else {
                    prop_assert_eq!(Some(b.rank), u32::try_from(i + 2).ok());
                }
            }
            if let Some(first) = t.first() {
                prop_assert_eq!(first.rank, 1);
                prop_assert_eq!(first.behind_halves, 0);
            }
            for r in &t {
                if let Some(p) = r.pct_thousandths {
                    prop_assert!(p <= 1000);
                }
            }
        }
    }

    #[test]
    fn last_five_is_newest_first() {
        let g = |home: u8, away: u8, h: u32, a: u32| Final {
            home,
            away,
            home_score: h,
            away_score: a,
        };
        let games = [
            g(1, 2, 50, 40),
            g(2, 1, 50, 40),
            g(1, 3, 10, 10),
            g(3, 2, 1, 2),
            g(1, 2, 3, 1),
            g(1, 2, 3, 1),
            g(2, 1, 9, 1),
        ];
        assert_eq!(last_five(1, &games), vec!["L", "W", "W", "T", "L"]);
        assert!(last_five(9, &games).is_empty());
    }
}
