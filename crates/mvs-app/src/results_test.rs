//! (the port's own, dev) `--results-test <spec>`: the results screen opened at once on a made-up match's end, to
//! picture the podium and the end-of-game widgets of any player count without playing the match.
//!
//! Prefix a two-team spec with `loss:` for a loss by the local team, any spec with `local:` for a Local Play match.
//! The spec is `ffa:<players>` or `teams:<players>[/<teams>][@<out>]` (two teams unless given): player `i` is on
//! team `i % teams`, the local player is player 0 and its team (in free for all, the player itself) wins. `<out>`,
//! with more than two teams, is the order the losing teams went out, first out first, `,` between ticks and `+`
//! between teams out on one tick (`3,1+2`: team 3, then teams 1 and 2 together); a team it leaves out is still in at
//! the end. `#all` or `#<i>,<j>` makes those other players humans (bots otherwise), whose banners and cards have
//! toast buttons as in an online match; `!<i>[,<j>]` presses those players' toast buttons once the toast step has shown them
//! (`ResultsStart::toast`). `--fighters` names the fighters player by player (the last for the rest). The KOs,
//! damage and lives left are made up from the player's index, the same every run (a team out has none left).
//! A full spec: `teams:8/4@3,2,1#all!5`.

use mvs_sim::world::flow::PodiumEntry;
use mvs_ui::results::{EndOfGame, EogPlayer};

/// The set-up a spec names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResultsTest {
    /// Include the lobby rematch step without connecting to a server.
    pub rematch: bool,
    /// A Local Play match (the `#` humans are at this machine).
    pub local: bool,
    /// A loss from the local seat in the two-team test.
    pub loss: bool,
    pub ffa: bool,
    pub players: usize,
    pub teams: usize,
    /// The losing teams by the tick they went out, first out first (`EndOfGame::teams_out`).
    pub out: Vec<Vec<usize>>,
    /// The other players that are humans (`#`), in player order.
    pub humans: Vec<usize>,
    /// The players whose toast buttons are pressed (`!`).
    pub toast: Vec<usize>,
}

/// The made-up tick of the out order's step `k`.
fn out_tick(k: usize) -> i32 {
    600 + 300 * i32::try_from(k).unwrap_or(0)
}

impl ResultsTest {
    /// Reads `ffa:<n>` or `teams:<n>[/<t>][@<out>]`, then `[#<humans>][!<toast>]`.
    pub fn parse(v: &str) -> Result<ResultsTest, String> {
        let bad = || {
            format!("--results-test: {v} is not ffa:<players> or teams:<players>[/<teams>][@<out>][#<humans>][!<i>]")
        };
        let rematch = v.starts_with("rematch:");
        let v = v.strip_prefix("rematch:").unwrap_or(v);
        let local = v.starts_with("local:");
        let v = v.strip_prefix("local:").unwrap_or(v);
        let loss = v.starts_with("loss:");
        let v = v.strip_prefix("loss:").unwrap_or(v);
        let (v, toast) = v.split_once('!').map_or((v, None), |(s, t)| (s, Some(t)));
        let (v, humans) = v.split_once('#').map_or((v, None), |(s, h)| (s, Some(h)));
        let (v_set, out) = v.split_once('@').map_or((v, None), |(s, o)| (s, Some(o)));
        let (kind, rest) = v_set.split_once(':').ok_or_else(bad)?;
        let (n, t) = rest.split_once('/').map_or((rest, None), |(n, t)| (n, Some(t)));
        let players: usize = n.parse().map_err(|_| bad())?;
        let ffa = match kind {
            "ffa" => true,
            "teams" => false,
            _ => return Err(bad()),
        };
        let teams = if ffa { players } else { t.map_or(Ok(2), str::parse).map_err(|_| bad())? };
        if !(2..=8).contains(&players) || (ffa && t.is_some()) || (!ffa && !(2..=4.min(players)).contains(&teams)) {
            return Err(bad());
        }
        let out: Vec<Vec<usize>> = match out {
            None => Vec::new(),
            Some(o) => o
                .split(',')
                .map(|step| step.split('+').map(|t| t.parse::<usize>().map_err(|_| bad())).collect())
                .collect::<Result<_, _>>()?,
        };
        let named: Vec<usize> = out.iter().flatten().copied().collect();
        let unique = named.iter().enumerate().all(|(k, t)| !named[..k].contains(t));
        if !out.is_empty() && (ffa || teams < 3 || !unique || named.iter().any(|&t| t == 0 || t >= teams)) {
            return Err(bad());
        }
        let humans: Vec<usize> = match humans {
            None => Vec::new(),
            Some("all") => (1..players).collect(),
            Some(h) => h.split(',').map(|i| i.parse::<usize>().map_err(|_| bad())).collect::<Result<_, _>>()?,
        };
        let toast: Vec<usize> = match toast {
            None => Vec::new(),
            Some(t) => t.split(',').map(|i| i.parse::<usize>().map_err(|_| bad())).collect::<Result<_, _>>()?,
        };
        if humans.iter().any(|&i| i == 0 || i >= players) || toast.iter().any(|t| !humans.contains(t)) {
            return Err(bad());
        }
        if loss && (ffa || teams != 2) {
            return Err(bad());
        }
        Ok(ResultsTest { rematch, local, loss, ffa, players, teams, out, humans, toast })
    }

    /// The made-up match's end.
    pub fn end_of_game(&self, fighters: &[String]) -> EndOfGame {
        let fighter = |i: usize| fighters.get(i.min(fighters.len().saturating_sub(1))).cloned().unwrap_or_default();
        let duel = self.players == 2 && !self.ffa;
        let players: Vec<PodiumEntry> = (0..self.players)
            .map(|i| {
                let team = i % self.teams;
                let winner = team == usize::from(self.loss);
                let k = i32::try_from(i).unwrap_or(0);
                let ring_outs = if duel {
                    if winner { 2 } else { 1 }
                } else if winner {
                    2 + (k * 3) % 4
                } else {
                    (k * 5 + 1) % 3
                };
                let damage = 35.0 + f64::from((k * 53 + 17) % 160) + if winner { 60.0 } else { 0.0 };
                // (lives left: the winners one or two, the other teams 0 or 1, so the many-team order shows)
                let gone = self.out.iter().flatten().any(|&t| t == team);
                let score = if self.ffa {
                    if winner { 12 } else { 10 - k }
                } else if winner {
                    1 + k % 2
                } else {
                    i32::from(team % 2 == 1 && self.teams > 2 && !gone)
                };
                PodiumEntry {
                    player_index: k,
                    team_index: i32::try_from(team).unwrap_or(0),
                    ring_outs,
                    damage_dealt: mvs_sim::math::narrow(damage + 0.4),
                    falls: if duel {
                        if winner { 1 } else { 2 }
                    } else if !self.ffa && !duel {
                        1 + k % 2
                    } else {
                        0
                    },
                    score: mvs_sim::math::narrow(f64::from(score)),
                    is_winner: winner,
                    assists: if !self.ffa && !duel { k % 3 } else { 0 },
                    off_platform_ring_outs: i32::from(duel && winner),
                    assisted: 0,
                    doubles: 0,
                    dodges: if duel {
                        10 + 3 * k
                    } else if !self.ffa && !duel {
                        7 + k
                    } else {
                        0
                    },
                }
            })
            .collect();
        let names = (0..self.players)
            .map(|i| {
                if i == 0 {
                    mvs_ui::menu::custom_text::LOCAL_PLAYER_NAME.to_owned()
                } else {
                    mvs_protocol::lobby_rules::bot_name(&fighter(i))
                }
            })
            .collect();
        let info = (0..self.players)
            .map(|i| EogPlayer {
                character: fighter(i),
                bot: i != 0 && !self.humans.contains(&i),
                ..EogPlayer::default()
            })
            .collect();
        EndOfGame {
            stage: "treehouse".into(),
            seconds: 138,
            duel_tiebreak: None,
            player_stats: (0..self.players)
                .map(|i| {
                    let k = i as u32;
                    mvs_ui::results::PlayerStats {
                        hits: 17 + k * 4,
                        taken: 17 + (k ^ 1) * 4,
                        biggest_hit: 16.4 - f64::from(k % 3) * 2.1,
                        combo: 4 - (k % 3) as i32,
                        juggle: 6 + (k % 2) as i32,
                        armored: 1 - k % 2,
                        jumps: 36 - k,
                        air_jumps: 14 + k,
                    }
                })
                .collect(),
            scores: (0..self.teams)
                .map(|i| {
                    players
                        .iter()
                        .skip(i)
                        .step_by(self.teams)
                        .map(|p: &PodiumEntry| p.ring_outs)
                        .sum::<i32>()
                        .to_string()
                })
                .collect(),
            team_style: if self.ffa {
                2
            } else if duel {
                0
            } else {
                1
            },
            local_play: self.local,
            stocks: false,
            me: 0,
            spectator: false,
            players,
            names,
            info,
            arcade: None,
            modded: false,
            cards_off: false,
            teams: if !self.ffa && self.teams > 2 { u8::try_from(self.teams).unwrap_or(2) } else { 2 },
            teams_out: if !self.ffa && self.teams > 2 {
                (0..self.teams)
                    .map(|t| self.out.iter().position(|step| step.contains(&t)).map_or(-1, out_tick))
                    .collect()
            } else {
                Vec::new()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_read() {
        let set = |ffa, players, teams| ResultsTest {
            rematch: false,
            local: false,
            loss: false,
            ffa,
            players,
            teams,
            out: Vec::new(),
            humans: Vec::new(),
            toast: Vec::new(),
        };
        assert_eq!(ResultsTest::parse("ffa:8"), Ok(set(true, 8, 8)));
        assert!(ResultsTest::parse("rematch:loss:teams:4#all").unwrap().rematch);
        let local = ResultsTest::parse("local:loss:teams:2#1").unwrap();
        assert!(local.local && local.loss && local.end_of_game(&["shaggy".into()]).local_play);
        assert_eq!(ResultsTest::parse("teams:6"), Ok(set(false, 6, 2)));
        assert_eq!(ResultsTest::parse("teams:8/4"), Ok(set(false, 8, 4)));
        assert_eq!(
            ResultsTest::parse("teams:8/4@3,1+2"),
            Ok(ResultsTest { out: vec![vec![3], vec![1, 2]], ..set(false, 8, 4) })
        );
        assert!(ResultsTest::parse("teams:8/4@0").is_err(), "the winners never go out");
        assert!(ResultsTest::parse("teams:8/4@1,1").is_err());
        assert!(ResultsTest::parse("teams:8/4@4").is_err());
        assert!(ResultsTest::parse("teams:6@1").is_err(), "two teams have no out order");
        let full = ResultsTest::parse("teams:8/4@3,2,1#all!5").unwrap();
        assert_eq!((full.humans, full.toast), ((1..8).collect(), vec![5]));
        assert_eq!(ResultsTest::parse("ffa:8#all!5,3").unwrap().toast, [5, 3]);
        let some = ResultsTest::parse("ffa:6#2,4").unwrap();
        assert_eq!((some.humans, some.toast), (vec![2, 4], vec![]));
        assert!(ResultsTest::parse("ffa:6#0").is_err(), "the local player is no other");
        assert!(ResultsTest::parse("ffa:6#2!3").is_err(), "a bot's banner has no button");
        assert!(ResultsTest::parse("teams:9").is_err());
        assert!(ResultsTest::parse("ffa:6/3").is_err());
        assert!(ResultsTest::parse("solo:2").is_err());
    }

    #[test]
    fn the_local_team_wins() {
        let eog = ResultsTest::parse("teams:8/4").unwrap().end_of_game(&["shaggy".into()]);
        assert_eq!(eog.teams, 4);
        let won: Vec<usize> = (0..8).filter(|&i| eog.players[i].is_winner).collect();
        assert_eq!(won, vec![0, 4]);
        assert_eq!(eog.teams_out, vec![-1; 4]);
        let eog = ResultsTest::parse("teams:8/4@3,1+2").unwrap().end_of_game(&["shaggy".into()]);
        assert_eq!(eog.teams_out, vec![-1, 900, 900, 600]);
        let eog = ResultsTest::parse("ffa:5#2").unwrap().end_of_game(&["shaggy".into()]);
        assert_eq!(eog.info.iter().map(|p| p.bot).collect::<Vec<_>>(), [false, true, false, true, true]);
    }
}
