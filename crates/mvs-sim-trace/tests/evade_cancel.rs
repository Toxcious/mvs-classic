//! BaseFighter JumpPressed cancels an active evade before the next button event on the same tick.

use mvs_sim::consts::EVADE_METER_COST;
use mvs_sim::input::{Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

fn press(first: Btn, second: Btn) -> InputState {
    let order = Order { len: 2, btns: [Some(first), Some(second), None, None, None], ..Order::default() };
    InputState { jump: true, dodge: true, order: Some(order), ..NO_INPUT }
}

#[test]
fn jump_only_cancels_a_dodge_that_started_before_it() {
    let player = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player; 2], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    let (jump_first, dodge_first) = (h.fighter(0), h.fighter(1));
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    for f in [jump_first, dodge_first] {
        let p = h.w.fighter(f);
        assert!(p.body.on_floor);
        assert_eq!(p.invuln.invuln_count, 0);
    }

    h.step(&[press(Btn::Jump, Btn::Dodge), press(Btn::Dodge, Btn::Jump)]);
    for f in [jump_first, dodge_first] {
        assert_eq!(h.w.fighter(f).evade.evade_count, EVADE_METER_COST, "both dodges started");
    }
    let canceled = h.w.fighter(dodge_first);
    assert_eq!(canceled.evade.evade_invuln, 0.0);
    assert_eq!(canceled.invuln.invuln_count, 0);
    let active = h.w.fighter(jump_first);
    assert_eq!(active.evade.evade_invuln, 15.0);
    assert_eq!(active.invuln.invuln_count, 1);
}
