//! BaseFighter.ButtonRelease clears ButtonStates before a charge checks it, even when a second binding stays down.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim::state::hash_of;
use mvs_sim_trace::harness::{self, Harness};

const HELD: InputState = InputState { attack: true, ..NO_INPUT };
const DOWN_ATTACK: InputState =
    InputState { force_dir: Some(1), force_press: Some(AttackBtn::Attack), force: true, ..HELD };
const RELEASE_ONE: InputState = InputState { force_release: Some(AttackBtn::Attack), ..HELD };

#[test]
fn power_stomp_remembers_a_release_until_a_new_press() {
    check_press(DOWN_ATTACK);
}

#[test]
fn an_ordinary_attack_press_survives_another_directional_action() {
    check_press(attack_then_up_special());
}

fn attack_then_up_special() -> InputState {
    let order = Order { btns: [Some(Btn::Attack), Some(Btn::Special), None, None, None], len: 2, ..Order::default() };
    InputState {
        order: Some(order),
        special: true,
        force_press: Some(AttackBtn::Special),
        force_dir: Some(0),
        force: true,
        ..HELD
    }
}

#[test]
fn an_ordinary_attack_press_can_restart_a_held_charge() {
    let order = Order { btns: [Some(Btn::Attack), None, None, None, None], len: 1, ..Order::default() };
    check_press(InputState { order: Some(order), ..HELD });
}

fn grounded_pair() -> Option<Harness> {
    let player =
        |team| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(0), player(1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT, NO_INPUT]);
    }

    Some(h)
}

#[test]
fn an_ordinary_attack_keeps_its_direction_when_up_special_follows() {
    let Some(mut h) = grounded_pair() else { return };
    let f = h.fighter(0);
    // Keep Down Attack held until the first attack has finished. The stick stays neutral.
    h.step(&[DOWN_ATTACK, NO_INPUT]);
    for _ in 0..150 {
        h.step(&[HELD, NO_INPUT]);
    }
    assert!(active_montage_name(&h.w, f).is_none());
    h.step(&[attack_then_up_special(), NO_INPUT]);
    let m = active_montage_name(&h.w, f).expect("a new attack");
    assert_eq!(h.w.names.str(m), "Shaggy_Heavy_F_Montage", "Up belongs to the Special press");
}

#[test]
fn releasing_then_pressing_ends_an_active_charge_and_holds_an_upcoming_one() {
    let Some(mut h) = grounded_pair() else { return };
    let (active, upcoming) = (h.fighter(0), h.fighter(1));
    // Power Stomp begins charging on tick four. The second player starts four ticks later.
    h.step(&[DOWN_ATTACK, NO_INPUT]);
    for _ in 0..3 {
        h.step(&[HELD, NO_INPUT]);
    }
    h.step(&[HELD, DOWN_ATTACK]);
    h.step(&[HELD, HELD]);
    h.step(&[HELD, HELD]);
    let first = &h.w.fighter(active).charge;
    assert!(first.charge_notify >= 0 && !first.charge_released);
    assert!(h.w.fighter(upcoming).charge.charge_notify < 0);

    // Both let go of Down Attack and press Attack before the next device read.
    let repress = InputState {
        attack: true,
        order: Some(Order {
            btns: [Some(Btn::Attack), None, None, None, None],
            len: 1,
            repressed: Some(AttackBtn::Attack),
            ..Order::default()
        }),
        ..NO_INPUT
    };
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(0, &h.w);
    h.step(&[repress, repress]);
    let first = &h.w.fighter(active).charge;
    assert!(first.charge_released && first.charge_pct > 0.0 && first.charge_pct < 1.0, "release ended the charge");
    let second = &h.w.fighter(upcoming).charge;
    assert!(second.charge_notify >= 0 && !second.charge_released, "the new press held the next charge");
    // A snapshot from before the release must produce the same result with the wire input.
    let straight = hash_of(&h.w);
    assert!(ring.load(0, &mut h.w));
    let mut bytes = [0; mvs_sim::input::INPUT_BYTES];
    mvs_sim::input::encode_input(&repress, &mut bytes);
    h.step(&[mvs_sim::input::decode_input(&bytes); 2]);
    assert_eq!(hash_of(&h.w), straight);

    let mut restored = grounded_pair().expect("same setup");
    let frame = mvs_sim_trace::frame_of(&h.w, &h.book, &[repress; 2], &[]).frame;
    let loaded = mvs_sim_trace::load_frame(&mut restored.w, &restored.book, &frame);
    assert!(!loaded.misses.iter().any(|m| m.contains("order")), "{:?}", loaded.misses);
    assert_eq!(restored.w.fighter(upcoming).controls.inp.order, repress.order);

    h.step(&[HELD, HELD]);
    assert!(!h.w.fighter(upcoming).charge.charge_released, "the new press stays down");
}

#[test]
fn trace_keeps_directions_releases_and_new_presses_for_both_buttons() {
    let Some(mut h) = grounded_pair() else { return };
    let mut again = attack_then_up_special();
    again.set_press_dir(AttackBtn::Attack, 3, false);
    let order = again.order.as_mut().unwrap();
    order.repress(AttackBtn::Special);
    order.repress(AttackBtn::Attack);
    let mut up = InputState { x: 1., special: true, ..DOWN_ATTACK };
    up.set_press_dir(AttackBtn::Special, 3, false);
    up.release(AttackBtn::Attack);
    up.release(AttackBtn::Special);

    let mut restored = grounded_pair().expect("same setup");
    // Load the next, older-style read over the extended one. No second direction or release can leak into it.
    for pair in [[again, up], [DOWN_ATTACK, RELEASE_ONE]] {
        h.step(&pair);
        let frame = h.record();
        let loaded = mvs_sim_trace::load_frame(&mut restored.w, &restored.book, &frame);
        assert_eq!(loaded.inputs, pair);
        for n in 0..2 {
            let controls = &h.w.fighter(h.fighter(n)).controls;
            let back = &restored.w.fighter(restored.fighter(n)).controls;
            assert_eq!(back.inp, controls.inp);
            assert_eq!(back.prev, controls.prev);
        }
    }
}

fn check_press(repress: InputState) {
    let Some(mut h) = grounded_pair() else { return };
    // Both press Attack and Down Attack together, then let go of one binding.
    h.step(&[DOWN_ATTACK, DOWN_ATTACK]);
    h.step(&[RELEASE_ONE, RELEASE_ONE]);
    for i in 0..2 {
        let f = h.fighter(i);
        let m = active_montage_name(&h.w, f).expect("a grounded attack");
        assert_eq!(h.w.names.str(m), "Shaggy_Heavy_D_Montage");
        assert!(h.w.fighter(f).charge.charge_notify < 0, "release precedes the charge");
    }
    // Only the second player presses Attack again before the charge opens.
    h.step(&[HELD, repress]);
    h.step(&[HELD, HELD]);

    let released = &h.w.fighter(h.fighter(0)).charge;
    let pressed = &h.w.fighter(h.fighter(1)).charge;
    assert!(released.charge_notify >= 0 && pressed.charge_notify >= 0, "both charge windows opened");
    assert!(!pressed.charge_released, "a fresh press holds the charge");
    assert!(released.charge_released, "the other binding alone cannot restart a charge");
    assert_eq!((released.charge_pct, released.charge_dmg_mult, released.charge_mult), (0.0, 1.0, 1.0));
}
