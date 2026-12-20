//! The stick a gamepad press reads (`mvs_sim::fighter::control::press_stick_begin`'s Deviation): a Batman holding
//! forward who turns the stick up or down on the tick of a Special press gets his up or down special, not the side
//! special (the grapple) the build's stick of the frame before gave; one who lets the stick go on the press tick still
//! gets the side special, as the build. Without a store the tests check nothing and say so.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{MatchPlayer, MatchSetup, Rules};
use mvs_sim_trace::harness::{self, Harness};

const FORWARD: InputState = InputState { x: 1.0, axis: true, ..NO_INPUT };
const NEUTRAL: InputState = InputState { axis: true, ..NO_INPUT };

/// A 1v1 of two Batmans, player 0 on the ground holding `held` for a second.
fn holding(held: InputState) -> Option<Harness> {
    let player =
        |team| MatchPlayer { character: Some("batman".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player(0), player(1)],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[held, NO_INPUT]);
    }
    Some(h)
}

/// Player 0's montage two ticks after a Special press with the stick at (x, y), the stick held there from `held`.
fn special_from(held: InputState, x: f32, y: f32) -> Option<Option<Name>> {
    let mut h = holding(held)?;
    let stick = InputState { x, y, axis: true, ..NO_INPUT };
    h.step(&[InputState { special: true, ..stick }, NO_INPUT]);
    for _ in 0..2 {
        h.step(&[InputState { special: true, ..stick }, NO_INPUT]);
    }
    Some(active_montage_name(&h.w, h.fighter(0)))
}

#[test]
fn a_stick_turned_on_the_press_tick_gives_that_direction_special() {
    let Some(side) = special_from(FORWARD, 1.0, 0.0) else { return };
    assert!(side.is_some(), "the side special started");
    for (name, y) in [("up", 1.0), ("down", -1.0)] {
        // the reference: the stick held that way before the press
        let held = special_from(InputState { y, axis: true, ..NO_INPUT }, 0.0, y).unwrap();
        assert!(held.is_some(), "the {name} special started");
        assert_ne!(held, side, "the {name} and side specials differ");
        let turned = special_from(FORWARD, 0.0, y).unwrap();
        assert_eq!(turned, held, "forward turned {name} on the press tick gave the {name} special");
    }
}

#[test]
fn a_stick_let_go_on_the_press_tick_gives_the_direction_held() {
    let Some(side) = special_from(FORWARD, 1.0, 0.0) else { return };
    let neutral = special_from(NEUTRAL, 0.0, 0.0).unwrap();
    assert!(neutral.is_some(), "the neutral special started");
    assert_ne!(neutral, side, "the neutral and side specials differ");
    assert_eq!(
        special_from(FORWARD, 0.0, 0.0).unwrap(),
        side,
        "forward let go on the press tick gave the side special"
    );
}
