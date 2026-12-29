//! BaseFighter's jump limits overridden by the pawn. Use the same jump on Shaggy to check the inherited limits.

use mvs_sim::InputState;
use mvs_sim::fighter::{cap_radius, max_walk, moves, set_grounded};
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

fn landed(first: &str, second: &str) -> Option<Harness> {
    let player = |name: &str| MatchPlayer { character: Some(name.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(first), player(second)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

#[test]
fn steven_taps_a_longer_double_jump() {
    let Some(mut h) = landed("steven", "shaggy") else { return };
    let (steven, shaggy) = (h.fighter(0), h.fighter(1));
    for f in [steven, shaggy] {
        set_grounded(&mut h.w, f, false);
        let x = h.w.fighter_mut(f);
        x.body.y += 400.0;
        x.jump.jumps = 1;
    }
    h.step(&[InputState { jump: true, ..NO_INPUT }; 2]);
    for f in [steven, shaggy] {
        assert_eq!(h.w.fighter(f).jump.jumps, 2);
    }
    // BaseFighter JumpReleasedLocal @121973, DoubleJumpMinTime is 0.25 s for Steven and 0.20 s for Shaggy.
    for tick in 1..=15 {
        h.step(&[NO_INPUT; 2]);
        assert_eq!(h.w.fighter(shaggy).jump.jump_stop_gate, tick < 12, "Shaggy at {tick}");
        assert_eq!(h.w.fighter(steven).jump.jump_stop_gate, tick < 15, "Steven at {tick}");
    }
}

#[test]
fn stevens_dash_jump_uses_his_cap_only_with_meter() {
    let Some(mut h) = landed("steven", "shaggy") else { return };
    for (f, cap) in [(h.fighter(0), 1.275), (h.fighter(1), 1.1875)] {
        let speed = max_walk(&h.w, f);
        // CalcHorizontalJumpVel @865, @1619. Keep steering in the direction of travel.
        for dir in [-1.0, 1.0] {
            let x = h.w.fighter_mut(f);
            x.body.vx = 2.0 * speed * dir;
            x.controls.inp.x = dir;
            x.evade.last_evade_spent_meter = true;
            assert_eq!(moves::jump_horizontal_vel(&mut h.w, f, false), speed * cap * dir);
            h.w.fighter_mut(f).evade.last_evade_spent_meter = false;
            assert_eq!(moves::jump_horizontal_vel(&mut h.w, f, false), (speed + 25.0) * dir);
        }
    }
}

#[test]
fn fast_fall_boost_sets_launch_speed_and_cut_time() {
    // ComputeJumpHeight @132 gives the velocity half the percentage boost. CalcJumpStopTime takes the full
    // boost to MaxJumpHeight. At 4250 and 1100, boosting velocity alone would cut at tick 16 instead of 17.
    for (name, boosted, cut) in [("superman", 4568.75, 17), ("blackadam", 4568.75, 17), ("shaggy", 3450.0 * 1.05, 20)] {
        let Some(mut h) = landed(name, name) else { return };
        let (normal, fast) = (h.fighter(0), h.fighter(1));
        let base = moves::jump_velocity(&h.w, normal);
        moves::do_jump(&mut h.w, normal, false);
        assert_eq!(h.w.fighter(normal).jump.jump_v, base, "{name} standing");
        h.w.fighter_mut(fast).fast_fall.ff_triggered = true;
        moves::do_jump(&mut h.w, fast, false);
        let j = &h.w.fighter(fast).jump;
        assert_eq!((j.jump_v, j.jump_cut_at), (boosted, cut), "{name} fast fall");
    }
}

#[test]
fn wall_jumps_use_the_same_fast_fall_boost() {
    let Some(mut h) = landed("superman", "blackadam") else { return };
    for f in [h.fighter(0), h.fighter(1)] {
        set_grounded(&mut h.w, f, false);
        let right = mvs_sim::math::narrow(h.w.stage.ground.right);
        let top = mvs_sim::math::narrow(h.w.stage.ground.top);
        let r = cap_radius(&h.w, f);
        let x = h.w.fighter_mut(f);
        x.body.x = right + r + 5.0;
        x.body.y = top - 300.0;
        x.body.facing_dir = -1.0;
        x.fast_fall.fast_falling = true;
        assert!(moves::try_wall_jump(&mut h.w, f));
        assert_eq!(h.w.fighter(f).jump.jump_v, 4568.75);
    }
}
