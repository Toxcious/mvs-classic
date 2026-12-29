//! Dropping through a moving platform in a regular match.

use mvs_sim::InputState;
use mvs_sim::fighter::PlatformRef;
use mvs_sim::input::NO_INPUT;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn double_tapping_down_keeps_the_platforms_velocity() {
    let rider = MatchPlayer { character: Some("shaggy".to_owned()), ..MatchPlayer::default() };
    let mut other = rider.clone();
    other.input.double_crouch_jump_down = false;
    let setup = MatchSetup { players: vec![rider, other], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh_on(&setup, 1, "trophyroom_2platforms") else { return };
    let (a, b) = (h.fighter(0), h.fighter(1));

    // Both starts are under a platform. Jump straight up and ride past the two-second delay.
    for tick in 0..140 {
        h.step(&[InputState { jump: (20..45).contains(&tick), ..NO_INPUT }; 2]);
    }
    let down = InputState { y: -1.0, ..NO_INPUT };
    h.step(&[down; 2]);
    h.step(&[NO_INPUT; 2]);
    let Some(PlatformRef::Stage(i)) = h.w.fighter(a).platforms.base else {
        panic!("one tap should leave the rider on the platform");
    };
    assert_eq!(h.w.fighter(a).body.vx, 0.0);
    // The stage updates after the fighters. Take the base velocity the movement tick will see.
    let vx = h.w.stage.stage_platforms[i as usize].vx;
    assert_ne!(vx, 0.0, "the platform must be moving");

    h.step(&[down; 2]);
    assert!(matches!(h.w.fighter(b).platforms.base, Some(PlatformRef::Stage(_))), "double tap disabled");
    let f = h.w.fighter(a);
    assert!(!f.body.on_floor && f.platforms.base.is_none(), "the second tap drops the rider");
    assert_eq!(f.body.vx, vx, "entering Falling adds the departing base's velocity");
}
