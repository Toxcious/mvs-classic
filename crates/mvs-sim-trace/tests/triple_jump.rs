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

#[test]
fn capped_wall_jump_keeps_the_nine_tick_delay() {
    let Some(mut h) = stacked_team() else { return };
    let right = mvs_sim::math::narrow(h.w.stage.ground.right);
    let top = mvs_sim::math::narrow(h.w.stage.ground.top);
    for f in [h.fighter(0), h.fighter(2)] {
        set_grounded(&mut h.w, f, false);
        moves::set_wall_capped(&mut h.w, f);
        let x = right + cap_radius(&h.w, f) + 5.0;
        let b = &mut h.w.fighter_mut(f).body;
        b.x = x;
        b.y = top - 300.0;
        b.facing_dir = -1.0;
        assert!(moves::try_wall_jump(&mut h.w, f));
        h.w.fighter_mut(f).body.x += 250.0; // Clear the wall so the next press tries an air jump.
    }
    check_gate(h, 9); // BaseFighter @10978-11044: Delay(0.15), even at two jumps used.
}
