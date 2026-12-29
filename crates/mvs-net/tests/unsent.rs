//! `session::carry_unsent` / `carry_frame`: the device input of a frame that sent no tick (a stall, a pace skip, the
//! frame the delay came down) folded into the next one sent, so a tap made while the session waited is still pressed,
//! for at most CARRY_FRAMES frames.

use mvs_net::codec::{decode, encode};
use mvs_net::session::{CARRY_FRAMES, carry_frame, carry_unsent};
use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order};

fn order(btns: &[Btn]) -> Order {
    let mut o = Order::default();
    for &b in btns {
        o.btns[o.len as usize] = Some(b);
        o.len += 1;
    }
    o
}

/// A pad tap of Special read on the stalled frame: pressed, released by the next read.
fn special_tap() -> InputState {
    InputState {
        special: true,
        order: Some(order(&[Btn::Special])),
        force_release: Some(AttackBtn::Special),
        ..NO_INPUT
    }
}

#[test]
fn a_tap_on_a_frame_that_sent_nothing_is_pressed_on_the_next_tick_sent() {
    let next = InputState { y: 1.0, axis: true, ..NO_INPUT };
    let i = carry_unsent(&special_tap(), &next, &NO_INPUT);
    assert!(i.special, "the tap's press reaches the tick sent");
    assert_eq!(i.order, Some(order(&[Btn::Special])));
    assert_eq!(i.force_release, Some(AttackBtn::Special), "and its release, as a tap inside one read");
    assert_eq!((i.x, i.y, i.axis), (0.0, 1.0, true), "the stick is the latest read's");
}

#[test]
fn a_button_held_since_the_last_tick_sent_is_no_new_press() {
    let before = InputState { attack: true, ..NO_INPUT };
    // released on the stalled frame: the release stands, no press is made of the stalled frame's level
    let unsent = InputState { force_release: Some(AttackBtn::Attack), ..NO_INPUT };
    let i = carry_unsent(&unsent, &NO_INPUT, &before);
    assert!(!i.attack);
    assert_eq!(i.force_release, Some(AttackBtn::Attack));
    // held through the stalled frame and let go on the frame sent: let go
    let i = carry_unsent(&before, &NO_INPUT, &before);
    assert!(!i.attack, "a level the tick sent already had is not carried");
}

#[test]
fn the_next_frames_own_presses_come_after_the_carried_ones() {
    let next = InputState {
        attack: true,
        special: true,
        order: Some(order(&[Btn::Attack, Btn::Special])),
        force_press: Some(AttackBtn::Attack),
        force_dir: Some(0),
        force: true,
        ..NO_INPUT
    };
    let unsent = InputState {
        jump: true,
        special: true,
        order: Some(order(&[Btn::Jump, Btn::Special])),
        force_press: Some(AttackBtn::Special),
        force_dir: Some(1),
        force: true,
        ..NO_INPUT
    };
    let i = carry_unsent(&unsent, &next, &NO_INPUT);
    assert!(i.jump && i.attack && i.special);
    assert_eq!(i.order, Some(order(&[Btn::Jump, Btn::Attack, Btn::Special])));
    assert_eq!((i.force_press, i.force_dir), (Some(AttackBtn::Attack), Some(0)), "the next frame's forced press");
    let i = carry_unsent(&unsent, &NO_INPUT, &NO_INPUT);
    assert_eq!(
        (i.force_press, i.force_dir, i.force),
        (Some(AttackBtn::Special), Some(1), true),
        "else the carried one"
    );
}

#[test]
fn the_last_tap_during_a_stall_selects_the_follow_up_on_the_wire() {
    // Shaggy's jab branches to Charge on Special last, or jab two on Attack last.
    let attack = InputState { attack: true, order: Some(order(&[Btn::Attack])), ..NO_INPUT };
    let (_, first) = carry_frame(None, &special_tap(), &NO_INPUT);
    let (_, second) = carry_frame(Some(first), &attack, &NO_INPUT);
    let (sent, _) = carry_frame(Some(second), &special_tap(), &NO_INPUT);
    let input = decode(&encode(&sent));
    assert!(input.attack && input.special);
    assert_eq!(input.order, Some(order(&[Btn::Attack, Btn::Special])));
    assert_eq!(input.force_release, Some(AttackBtn::Special));
}

#[test]
fn a_new_tap_survives_the_wait_even_if_the_last_tick_had_the_button_down() {
    for (family, button) in [(AttackBtn::Attack, Btn::Attack), (AttackBtn::Special, Btn::Special)] {
        let before =
            InputState { attack: family == AttackBtn::Attack, special: family == AttackBtn::Special, ..NO_INPUT };
        let up = InputState { force_release: Some(family), ..NO_INPUT };
        let press = InputState { order: Some(order(&[button])), ..before };
        let (_, released) = carry_frame(None, &up, &before);
        let (_, pressed) = carry_frame(Some(released), &press, &before);
        let (_, tapped) = carry_frame(Some(pressed), &up, &before);
        let (sent, _) = carry_frame(Some(tapped), &NO_INPUT, &before);
        assert_eq!(decode(&encode(&sent)), InputState { force_release: Some(family), ..press });
        assert_eq!(carry_unsent(&before, &NO_INPUT, &sent), NO_INPUT);
    }
}

#[test]
fn nothing_unsent_changes_nothing() {
    let next = InputState { x: -0.5, attack: true, taunt: Some(2), ..NO_INPUT };
    assert_eq!(carry_unsent(&NO_INPUT, &next, &NO_INPUT), next);
}

/// The frames of a wait with `tap` on its first frame and nothing after, then the frame that sends: its input.
fn sent_after(frames_waited: u32) -> InputState {
    let (_, mut keep) = carry_frame(None, &special_tap(), &NO_INPUT);
    for _ in 1..frames_waited {
        keep = carry_frame(Some(keep), &NO_INPUT, &NO_INPUT).1;
    }
    carry_frame(Some(keep), &NO_INPUT, &NO_INPUT).0
}

#[test]
fn a_tap_is_carried_through_a_short_wait_and_dropped_after_a_long_one() {
    assert!(sent_after(1).special, "one frame waited");
    assert!(sent_after(CARRY_FRAMES).special, "the longest wait carried");
    let late = sent_after(CARRY_FRAMES + 1);
    assert!(!late.special && late.order.is_none() && late.force_release.is_none(), "a longer wait drops the tap");
}

#[test]
fn a_frame_that_sends_with_nothing_kept_is_its_own_input() {
    let next = InputState { x: 0.25, special: true, ..NO_INPUT };
    assert_eq!(carry_frame(None, &next, &NO_INPUT).0, next);
}

#[test]
fn an_earlier_release_stays_before_its_buttons_new_press() {
    // Another binding keeps the button down even after its release.
    let before = InputState { attack: true, special: true, ..NO_INPUT };
    for (family, button, other) in
        [(AttackBtn::Attack, Btn::Attack, Btn::Special), (AttackBtn::Special, Btn::Special, Btn::Attack)]
    {
        let released = InputState { force_release: Some(family), ..before };
        let held = InputState { order: Some(order(&[])), ..before };
        let unrelated = InputState { order: Some(order(&[other])), ..before };
        let pressed = InputState { order: Some(order(&[button])), ..before };
        assert_eq!(carry_unsent(&released, &held, &before).force_release, Some(family));
        assert_eq!(carry_unsent(&released, &unrelated, &before).force_release, Some(family));
        let mut again = order(&[button]);
        again.repressed = Some(family);
        assert_eq!(carry_unsent(&released, &pressed, &before), InputState { order: Some(again), ..pressed });
        let forced = InputState { force_press: Some(family), force_dir: Some(0), force: true, ..before };
        assert_eq!(carry_unsent(&released, &forced, &before), InputState { order: Some(again), ..forced });
        // A release on the new read follows its press and still wins.
        let tap = InputState { force_release: Some(family), ..pressed };
        assert_eq!(carry_unsent(&released, &tap, &before), tap);
        assert_eq!(carry_unsent(&tap, &held, &before), tap);
    }
}

#[test]
fn an_ordinary_press_keeps_the_earlier_directional_press() {
    let before = InputState { special: true, ..NO_INPUT };
    let unsent = InputState {
        attack: true,
        order: Some(order(&[Btn::Attack])),
        force_press: Some(AttackBtn::Attack),
        force_dir: Some(1),
        force: true,
        force_release: Some(AttackBtn::Special),
        ..before
    };
    let next = InputState { order: Some(order(&[Btn::Special])), ..before };
    let i = carry_unsent(&unsent, &next, &before);
    assert!(i.attack && i.special);
    let mut presses = order(&[Btn::Attack, Btn::Special]);
    presses.repressed = Some(AttackBtn::Special);
    assert_eq!(i.order, Some(presses));
    assert_eq!((i.force_press, i.force_dir, i.force), (Some(AttackBtn::Attack), Some(1), true));
    assert_eq!(i.force_release, None);

    // An ordinary press replaces an earlier directional press of that same button.
    let ordinary = InputState { attack: true, order: Some(order(&[Btn::Attack])), ..NO_INPUT };
    let i = carry_unsent(&unsent, &ordinary, &before);
    assert_eq!((i.force_press, i.force_dir, i.force), (None, None, false));
}
