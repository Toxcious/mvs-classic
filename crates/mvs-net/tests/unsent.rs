//! `session::carry_unsent` / `carry_frame`: the device input of a frame that sent no tick (a stall, a pace skip, the
//! frame the delay came down) folded into the next one sent, so a tap made while the session waited is still pressed,
//! for at most CARRY_FRAMES frames.

use mvs_net::codec::{decode, encode};
use mvs_net::session::{CARRY_FRAMES, carry_frame, carry_unsent};
use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order, held};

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
fn a_skipped_digital_press_keeps_its_own_direction_even_at_neutral() {
    let left = InputState { x: -1.0, ..NO_INPUT };
    let right = InputState { x: 1.0, axis: true, ..NO_INPUT };
    // At startup a pad is still in digital mode. The d-pad also selects that mode.
    for (before, y, next, dir) in [(NO_INPUT, 0.0, right, 4), (left, 0.0, right, 4), (left, 1.0, NO_INPUT, 0)] {
        let press = InputState { y, special: true, order: Some(order(&[Btn::Special])), ..NO_INPUT };
        let release = InputState { force_release: Some(AttackBtn::Special), ..next };
        let i = decode(&encode(&carry_unsent(&press, &release, &before)));
        assert_eq!(i.press_dir(AttackBtn::Special), Some((dir, false)));
        assert_eq!((i.x, i.y, i.axis), (next.x, next.y, next.axis));
        assert_eq!(i.order, press.order);
        assert_eq!(i.force_release, release.force_release);
    }
}

#[test]
fn a_skipped_up_special_survives_centring_the_stick_and_releasing_the_button() {
    let before = InputState { axis: true, x: 1.0, ..NO_INPUT };
    let press = InputState { axis: true, y: 1.0, special: true, order: Some(order(&[Btn::Special])), ..NO_INPUT };
    let release = InputState { axis: true, force_release: Some(AttackBtn::Special), ..NO_INPUT };
    let movement = InputState { x: -1.0, ..before };
    let (immediate, mut keep) = carry_frame(None, &press, &before);
    assert_eq!(immediate, press);
    for waited in 1..=CARRY_FRAMES + 1 {
        let latest = if waited == 1 { release } else { movement };
        let (send, more) = carry_frame(Some(keep), &latest, &before);
        keep = more;
        let i = decode(&encode(&send));
        assert_eq!((i.x, i.y, i.axis), (latest.x, latest.y, true));
        if waited > CARRY_FRAMES {
            assert_eq!(i, movement);
        } else {
            assert!(i.special);
            assert_eq!(i.press_dir(AttackBtn::Special), Some((0, false)));
            assert_eq!(i.force_release, release.force_release);
            assert_eq!(i.order, press.order);
            assert!(!held(&i).attack_press(AttackBtn::Special));
        }
    }
}

#[test]
fn a_centred_pad_press_reads_the_preceding_sample_even_if_either_frame_waited() {
    let right = InputState { axis: true, x: 1.0, ..NO_INPUT };
    let left = InputState { x: -1.0, ..right };
    let press = InputState { axis: true, attack: true, order: Some(order(&[Btn::Attack])), ..NO_INPUT };
    for i in [carry_unsent(&press, &right, &left), carry_unsent(&left, &press, &right)] {
        assert_eq!(i.press_dir(AttackBtn::Attack), Some((3, false)));
    }
    let held = InputState { attack: true, ..right };
    assert_eq!(carry_unsent(&held, &left, &held), left);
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
    assert_eq!(i.press_dir(AttackBtn::Special), None);
    let only_attack = InputState { order: Some(order(&[Btn::Attack])), ..next };
    let i = carry_unsent(&unsent, &only_attack, &NO_INPUT);
    assert_eq!(i.press_dir(AttackBtn::Special), Some((1, true)), "the earlier forced press survives too");
    assert_eq!(decode(&encode(&i)), i);
    let i = carry_unsent(&unsent, &NO_INPUT, &NO_INPUT);
    assert_eq!(
        (i.force_press, i.force_dir, i.force),
        (Some(AttackBtn::Special), Some(1), true),
        "else the carried one"
    );
}

#[test]
fn pad_and_directional_presses_keep_separate_directions_and_release_order() {
    let before = InputState { attack: true, special: true, axis: true, ..NO_INPUT };
    let release = InputState { force_release: Some(AttackBtn::Attack), release_both: true, ..before };
    let press = InputState {
        order: Some(order(&[Btn::Special, Btn::Attack])),
        force_press: Some(AttackBtn::Attack),
        force_dir: Some(3),
        force: true,
        y: -1.0,
        rsx: Some(-1.0),
        rsy: Some(0.0),
        ..before
    };
    let both = carry_unsent(&release, &press, &before);
    let quiet = InputState { order: Some(order(&[])), ..before };
    let sent = carry_unsent(&both, &quiet, &before);
    let i = decode(&encode(&sent));
    assert_eq!(i, sent);
    assert_eq!(i.press_dir(AttackBtn::Attack), Some((3, true)));
    assert_eq!(i.press_dir(AttackBtn::Special), Some((1, false)));
    assert!(i.force_release.is_none() && !i.release_both);
    let mut presses = order(&[Btn::Special, Btn::Attack]);
    presses.repressed = Some(AttackBtn::Attack);
    presses.repress_both = true;
    assert_eq!(i.order, Some(presses));
    let released = carry_unsent(&both, &release, &before);
    assert_eq!(decode(&encode(&released)), released);
    assert!(released.release_both);
    assert_eq!(released.order, press.order);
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
        let mut expected = InputState { force_release: Some(family), ..press };
        expected.set_press_dir(family, 4, false);
        assert_eq!(decode(&encode(&sent)), expected);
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
        let mut carried = tap;
        carried.set_press_dir(family, 4, false);
        assert_eq!(carry_unsent(&tap, &held, &before), carried);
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
