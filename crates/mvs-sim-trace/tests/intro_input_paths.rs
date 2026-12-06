//! The tick the match intro opens input (`setup::match_input_open`, `Controls::held_closed`): the device's stick
//! and buttons held through the intro are that tick's `prev`, so a pad press there reads the held stick and a button
//! held through the intro is no press. No trace match holds an input through its intro. Without a store the tests
//! check nothing and say so.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::input::{InputState, NO_INPUT};
use mvs_sim::names::Name;
use mvs_sim::setup::{INPUT_OPEN_TICKS, MatchPlayer, MatchSetup, Rules};
use mvs_sim_trace::harness::{self, Harness};

const DOWN: InputState = InputState { y: -1.0, axis: true, ..NO_INPUT };
const SPECIAL: InputState = InputState { special: true, ..NO_INPUT };
const DOWN_SPECIAL: InputState = InputState { y: -1.0, axis: true, special: true, ..NO_INPUT };

/// A 1v1 of two Shaggys with the match flow, stepped up to the tick before input opens with `held` as player 0's
/// input on every tick.
fn to_open(held: InputState) -> Option<Harness> {
    let player =
        |team| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup {
        players: vec![player(0), player(1)],
        rules: Some(Rules { knockouts_to_win: 99.0, duration: 420.0, stocks: false }),
        flow: true,
        ..MatchSetup::default()
    };
    let mut h = harness::fresh(&setup, 1)?;
    while i64::from(h.w.flow.intro_ticks) + 1 < i64::from(INPUT_OPEN_TICKS) {
        h.step(&[held, NO_INPUT]);
    }
    Some(h)
}

/// Player 0's montage after the open tick with `open` and two ticks more holding it.
fn montage_after(h: &mut Harness, open: InputState) -> Option<Name> {
    for _ in 0..3 {
        h.step(&[open, NO_INPUT]);
    }
    active_montage_name(&h.w, h.fighter(0))
}

#[test]
fn a_press_on_the_open_tick_reads_the_stick_held_through_the_intro() {
    let Some(mut held) = to_open(DOWN) else { return };
    let down = montage_after(&mut held, DOWN_SPECIAL);
    // The same press with the stick held down a few ticks after the match opened.
    let mut later = to_open(NO_INPUT).unwrap();
    for _ in 0..10 {
        later.step(&[DOWN, NO_INPUT]);
    }
    let reference = montage_after(&mut later, DOWN_SPECIAL);
    let mut neutral = to_open(NO_INPUT).unwrap();
    let neutral = montage_after(&mut neutral, SPECIAL);
    assert!(reference.is_some(), "the down special started");
    assert_ne!(reference, neutral, "the down and neutral specials differ");
    assert_eq!(down, reference, "the open tick's press read the stick held through the intro");
}

#[test]
fn a_button_held_through_the_intro_is_no_press_on_the_open_tick() {
    let Some(mut held) = to_open(SPECIAL) else { return };
    assert_eq!(montage_after(&mut held, SPECIAL), None, "a held special started nothing");
    let mut fresh = to_open(NO_INPUT).unwrap();
    assert!(montage_after(&mut fresh, SPECIAL).is_some(), "a special pressed on the open tick starts");
}

/// BPI_DisableInput / EnableInput (InputDisabledCounter, a tutorial minigame's): the same rule after the match opened.
#[test]
fn input_disabled_by_the_counter_keeps_the_device_for_its_first_tick_back() {
    use mvs_sim::fighter::moves::{disable_input, enable_input};
    let Some(mut fresh) = to_open(NO_INPUT) else { return };
    for _ in 0..10 {
        fresh.step(&[DOWN, NO_INPUT]);
    }
    let reference = montage_after(&mut fresh, DOWN_SPECIAL);
    for (held, open, want) in [(DOWN, DOWN_SPECIAL, reference), (SPECIAL, SPECIAL, None)] {
        let mut h = to_open(NO_INPUT).unwrap();
        for _ in 0..5 {
            h.step(&[NO_INPUT, NO_INPUT]);
        }
        let f = h.fighter(0);
        disable_input(&mut h.w, f);
        for _ in 0..5 {
            h.step(&[held, NO_INPUT]);
        }
        enable_input(&mut h.w, f);
        assert_eq!(montage_after(&mut h, open), want, "held {held:?}");
    }
}
