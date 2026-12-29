//! BaseFighter checks the direction of a queued move command before the mesh ends it.

use mvs_sim::InputState;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

/// Start Superman_GroundAir_U_Evade while the other Superman stays idle.
fn upward_dodge() -> Option<Harness> {
    let player = MatchPlayer { character: Some("superman".to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player; 2], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..150 {
        h.step(&[NO_INPUT; 2]);
    }
    h.step(&[InputState { y: 1.0, dodge: true, ..NO_INPUT }, NO_INPUT]);
    let a = h.w.fighter(h.fighter(0));
    assert!(a.body.on_floor && a.moves.move_cmds.iter().any(|c| c.by > 0.0));
    Some(h)
}

/// DownPressedLogic checks GetIsInAir (@3777) before starting FastFallDelay (@4408).
/// The upward command counts on the tick before the launch lifts Superman off the floor.
#[test]
fn pressing_down_during_an_upward_dodge_starts_the_fast_fall_delay() {
    let Some(mut h) = upward_dodge() else { return };
    h.step(&[InputState { y: -1.0, ..NO_INPUT }; 2]);
    let up = h.w.fighter(h.fighter(0));
    let ground = h.w.fighter(h.fighter(1));
    assert!(up.body.on_floor && ground.body.on_floor);
    assert_eq!(up.fast_fall.ff_check_tick, up.clock.tick + 3);
    assert_eq!(ground.fast_fall.ff_check_tick, -1);
}

/// Jump one tick into Superman_GroundAir_U_Evade. Both feet are still on the floor, but the
/// upward command rules out JumpFromGround (@135162-135354) until its queued NotifyEnd.
#[test]
fn jumping_out_of_an_upward_dodge_uses_the_air_release_time() {
    let Some(mut h) = upward_dodge() else { return };
    let (up, ground) = (h.fighter(0), h.fighter(1));
    let before = h.w.fighter(up).jump.last_jump_time;

    h.step(&[InputState { jump: true, ..NO_INPUT }; 2]);
    let a = h.w.fighter(up);
    assert!(a.body.on_floor && a.moves.jump_launched);
    assert!(a.moves.move_cmds.is_empty());
    assert_eq!(a.jump.last_jump_time, before);
    assert!(h.w.fighter(ground).jump.last_jump_time > before);

    // Releasing immediately cuts the ordinary jump at 0.15 seconds and the dodge jump at 0.20.
    for tick in 1..=12 {
        h.step(&[NO_INPUT; 2]);
        assert_eq!(h.w.fighter(up).jump.jump_stop_gate, tick < 12, "dodge, tick {tick}");
        assert_eq!(h.w.fighter(ground).jump.jump_stop_gate, tick < 9, "ground, tick {tick}");
    }
}
