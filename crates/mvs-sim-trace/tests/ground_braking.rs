//! BaseFighter stores the pawn's walking deceleration separately from MoveCommandBraking.

use mvs_sim::fighter::{control::pawn_num, moves};
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn releasing_a_run_uses_the_pawns_walking_deceleration() {
    let player = |c: &str| MatchPlayer { character: Some(c.into()), ..MatchPlayer::default() };
    for (name, stop_tick) in [("steven", 8), ("taz", 8), ("shaggy", 6)] {
        let setup = MatchSetup { players: vec![player("batman"), player(name)], ..MatchSetup::default() };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        let f = h.fighter(1);
        let base = pawn_num(&h.w, f, "CharMoveComp", "BrakingDecelerationWalking").unwrap();
        for _ in 0..120 {
            h.step(&[NO_INPUT; 2]);
        }
        for _ in 0..24 {
            h.step(&[NO_INPUT, InputState { x: -1.0, ..NO_INPUT }]);
        }
        // Start counting when the movement component has neutral input.
        for _ in 0..6 {
            if h.w.fighter(f).air.move_in == 0.0 {
                break;
            }
            h.step(&[NO_INPUT; 2]);
        }
        let p = h.w.fighter(f);
        assert!(p.body.on_floor && p.body.vx < -2000.0 && p.air.move_in == 0.0, "{name}");
        for tick in 1..=stop_tick {
            h.step(&[NO_INPUT; 2]);
            assert_eq!(h.w.fighter(f).body.vx == 0.0, tick == stop_tick, "{name} on tick {tick}");
        }

        // UpdateFrictionModifier scales both values. OnMovementUpdated selects the command
        // value while ground friction differs from the one saved at BeginPlay.
        let key = h.w.fighter(f).ch;
        moves::set_is_friction_modified(&mut h.w, f, 0.5, key, true);
        assert_eq!(moves::braking_decel_walking(&h.w, f), base * 0.5, "{name}");
        moves::native_braking(&mut h.w, f);
        assert_eq!(moves::braking_decel_walking(&h.w, f), 5000.0, "{name}");
        moves::set_is_friction_modified(&mut h.w, f, 0.5, key, false);
        assert_eq!(moves::braking_decel_walking(&h.w, f), base, "{name}");
        moves::set_net_friction(&mut h.w, f, true);
        moves::native_braking(&mut h.w, f);
        assert_eq!(moves::braking_decel_walking(&h.w, f), 10000.0, "{name}");
        moves::set_net_friction(&mut h.w, f, false);
        moves::native_braking(&mut h.w, f);
        assert_eq!(moves::braking_decel_walking(&h.w, f), base, "{name}");
    }
}
