//! A fighter stunned again while the recovery pose of its last stun still shows (`hit_machine`): it goes to the
//! stunned pose in the same update, with no frame of the idle clip between, and stays there while held in the air.

use mvs_sim::combat::buffs::{buff_of, spawn_buff};
use mvs_sim::fighter::anim::GroundState;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn a_charm_in_the_recovery_pose_shows_the_stunned_pose() {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("bugs"), player("shaggy")], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..400 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }
    let (bugs, v) = (h.fighter(0), h.fighter(1));
    let jump = InputState { jump: true, ..NO_INPUT };
    for t in 0..8 {
        h.step(&[NO_INPUT, if t < 2 { jump } else { NO_INPUT }]);
    }
    let charm = h.w.lit("Buff_Charm_C");
    spawn_buff(&mut h.w, v, charm, 0.2, None, Some(bugs), true, None);
    let mut n = 0;
    while h.w.fighter(v).sm.gs != GroundState::Recovery {
        h.step(&[NO_INPUT, NO_INPUT]);
        n += 1;
        assert!(n < 60, "the first charm ends in the recovery pose");
    }
    assert!(buff_of(&h.w, v, charm).is_none());

    spawn_buff(&mut h.w, v, charm, 0.2, None, Some(bugs), true, None);
    h.step(&[NO_INPUT, NO_INPUT]);
    assert_eq!(h.w.fighter(v).sm.gs, GroundState::HitStunned, "no frame of the idle clip");
    h.step(&[NO_INPUT, NO_INPUT]);
    for _ in 0..5 {
        let fi = h.w.fighter(v);
        assert!(fi.moves.flying && fi.buffs.buff_stunned, "held in the air");
        assert_eq!(fi.sm.gs, GroundState::HitStunned);
        h.step(&[NO_INPUT, NO_INPUT]);
    }
}
