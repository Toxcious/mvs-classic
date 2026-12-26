//! TimeUp's tiebreak in a level 1v1 and a scoreless Free For All (`world/flow.rs`). Both need the dev store,
//! the duel also needs the baseline.

use mvs_sim::events::{Event, Tiebreak};
use mvs_sim_trace::harness;

/// The tiebreak of the match's TimeUp with this score and these damages set on the frame before it.
fn at_time_up(score: [f32; 2], damage: [f32; 2]) -> Option<Option<Tiebreak>> {
    let name = "m6-timeout";
    let time_up = |w: &mvs_sim::World| {
        let w = &mut w.clone();
        w.step(&[Default::default(), Default::default()]);
        w.events.iter().any(|e| matches!(e, Event::TimeUp { .. }))
    };
    let mut h = harness::at_baseline_where(name, 0, |w| w.flow.match_started && time_up(w))?;
    h.w.flow.team_knockouts = score.to_vec();
    for (n, d) in damage.into_iter().enumerate() {
        let f = h.fighter(n);
        h.w.fighter_mut(f).stats.damage = d;
    }
    h.step_recorded();
    let e = h.w.events.iter().find_map(|e| if let Event::TimeUp { tiebreak } = *e { Some(tiebreak) } else { None });
    Some(e.expect("the clock ran out"))
}

#[test]
fn a_level_duel_names_what_decided_it() {
    let Some(level) = at_time_up([1.0, 1.0], [40.0, 12.0]) else { return };
    assert_eq!(level, Some(Tiebreak::LowerDamage));
    assert_eq!(at_time_up([1.0, 1.0], [30.0, 30.0]), Some(Some(Tiebreak::TeamOrder)));
    assert_eq!(at_time_up([2.0, 1.0], [40.0, 12.0]), Some(None));
}

/// A fall each with no attacker leaves every player on zero points. The empty fourth score slot in a custom
/// lobby would beat them all on falls. A tie goes to the first player. One credited KO gives the last player the win.
#[test]
fn an_ffa_timeout_names_a_player_even_without_points() {
    use mvs_sim::setup::{MATCH_START_TICKS, MatchPlayer, MatchSetup, Rules, TeamStyle};
    use mvs_sim::world::flow;

    for local_play in [false, true] {
        for (n, credit) in [(2, false), (3, false), (4, false), (2, true), (3, true), (4, true)] {
            let setup = MatchSetup {
                team_style: TeamStyle::FreeForAll,
                players: vec![MatchPlayer::default(); n],
                rules: Some(Rules { knockouts_to_win: 0.0, duration: 5.0, stocks: false }),
                flow: true,
                local_play,
                ..MatchSetup::default()
            };
            let Some(mut h) = harness::fresh(&setup, 5) else { return };
            let idle = vec![mvs_sim::input::NO_INPUT; n];
            for _ in 0..MATCH_START_TICKS {
                h.step(&idle);
            }
            assert!(h.w.flow.match_started);
            if credit {
                let (loser, attacker) = (h.fighter(0), h.fighter(n - 1));
                h.w.fighter_mut(loser).attackers.most_recent_attacker = Some(attacker);
            }
            for f in h.w.players.clone() {
                let x = h.w.fighter(f).body.x;
                let y = mvs_sim::fighter::actor_y(&h.w, f);
                mvs_sim::fighter::moves::recall_move(&mut h.w, f, x + 30000.0, y);
            }
            for _ in 0..5 * 60 {
                h.w.events.clear();
                h.step(&idle);
                if h.w.flow.match_over {
                    break;
                }
            }
            assert!(h.w.events.iter().any(|e| matches!(e, Event::TimeUp { .. })));
            let podium = flow::podium_data(&h.w);
            let winner = if credit { n - 1 } else { 0 };
            assert!(podium.iter().all(|p| p.falls == 1));
            assert_eq!(podium[n - 1].ring_outs, i32::from(credit));
            assert_eq!(podium[winner].score > 0.0, credit);
            assert_eq!(h.w.flow.winning_team, i32::try_from(winner).unwrap(), "{n} players, local_play={local_play}");
            assert!(podium.iter().enumerate().all(|(i, p)| p.is_winner == (i == winner)));
        }
    }
}
