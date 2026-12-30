//! League leaders (design §13q): per-game averages, only for players who
//! played at least half of their team's finished games. Whole numbers only:
//! averages are kept in tenths.
use std::cmp::Ordering;

/// One player's season so far.
#[derive(Debug, Clone)]
pub struct Candidate<K> {
    pub key: K,
    pub name: String,
    /// Finished games their team has played.
    pub team_games: u32,
    /// Finished games they played in.
    pub played: u32,
    pub total: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leader<K> {
    pub key: K,
    pub name: String,
    pub total: u32,
    pub played: u32,
    /// Per game, in tenths (125 is 12.5), rounded half up.
    pub per_game_tenths: u32,
}

/// Whether they played enough to be ranked.
pub fn qualifies<K>(c: &Candidate<K>) -> bool {
    c.played > 0 && c.team_games > 0 && c.played.saturating_mul(2) >= c.team_games
}

/// Tenths per game, rounded half up.
pub fn tenths(total: u32, played: u32) -> u32 {
    if played == 0 {
        return 0;
    }
    let num = u64::from(total)
        .saturating_mul(20)
        .saturating_add(u64::from(played));
    let den = u64::from(played).saturating_mul(2);
    u32::try_from(num.checked_div(den).unwrap_or(0)).unwrap_or(u32::MAX)
}

/// Exact comparison of total/played without dividing.
fn cmp_rate(a: (u32, u32), b: (u32, u32)) -> Ordering {
    (u64::from(a.0).saturating_mul(u64::from(b.1)))
        .cmp(&u64::from(b.0).saturating_mul(u64::from(a.1)))
}

/// The top `n` by per-game average; ties by total, then name. Players with
/// nothing yet are left off.
pub fn top<K: Clone>(candidates: &[Candidate<K>], n: usize) -> Vec<Leader<K>> {
    let mut ranked: Vec<&Candidate<K>> = candidates
        .iter()
        .filter(|c| qualifies(c) && c.total > 0)
        .collect();
    ranked.sort_by(|a, b| {
        cmp_rate((b.total, b.played), (a.total, a.played))
            .then(b.total.cmp(&a.total))
            .then_with(|| a.name.cmp(&b.name))
    });
    ranked
        .into_iter()
        .take(n)
        .map(|c| Leader {
            key: c.key.clone(),
            name: c.name.clone(),
            total: c.total,
            played: c.played,
            per_game_tenths: tenths(c.total, c.played),
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn c(key: u8, name: &str, team_games: u32, played: u32, total: u32) -> Candidate<u8> {
        Candidate {
            key,
            name: name.into(),
            team_games,
            played,
            total,
        }
    }

    #[test]
    fn half_the_games_is_enough_less_is_not() {
        let list = [
            c(1, "A", 10, 5, 100),
            c(2, "B", 10, 4, 200),
            c(3, "C", 9, 5, 10),
        ];
        let t = top(&list, 5);
        assert_eq!(t.iter().map(|l| l.key).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(t[0].per_game_tenths, 200);
    }

    #[test]
    fn ties_go_to_total_then_name() {
        let list = [
            c(1, "Zed", 10, 5, 50),
            c(2, "Amy", 10, 10, 100),
            c(3, "Bo", 10, 10, 100),
        ];
        let t = top(&list, 5);
        assert_eq!(t.iter().map(|l| l.key).collect::<Vec<_>>(), vec![2, 3, 1]);
    }

    #[test]
    fn rounding() {
        assert_eq!(tenths(25, 2), 125);
        assert_eq!(tenths(1, 3), 3);
        assert_eq!(tenths(2, 3), 7);
        assert_eq!(tenths(0, 0), 0);
    }

    proptest! {
        #[test]
        fn never_shows_someone_under_the_minimum(
            list in proptest::collection::vec((0_u32..40, 0_u32..40, 0_u32..2000), 0..60),
            n in 0_usize..10,
        ) {
            let cands: Vec<Candidate<usize>> = list
                .iter()
                .enumerate()
                .map(|(i, (t, p, total))| c_any(i, *t, *p, *total))
                .collect();
            let t = top(&cands, n);
            prop_assert!(t.len() <= n);
            for l in &t {
                let src = &cands[l.key];
                prop_assert!(src.played.saturating_mul(2) >= src.team_games && src.played > 0);
            }
            for w in t.windows(2) {
                prop_assert!(cmp_rate((w[0].total, w[0].played), (w[1].total, w[1].played)) != Ordering::Less);
            }
        }
    }

    fn c_any(i: usize, team_games: u32, played: u32, total: u32) -> Candidate<usize> {
        Candidate {
            key: i,
            name: format!("P{i}"),
            team_games,
            played,
            total,
        }
    }
}
