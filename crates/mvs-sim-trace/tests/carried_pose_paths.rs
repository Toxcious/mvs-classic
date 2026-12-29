//! Base_AnimBP's carried pose (`fighter/anim/update.rs` set_being_carried) on a path no trace match runs: Velma's
//! capture of a team mate shows his anim set's CarriedAbove, looped, in place of the movement machine, and the release
//! takes it off; and the jump an ally was in when Velma took him. Without a store the test checks nothing and says so.

use mvs_sim::actors::ActorRef;
use mvs_sim::chars::velma::capture::{knocked_back, start_capture};
use mvs_sim::fighter::{FighterId, in_hitstun};
use mvs_sim::input::{Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

const NONE: [InputState; 2] = [NO_INPUT, NO_INPUT];

fn player(c: &str, bot: bool, team: u8) -> MatchPlayer {
    MatchPlayer { character: Some(c.to_owned()), bot, team: Some(team), ..MatchPlayer::default() }
}

#[test]
fn a_captured_ally_shows_the_carried_pose_until_released() {
    let setup =
        MatchSetup { players: vec![player("velma", false, 0), player("shaggy", true, 0)], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (v, s) = (h.fighter(0), h.fighter(1));
    let clip = h.w.char_data(s).fighter.anim_set.get("CarriedAbove").and_then(|v| v.as_str());
    let clip = clip.expect("a CarriedAbove clip").to_owned();
    assert!(h.w.fighter(s).anim.carried.is_none());
    start_capture(&mut h.w, v, s, ActorRef::Fighter(v)).expect("the capture lives");
    let c = h.w.fighter(s).anim.carried.expect("the carried pose on");
    assert!(c.above, "CarryInt 1");
    h.step(&NONE);
    h.step(&NONE);
    let an = &h.w.fighter(s).anim;
    assert_eq!(h.w.names.str(an.anim), clip, "the carried clip in place of the machine's");
    assert!(an.anim_time > 0.0, "its player runs");
    knocked_back(&mut h.w, v, 0.0, 0.0, 0.0, None);
    assert!(h.w.fighter(s).anim.carried.is_none(), "the release takes the pose off");
    h.step(&NONE);
    assert_ne!(h.w.names.str(h.w.fighter(s).anim.anim), clip);
}

/// Velma and Shaggy on one team, Shaggy a few ticks into a jump that has not been cut.
fn jumping_ally() -> Option<(harness::Harness, FighterId, FighterId)> {
    let setup =
        MatchSetup { players: vec![player("velma", false, 0), player("shaggy", false, 0)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..10 {
        h.step(&NONE);
    }
    let (v, s) = (h.fighter(0), h.fighter(1));
    let mut btns = [None; 5];
    btns[0] = Some(Btn::Jump);
    h.step(&[NO_INPUT, InputState { jump: true, order: Some(Order { len: 1, btns, ..Order::default() }), ..NO_INPUT }]);
    for _ in 0..6 {
        h.step(&[NO_INPUT, InputState { jump: true, ..NO_INPUT }]);
    }
    let fi = h.w.fighter(s);
    assert!(fi.moves.cmd_jumped && fi.jump.jump_stop_gate && fi.moves.net.is_none(), "risen, not cut yet");
    Some((h, v, s))
}

fn step_to_the_jumps_end(h: &mut harness::Harness, s: FighterId) {
    for _ in 0..40 {
        if !h.w.fighter(s).jump.jump_stop_gate {
            break;
        }
        h.step(&NONE);
    }
    let fi = h.w.fighter(s);
    assert!(!fi.moves.cmd_jumped && !fi.jump.jump_stop_gate, "the jump ended in the hold");
    assert!(fi.moves.net.is_none(), "no cut waits for the release: {:?}", fi.moves.net);
}

/// An ally captured mid-jump: his jump ends in the hold, which is a hitstun, so without a cut (BaseFighter @18171), and
/// the throw keeps its own Z.
#[test]
fn an_ally_captured_mid_jump_ends_the_jump_without_a_cut() {
    let Some((mut h, v, s)) = jumping_ally() else { return };
    start_capture(&mut h.w, v, s, ActorRef::Fighter(v)).expect("the capture lives");
    step_to_the_jumps_end(&mut h, s);
    let fi = h.w.fighter(s);
    assert!(fi.anim.carried.is_some() && fi.buffs.grappled && in_hitstun(&h.w, s), "still held");
}

/// A hold in Flying (suspended, no hitstun given here): the cut is taken by OnMovementUpdated in the hold and lost.
#[test]
fn a_jump_cut_in_a_flying_hold_is_lost() {
    let Some((mut h, _, s)) = jumping_ally() else { return };
    h.w.fighter_mut(s).buffs.suspended = true;
    step_to_the_jumps_end(&mut h, s);
    assert!(h.w.fighter(s).buffs.suspended, "still held");
    assert!(h.w.fighter(s).jump.quick_fall_at >= 0, "the cut was made");
}
