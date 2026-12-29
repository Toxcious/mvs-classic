//! BaseFighter closes EvadeGate on an air dodge (@39208-39298). A double jump stops the montage,
//! but the next air dodge still has to wait for Delay(0.15) at @42673.

use mvs_sim::consts::EVADE_METER_COST;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn double_jump_does_not_reopen_the_air_dodge_gate() {
    let player = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player; 2], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (early, ready) = (h.fighter(0), h.fighter(1));
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    let jump = InputState { jump: true, ..NO_INPUT };
    let side = InputState { x: -1.0, ..NO_INPUT };
    let dodge = InputState { dodge: true, ..side };
    h.step(&[jump; 2]);
    for _ in 1..12 {
        h.step(&[side; 2]);
    }
    h.step(&[dodge; 2]);
    for _ in 1..3 {
        h.step(&[side; 2]);
    }
    for f in [early, ready] {
        let a = h.w.fighter(f);
        assert!(a.evade.evading && !a.body.on_floor);
        assert_eq!(a.air.air_evades, 1);
    }
    h.step(&[jump; 2]);
    for _ in 4..8 {
        h.step(&[NO_INPUT; 2]);
    }
    for f in [early, ready] {
        let a = h.w.fighter(f);
        assert_eq!(a.jump.jumps, 2, "the double jump started");
        assert!(!a.evade.evading && !a.body.on_floor);
        assert_eq!(a.evade.evade_count, EVADE_METER_COST);
    }
    h.step(&[dodge, NO_INPUT]);
    assert_eq!(h.w.fighter(early).air.air_evades, 1, "still closed at +8");
    assert_eq!(h.w.fighter(early).evade.evade_count, EVADE_METER_COST);
    h.step(&[NO_INPUT, dodge]);
    assert_eq!(h.w.fighter(ready).air.air_evades, 2, "open at +9");
    assert_eq!(h.w.fighter(ready).evade.evade_count, 2.0 * EVADE_METER_COST);
}
