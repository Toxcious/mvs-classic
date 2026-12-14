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

/// The tick each team went out (`teams_out`), for the results' places: three teams out one after another, the last
/// team left the winner and never out.
#[test]
fn the_teams_go_out_in_order() {
    let s = setup(Some(4), &[0, 1, 2, 3], 1.0, 0.0, false);
    let Some(mut h) = landed(&s) else { return };
    assert_eq!(h.w.flow.teams_out, Some(vec![-1; 4]), "every team in");
    let mut ticks = Vec::new();
    for n in [2, 0, 1] {
        let _ = ring_out(&mut h, n);
        ticks.push(h.w.flow.tick);
        idle(&mut h, 20);
    }
    assert!(h.w.flow.match_over && h.w.flow.winning_team == 3);
    let out = h.w.flow.teams_out.clone().expect("the record");
    assert_eq!(out, vec![ticks[1], ticks[2], ticks[0], -1]);
    assert!(out[2] < out[0] && out[0] < out[1], "team 2 out first, then 0, then 1");
}

/// Two teams rung out on one step go out on one tick: a tie.
#[test]
fn two_teams_out_on_one_tick_tie() {
    let s = setup(Some(4), &[0, 1, 2, 3], 1.0, 0.0, false);
    let Some(mut h) = landed(&s) else { return };
    for n in [0, 1] {
        let f = h.fighter(n);
        let (x, y) = (h.w.fighter(f).body.x, mvs_sim::fighter::actor_y(&h.w, f));
        mvs_sim::fighter::moves::recall_move(&mut h.w, f, x + 30000.0, y);
    }
    idle(&mut h, 1);
    let both = h.w.flow.tick;
    assert!(!h.w.flow.match_over, "two teams left");
    idle(&mut h, 20);
    let _ = ring_out(&mut h, 2);
    let last = h.w.flow.tick;
    assert!(h.w.flow.match_over && h.w.flow.winning_team == 3);
    assert_eq!(h.w.flow.teams_out, Some(vec![both, both, last, -1]));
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
    let last = h.w.flow.tick;
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 2);
    let out = h.w.flow.teams_out.clone().expect("the record");
    assert!(out[0] > 0 && out[0] < last && out[1] == last && out[2] == -1, "a team out with its last member");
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
    assert_eq!(h.w.flow.teams_out, None, "no out record");
    // A ring-out with no attacker scores for the other team.
    let ev = ring_out_and_back(&mut h, 0);
    assert!(ev.iter().any(|e| matches!(e, Event::TeamScore { team: 1, score, .. } if *score == 1.0)));
    assert_eq!(match_points(&ev), vec![1]);
    let _ = ring_out(&mut h, 2);
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 1);
}

/// Fighter `by` put 10 ticks still, then its jab (4 ticks) on fighter `on` 150 in front of it, 50 ticks in all
/// (inside an abduction's second): the damage fighter `on` took.
fn jab_on(h: &mut Harness, by: usize, on: usize) -> Real {
    let (a, v) = (h.fighter(by), h.fighter(on));
    let (ax, ay, side) = (h.w.fighter(a).body.x, h.w.fighter(a).body.y, h.w.fighter(a).body.facing_dir);
    let b = &mut h.w.fighter_mut(v).body;
    (b.x, b.prev_x, b.y, b.prev_y, b.vx, b.vy) = (ax + side * 150.0, ax + side * 150.0, ay, ay, 0.0, 0.0);
    let was = h.w.fighter(v).stats.damage;
    let jab = InputState { attack: true, ..InputState::default() };
    let none = InputState::default();
    for t in 0..50 {
        let mut i = vec![none; h.w.players.len()];
        if (10..14).contains(&t) {
            i[by] = jab;
        }
        h.step(&i);
    }
    h.w.fighter(v).stats.damage - was
}

/// The Abduct events of fighter id `id` in `ev`.
fn abducts(ev: &[Event], id: i32) -> usize {
    ev.iter().filter(|e| matches!(e, Event::Abduct { fighter } if *fighter == id)).count()
}

/// A member holding an item when its team goes out: at the end of its abduction's second it lets the item go, as a
/// rung-out fighter does (`blast::defeat_releases`); the item stays in play, free.
#[test]
fn a_member_leaving_with_its_team_drops_its_item() {
    let mut s = setup(Some(3), &[0, 0, 1, 2], 1.0, 0.0, false);
    s.mutators.push("Mutator_RandomItemSpawns".to_owned());
    let Some(mut h) = landed(&s) else { return };
    let b = h.fighter(1);
    let rock = h.w.lit("Item_Rock_C");
    let it = mvs_sim::world::items::spawn_and_equip_item(&mut h.w, b, rock).expect("the rock spawns");
    idle(&mut h, 5);
    assert_eq!(h.w.fighter(b).items.held_item, Some(it), "the member holds the rock");
    let ev = ring_out(&mut h, 0);
    assert!(flow::pool_out(&h.w, 0) && abducts(&ev, h.w.fighter(b).id) == 1, "team 0 out, its member abducted");
    idle(&mut h, 30);
    assert_eq!(h.w.fighter(b).items.held_item, Some(it), "held through the second");
    idle(&mut h, 40);
    assert!(out_for_good(&h, b) && h.w.fighter(b).life.abducted);
    assert_eq!(h.w.fighter(b).items.held_item, None, "the abducted member holds nothing");
    let i = h.w.actors.items.get(it).expect("the rock is still in play");
    assert!(!i.dead && i.holder == -1, "the rock is free");
    idle(&mut h, 20);
    assert!(!h.w.actors.items.get(it).expect("the rock").held, "past its release's Delay(0.1)");
}

/// An out team's member in its abduction's second takes no hit (damage-disabled) and deals none (no input), so it
/// can ring out nobody; the same jabs land on a member of a team still in.
#[test]
fn an_out_teams_member_takes_and_deals_no_hit_in_its_second() {
    let s = setup(Some(3), &[0, 0, 1, 2], 1.0, 0.0, false);
    let run = |out: bool, by: usize, on: usize| -> Option<Real> {
        let mut h = landed(&s)?;
        if out {
            let _ = ring_out(&mut h, 0);
            let b = h.fighter(1);
            assert!(h.w.fighter(b).invuln.damage_disabled, "damage-disabled from the moment its team is out");
            assert!(!mvs_sim::fighter::moves::input_enabled(&h.w, b), "no input from that moment");
        }
        let d = jab_on(&mut h, by, on);
        if out {
            assert_eq!(h.w.fighter(h.fighter(1)).life.dead, 0.0, "still inside the second");
        }
        Some(d)
    };
    // Fighter 2 (Shaggy) on fighter 1 (Superman), and fighter 1 on fighter 2.
    let Some(hit) = run(false, 2, 1) else { return };
    assert!(hit > 0.0, "the jab lands on a member of a team still in");
    assert_eq!(run(true, 2, 1), Some(0.0), "the out team's member takes no hit");
    let Some(dealt) = run(false, 1, 2) else { return };
    assert!(dealt > 0.0, "its jab lands while its team is in");
    assert_eq!(run(true, 1, 2), Some(0.0), "the out team's member deals no hit");
}

/// The match ending inside an out team's abduction second: HandleWinLoss abducts the losers still in play but not the
/// member already being abducted: one effect, one tail.
#[test]
fn the_match_ending_inside_the_second_abducts_once() {
    let s = setup(Some(3), &[0, 0, 1, 2], 1.0, 0.0, false);
    let Some(mut h) = landed(&s) else { return };
    let b = h.fighter(1);
    let id = h.w.fighter(b).id;
    let mut ev = ring_out(&mut h, 0);
    idle(&mut h, 20);
    ev.append(&mut h.w.events);
    ev.extend(ring_out(&mut h, 2));
    assert!(h.w.flow.match_over && h.w.flow.winning_team == 2, "one team left: team 2 wins");
    idle(&mut h, 100);
    ev.append(&mut h.w.events);
    assert_eq!(abducts(&ev, id), 1, "one abduction of the out team's member");
    assert!(out_for_good(&h, b) && h.w.fighter(b).life.abducted);
}

/// The last two teams going out on the same tick: the fighter checked first goes out first, which leaves the other
/// team alone with lives: the winner, as the two-team build's same-tick ring-outs (its second ring-out comes after
/// HandleWinLoss and takes no life).
#[test]
fn two_teams_out_on_the_same_tick_give_the_win_to_the_later_one() {
    let s = setup(Some(3), &[0, 1, 2], 1.0, 0.0, false);
    let Some(mut h) = landed(&s) else { return };
    let _ = ring_out(&mut h, 0);
    idle(&mut h, 200);
    for n in [1, 2] {
        let f = h.fighter(n);
        let (x, y) = (h.w.fighter(f).body.x, mvs_sim::fighter::actor_y(&h.w, f));
        mvs_sim::fighter::moves::recall_move(&mut h.w, f, x + 30000.0, y);
    }
    h.w.events.clear();
    idle(&mut h, 1);
    assert!(h.w.fighter(h.fighter(1)).life.dead != 0.0 && h.w.fighter(h.fighter(2)).life.dead != 0.0);
    assert!(h.w.flow.match_over);
    assert_eq!(h.w.flow.winning_team, 2, "fighter 1 checked first: team 1 out first, team 2 left");
    assert_eq!(lives(&h), vec![0.0, 0.0, 1.0], "the later ring-out, behind HandleWinLoss, takes no life");
    let overs = h.w.events.iter().filter(|e| matches!(e, Event::MatchOver { .. })).count();
    assert_eq!(overs, 1);
}
