//! BaseFighter closes DoubleJumpAvailable again on a double jump. Two copies of Buff_Perk_JumpCount
//! give both teammates a third jump without needing an airborne hit.

use mvs_sim::fighter::{cap_radius, moves, set_grounded};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup, TeamStyle};
use mvs_sim_trace::harness::{self, Harness};

const JUMP: InputState = InputState { jump: true, ..NO_INPUT };

fn stacked_team() -> Option<Harness> {
    let ally = MatchPlayer {
        character: Some("shaggy".to_owned()),
        team: Some(0),
        perks: vec!["Perk_General_JumpCount".to_owned()],
        ..MatchPlayer::default()
    };
    let foe = MatchPlayer { character: Some("shaggy".to_owned()), team: Some(1), ..MatchPlayer::default() };
    let setup = MatchSetup {
        team_style: TeamStyle::TwoVsTwo,
        players: vec![ally.clone(), foe.clone(), ally, foe],
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..120 {
        h.step(&[NO_INPUT; 4]);
    }
    for f in [h.fighter(0), h.fighter(2)] {
        assert!(h.w.fighter(f).body.on_floor);
        assert_eq!(moves::max_jumps(&h.w, f), 3.0);
    }
    // The second ally has a long-running Lab clock. Each float32 step adds 0.015625 there.
    let ready = h.fighter(2);
    h.w.fighter_mut(ready).clock.time = 40_000.0;
    Some(h)
}

fn check_gate(mut h: Harness, delay: i32) {
    let (early, ready) = (h.fighter(0), h.fighter(2));
    for f in [early, ready] {
        assert_eq!(h.w.fighter(f).jump.jumps, 2);
    }
    for _ in 1..delay - 1 {
        h.step(&[NO_INPUT; 4]);
    }
    h.step(&[JUMP, NO_INPUT, NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(early).jump.jumps, 2, "still locked one tick before +{delay}");
    h.step(&[NO_INPUT, NO_INPUT, JUMP, NO_INPUT]);
    assert_eq!(h.w.fighter(ready).jump.jumps, 3, "available at +{delay}");
}

#[test]
fn stacked_triple_jump_waits_fourteen_ticks_after_the_double_jump() {
    let Some(mut h) = stacked_team() else { return };
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]);
    for _ in 1..12 {
        h.step(&[NO_INPUT; 4]);
    }
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]);
    check_gate(h, 14); // BaseFighter @7565-7801: Delay(0.225).
}

fn beside_wall(h: &mut Harness, gap: f32, depth: f32) {
    let right = mvs_sim::math::narrow(h.w.stage.ground.right);
    let top = mvs_sim::math::narrow(h.w.stage.ground.top);
    for f in [h.fighter(0), h.fighter(2)] {
        set_grounded(&mut h.w, f, false);
        let x = right + cap_radius(&h.w, f) + gap;
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.y = top - depth;
        b.facing_dir = -1.0;
    }
}

fn capped_wall_jump() -> Option<Harness> {
    let mut h = stacked_team()?;
    beside_wall(&mut h, 5.0, 300.0);
    for f in [h.fighter(0), h.fighter(2)] {
        moves::set_wall_capped(&mut h.w, f);
    }
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]);
    Some(h)
}

#[test]
fn capped_wall_jump_keeps_the_nine_tick_delay() {
    let Some(h) = capped_wall_jump() else { return };
    check_gate(h, 9); // BaseFighter @10978-11044: Delay(0.15), even at two jumps used.
}

#[test]
fn a_second_wall_jump_does_not_restart_the_wall_delay() {
    let Some(mut h) = capped_wall_jump() else { return };
    h.step(&[NO_INPUT; 4]);
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]); // +2, still within wall jump reach.
    for f in [h.fighter(0), h.fighter(2)] {
        let p = h.w.fighter(f);
        assert_eq!(p.jump.jump_start_time, p.clock.time, "second wall jump started");
    }
    check_gate(h, 7); // The first Delay @10989 still fires at +9.
}

#[test]
fn double_and_wall_jumps_each_reopen_the_gate() {
    let Some(mut h) = stacked_team() else { return };
    let (early, ready) = (h.fighter(0), h.fighter(2));
    // Recover towards the stage from outside wall jump reach, with the first jump spent.
    beside_wall(&mut h, 45.0, 650.0);
    for f in [early, ready] {
        let p = h.w.fighter_mut(f);
        p.jump.jumps = 1;
        p.body.vx = -480.0;
    }
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]);
    for f in [early, ready] {
        assert_eq!(h.w.fighter(f).jump.jumps, 2, "double jump");
    }
    for _ in 1..8 {
        h.step(&[NO_INPUT; 4]);
    }
    h.step(&[JUMP, NO_INPUT, JUMP, NO_INPUT]); // +8, jump off the wall.
    for f in [early, ready] {
        assert_eq!(h.w.fighter(f).jump.jumps, 1, "wall jump");
    }
    for _ in 9..13 {
        h.step(&[NO_INPUT; 4]);
    }
    // BaseFighter @7801 reopens the gate before the wall delay expires.
    h.step(&[JUMP, NO_INPUT, NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(early).jump.jumps, 1, "locked at +13");
    h.step(&[NO_INPUT, NO_INPUT, JUMP, NO_INPUT]);
    assert_eq!(h.w.fighter(ready).jump.jumps, 2, "double jump delay opens at +14");
    h.step(&[JUMP, NO_INPUT, NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(early).jump.jumps, 2, "double jump at +15");
    // Those double jumps closed the gate again. The wall delay @11044 is still pending.
    h.step(&[NO_INPUT, NO_INPUT, JUMP, NO_INPUT]);
    assert_eq!(h.w.fighter(ready).jump.jumps, 2, "locked at +16");
    h.step(&[JUMP, NO_INPUT, NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(early).jump.jumps, 3, "wall jump delay opens at +17");
}
