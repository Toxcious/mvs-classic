//! The port's own matches of 3 or 4 teams (`MatchSetup::teams`): each team's pool of shared lives (the rules'
//! ring-outs to win) played to one team left, a team going out with a member still in play, the match point of the
//! last two teams, the clock's end (the most lives left, then the damage), the stock rule with three teams, the Free
//! For All starts, and a set-up without `teams` as before. On fresh Worlds; without a store they check nothing.

use mvs_sim::events::Event;
use mvs_sim::fighter::FighterId;
use mvs_sim::setup::{self as S, MatchPlayer, MatchSetup, Rules, TeamStyle};
use mvs_sim::world::{flow, starts};
use mvs_sim::{InputState, Real};
use mvs_sim_trace::harness::{self, Harness};

const CAST: [&str; 2] = ["shaggy", "superman"];

/// A Versus match of `teams` (each player's team), with `teams.len()` players.
fn setup(count: Option<u8>, teams: &[u8], to_win: Real, duration: Real, stocks: bool) -> MatchSetup {
    MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        teams: count,
        players: teams
            .iter()
            .enumerate()
            .map(|(i, &t)| MatchPlayer {
                bot: false,
                character: Some(CAST[i % 2].to_owned()),
                team: Some(t),
                ..MatchPlayer::default()
            })
            .collect(),
        rules: Some(Rules { knockouts_to_win: to_win, duration, stocks }),
        ..MatchSetup::default()
    }
}

fn landed(s: &MatchSetup) -> Option<Harness> {
    let mut h = harness::fresh(s, 5)?;
    idle(&mut h, 90);
    Some(h)
}

fn idle(h: &mut Harness, n: usize) {
    let none = vec![InputState::default(); h.w.players.len()];
    for _ in 0..n {
        h.step(&none);
    }
}

/// Fighter `n` thrown far past the blast box and the step that rings it out; the events of that step.
fn ring_out(h: &mut Harness, n: usize) -> Vec<Event> {
    let f = h.fighter(n);
    assert_eq!(h.w.fighter(f).life.dead, 0.0, "fighter {n} is in play before its ring-out");
    let (x, y) = (h.w.fighter(f).body.x, mvs_sim::fighter::actor_y(&h.w, f));
    mvs_sim::fighter::moves::recall_move(&mut h.w, f, x + 30000.0, y);
    h.w.events.clear();
    idle(h, 1);
    assert!(h.w.fighter(f).life.dead != 0.0, "fighter {n} is rung out");
    std::mem::take(&mut h.w.events)
}

/// Ring-outs of fighter `n` until it respawns: one ring-out, then the respawn.
fn ring_out_and_back(h: &mut Harness, n: usize) -> Vec<Event> {
    let ev = ring_out(h, n);
    idle(h, 200);
    assert_eq!(h.w.fighter(h.fighter(n)).life.dead, 0.0, "fighter {n} is back");
    ev
}

fn lives(h: &Harness) -> Vec<Real> {
    h.w.flow.team_knockouts.clone()
}

fn match_points(ev: &[Event]) -> Vec<i32> {
    ev.iter()
        .filter_map(|e| match e {
            Event::MatchPoint { team } => Some(*team),
            _ => None,
        })
        .collect()
}

fn out_for_good(h: &Harness, f: FighterId) -> bool {
    h.w.fighter(f).life.dead == Real::INFINITY
}

#[test]
fn three_teams_play_their_pools_to_one_team_left() {
    let s = setup(Some(3), &[0, 0, 1, 1, 2, 2], 2.0, 0.0, false);
    assert_eq!(S::team_count(&s), 3);
    assert!(S::team_pools(&s) && S::many_teams(&s));
    let Some(mut h) = landed(&s) else { return };
    assert_eq!(lives(&h), vec![2.0, 2.0, 2.0], "each team starts with the ring-outs to win");
    // Team 0's first life: its pool down to 1, the HUD's TeamScore carries it.
    let ev = ring_out_and_back(&mut h, 0);
    assert!(ev.iter().any(|e| matches!(e, Event::TeamScore { team: 0, score, .. } if *score == 1.0)));
    assert!(match_points(&ev).is_empty(), "three teams left: no match point");
    // Its second, by the other member: the team is out and its member still in play is abducted.
    let ev = ring_out(&mut h, 1);
    assert_eq!(lives(&h), vec![0.0, 2.0, 2.0]);
    assert!(flow::pool_out(&h.w, 0) && flow::team_out(&h.w, 0) && !flow::team_out(&h.w, 1));
    assert!(ev.iter().any(|e| matches!(e, Event::Abduct { fighter: 0 })), "the member in play is abducted");
    assert!(match_points(&ev).is_empty(), "two teams left, neither on its last life");
    assert!(!h.w.flow.match_over);
    idle(&mut h, 400);
    let (a, b) = (h.fighter(0), h.fighter(1));
    assert!(out_for_good(&h, a) && h.w.fighter(a).life.abducted, "the abducted member stays out");
    assert!(out_for_good(&h, b), "the rung out member never respawns");
    // Team 1 down to its last life: team 2 on match point.
    let ev = ring_out_and_back(&mut h, 2);
    assert_eq!(match_points(&ev), vec![2]);
    // Team 1 out: one team left, team 2 wins.
    let ev = ring_out(&mut h, 3);
    assert!(h.w.flow.match_over, "one team left: the match is over");
    assert_eq!(h.w.flow.winning_team, 2);
    assert!(ev.iter().any(|e| matches!(e, Event::MatchOver { team: 2 })));
    assert_eq!(lives(&h), vec![0.0, 0.0, 2.0]);
}

#[test]
fn four_teams_put_the_last_two_on_match_point_together() {
    let s = setup(Some(4), &[0, 1, 2, 3], 1.0, 0.0, false);
    let Some(mut h) = landed(&s) else { return };
    assert_eq!(lives(&h), vec![1.0; 4]);
    let ev = ring_out(&mut h, 0);
    assert!(match_points(&ev).is_empty(), "three teams left");
    idle(&mut h, 200);
    assert!(out_for_good(&h, h.fighter(0)), "a team out does not respawn");
    // Two teams left, both on their last life: each is on match point.
    let ev = ring_out(&mut h, 1);
    assert_eq!(match_points(&ev), vec![2, 3]);
    let _ = ring_out(&mut h, 3);
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 2);
}

#[test]
fn the_clock_gives_the_most_lives_left_then_the_least_damage() {
    let run = |hurt: [Real; 3]| -> Option<i32> {
        let s = setup(Some(3), &[0, 1, 2], 3.0, 30.0, false);
        let mut h = landed(&s)?;
        flow::start_match(&mut h.w);
        ring_out_and_back(&mut h, 0);
        ring_out_and_back(&mut h, 0);
        ring_out_and_back(&mut h, 1);
        ring_out_and_back(&mut h, 2);
        assert_eq!(lives(&h), vec![1.0, 2.0, 2.0]);
        for (n, d) in hurt.into_iter().enumerate() {
            let f = h.fighter(n);
            h.w.fighter_mut(f).stats.damage = d;
        }
        idle(&mut h, 30 * 60);
        assert!(h.w.flow.match_over, "the clock ended the match");
        Some(h.w.flow.winning_team)
    };
    let Some(first) = run([0.0, 50.0, 20.0]) else { return };
    assert_eq!(first, 2, "teams 1 and 2 tie on lives: the lower damage wins");
    assert_eq!(run([0.0, 20.0, 50.0]), Some(1));
}

#[test]
fn stock_mode_with_three_teams_keeps_each_players_lives() {
    let s = setup(Some(3), &[0, 1, 2], 2.0, 0.0, true);
    assert!(!S::team_pools(&s), "the stock rule has no team pools");
    let Some(mut h) = landed(&s) else { return };
    assert_eq!(h.w.flow.stocks, Some(vec![2, 2, 2]));
    ring_out_and_back(&mut h, 0);
    let ev = ring_out(&mut h, 0);
    assert!(flow::team_out(&h.w, 0) && !flow::pool_out(&h.w, 0));
    assert!(match_points(&ev).is_empty(), "two teams left with two lives each");
    let ev = ring_out_and_back(&mut h, 1);
    assert_eq!(match_points(&ev), vec![2], "team 1 on its last life: team 2 on match point");
    let _ = ring_out(&mut h, 1);
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 2);
}

#[test]
fn more_than_two_teams_take_the_free_for_all_starts() {
    let s = setup(Some(3), &[0, 0, 1, 1, 2, 2], 2.0, 0.0, false);
    assert_eq!(S::start_style(&s), TeamStyle::FreeForAll);
    let Some(h) = harness::fresh(&s, 5) else { return };
    let ns: Vec<usize> = (0..6).collect();
    let tag = S::START_TAGS[TeamStyle::FreeForAll as usize];
    let want = starts::match_starts(&h.w.data.stage, starts::StartKind::Spawn, tag, &ns).expect("the starts");
    assert_eq!(h.w.stage.spawns, want);
}

#[test]
fn a_set_up_without_teams_plays_two_teams_on_points() {
    let s = setup(None, &[0, 1, 0, 1], 2.0, 0.0, false);
    assert_eq!(S::team_count(&s), 2);
    assert!(!S::team_pools(&s) && !S::many_teams(&s));
    assert_eq!(S::start_style(&s), TeamStyle::TwoVsTwo);
    let two = MatchSetup { teams: Some(2), ..s.clone() };
    assert!(S::team_count(&two) == 2 && !S::many_teams(&two));
    let Some(mut h) = landed(&s) else { return };
    assert_eq!(lives(&h), vec![0.0, 0.0], "points from 0");
    // A ring-out with no attacker scores for the other team.
    let ev = ring_out_and_back(&mut h, 0);
    assert!(ev.iter().any(|e| matches!(e, Event::TeamScore { team: 1, score, .. } if *score == 1.0)));
    assert_eq!(match_points(&ev), vec![1]);
    let _ = ring_out(&mut h, 2);
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 1);
}
