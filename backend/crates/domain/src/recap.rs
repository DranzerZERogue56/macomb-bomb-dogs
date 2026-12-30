//! The short write-up under a finished game, and the running score on the
//! play-by-play (design §13p). Pure: the API gathers the numbers.

/// One team's part of a finished game.
#[derive(Debug, Clone)]
pub struct Side {
    pub name: String,
    pub score: i64,
    /// Top scorer and their points, if anyone scored.
    pub top: Option<(String, i64)>,
}

/// Points per quarter: (label, home, away).
pub type Quarter = (String, i64, i64);

/// Two or three plain sentences, e.g.
/// "Gary Bulldogs beat Macomb Bomb Dogs 151-128. Jordan S. led Gary Bulldogs
/// with 31 points; Sam T. had 24 for Macomb Bomb Dogs. Gary Bulldogs won Q3
/// 40-22 to pull away."
pub fn recap(home: &Side, away: &Side, quarters: &[Quarter]) -> String {
    let mut out = Vec::new();
    let home_won = home.score > away.score;
    let (w, l) = if home_won { (home, away) } else { (away, home) };
    let margin = w.score.saturating_sub(l.score);
    if margin == 0 {
        out.push(format!(
            "{} and {} finished level at {}-{}.",
            home.name, away.name, home.score, away.score
        ));
    } else {
        let verb = match margin {
            1..=3 => "edged",
            20.. => "rolled past",
            _ => "beat",
        };
        out.push(format!(
            "{} {verb} {} {}-{}.",
            w.name, l.name, w.score, l.score
        ));
    }

    if margin == 0 {
        let had: Vec<String> = [home, away]
            .iter()
            .filter_map(|s| {
                s.top
                    .as_ref()
                    .map(|(n, p)| format!("{n} had {} for {}", points(*p), s.name))
            })
            .collect();
        if !had.is_empty() {
            out.push(format!("{}.", had.join("; ")));
        }
        return out.join(" ");
    }
    match (&w.top, &l.top) {
        (Some((wn, wp)), Some((ln, lp))) => out.push(format!(
            "{wn} led {} with {}; {ln} had {} for {}.",
            w.name,
            points(*wp),
            points(*lp),
            l.name
        )),
        (Some((wn, wp)), None) => out.push(format!("{wn} led {} with {}.", w.name, points(*wp))),
        (None, Some((ln, lp))) => out.push(format!("{ln} had {} for {}.", points(*lp), l.name)),
        (None, None) => {}
    }

    // The quarter the winner won by the most, if it really mattered.
    {
        let best = quarters
            .iter()
            .map(|(label, h, a)| {
                let (wq, lq) = if home_won { (*h, *a) } else { (*a, *h) };
                (label, wq, lq, wq.saturating_sub(lq))
            })
            .filter(|q| q.3 >= 5)
            // The first of equal quarters wins, so the story reads in order.
            .fold(None::<(&String, i64, i64, i64)>, |best, q| match best {
                Some(b) if b.3 >= q.3 => Some(b),
                _ => Some(q),
            });
        if let Some((label, wq, lq, _)) = best {
            let how = if margin <= 3 {
                "to build the lead they held on to"
            } else {
                "to pull away"
            };
            out.push(format!("{} won {label} {wq}-{lq} {how}.", w.name));
        }
    }
    out.join(" ")
}

fn points(n: i64) -> String {
    if n == 1 {
        "1 point".to_owned()
    } else {
        format!("{n} points")
    }
}

/// Adds up the score after each basket: `(home_side, points)` in order in,
/// `(home, away)` after each out.
pub fn running(plays: &[(bool, i64)]) -> Vec<(i64, i64)> {
    let mut home = 0_i64;
    let mut away = 0_i64;
    plays
        .iter()
        .map(|(is_home, pts)| {
            if *is_home {
                home = home.saturating_add(*pts);
            } else {
                away = away.saturating_add(*pts);
            }
            (home, away)
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn side(name: &str, score: i64, top: Option<(&str, i64)>) -> Side {
        Side {
            name: name.into(),
            score,
            top: top.map(|(n, p)| (n.into(), p)),
        }
    }

    fn q(l: &str, h: i64, a: i64) -> Quarter {
        (l.into(), h, a)
    }

    #[test]
    fn blowout_names_the_quarter() {
        let text = recap(
            &side("Macomb Bomb Dogs", 128, Some(("Sam T.", 24))),
            &side("Gary Bulldogs", 151, Some(("Jordan S.", 31))),
            &[
                q("Q1", 30, 32),
                q("Q2", 35, 37),
                q("Q3", 22, 40),
                q("Q4", 41, 42),
            ],
        );
        assert_eq!(
            text,
            "Gary Bulldogs rolled past Macomb Bomb Dogs 151-128. Jordan S. led Gary Bulldogs with 31 points; Sam T. had 24 points for Macomb Bomb Dogs. Gary Bulldogs won Q3 40-22 to pull away."
        );
    }

    #[test]
    fn close_game_and_no_big_quarter() {
        let text = recap(
            &side("Falcons", 60, Some(("Ann B.", 1))),
            &side("Showtime", 58, None),
            &[
                q("Q1", 15, 14),
                q("Q2", 15, 15),
                q("Q3", 15, 14),
                q("Q4", 15, 15),
            ],
        );
        assert_eq!(
            text,
            "Falcons edged Showtime 60-58. Ann B. led Falcons with 1 point."
        );
    }

    #[test]
    fn close_game_with_a_big_quarter() {
        let text = recap(
            &side("Falcons", 60, None),
            &side("Showtime", 58, None),
            &[
                q("Q1", 20, 10),
                q("Q2", 10, 20),
                q("Q3", 20, 10),
                q("Q4", 10, 18),
            ],
        );
        assert_eq!(
            text,
            "Falcons edged Showtime 60-58. Falcons won Q1 20-10 to build the lead they held on to."
        );
    }

    #[test]
    fn level_game() {
        let text = recap(
            &side("A", 50, None),
            &side("B", 50, Some(("C D.", 20))),
            &[],
        );
        assert_eq!(
            text,
            "A and B finished level at 50-50. C D. had 20 points for B."
        );
    }

    #[test]
    fn running_score() {
        assert_eq!(
            running(&[(true, 2), (false, 3), (true, 1)]),
            vec![(2, 0), (2, 3), (3, 3)]
        );
    }

    proptest! {
        #[test]
        fn running_ends_at_the_totals(plays in proptest::collection::vec((any::<bool>(), 1_i64..=3), 0..200)) {
            let r = running(&plays);
            let home: i64 = plays.iter().filter(|p| p.0).map(|p| p.1).sum();
            let away: i64 = plays.iter().filter(|p| !p.0).map(|p| p.1).sum();
            prop_assert_eq!(r.last().copied().unwrap_or((0, 0)), (home, away));
            prop_assert_eq!(r.len(), plays.len());
        }

        #[test]
        fn recap_always_names_both_teams(h in 0_i64..200, a in 0_i64..200) {
            let text = recap(&side("Home", h, None), &side("Away", a, None), &[]);
            prop_assert!(text.contains("Home") && text.contains("Away"));
        }
    }
}
