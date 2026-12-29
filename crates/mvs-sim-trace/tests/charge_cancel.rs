//! Shaggy's Rage builder listens for Special releases after checking ButtonStates on entry.

use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim::snapshot::SnapshotRing;
use mvs_sim_trace::harness::{self, Harness};

const HELD: InputState = InputState { special: true, ..NO_INPUT };

fn repress() -> InputState {
    InputState {
        order: Some(Order {
            btns: [Some(Btn::Special), None, None, None, None],
            len: 1,
            repressed: Some(AttackBtn::Special),
            ..Order::default()
        }),
        ..HELD
    }
}

fn shaggys() -> Option<Harness> {
    let player =
        |team| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(0), player(1)], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    for _ in 0..60 {
        h.step(&[NO_INPUT; 2]);
    }
    Some(h)
}

#[test]
fn releasing_then_pressing_special_jumps_the_active_rage_section() {
    let Some(mut h) = shaggys() else { return };
    let (active, held) = (h.fighter(0), h.fighter(1));
    for _ in 0..20 {
        h.step(&[HELD; 2]);
    }
    assert!(h.w.fighter(active).rage.rage_charging && h.w.fighter(held).rage.rage_charging);

    // Comp_Pawn_Rage @7395-7496 jumps to the section end. The notify ends the charge later.
    // Compare the release tick from the same state, before a fresh Special can start another charge.
    let position = |h: &Harness, f| h.w.fighter(f).montages.montage.as_ref().map(|m| (m.montage.name, m.pos));
    let mut ring = SnapshotRing::new(1, &h.w);
    ring.save(0, &h.w);
    h.step(&[NO_INPUT, HELD]);
    let released = position(&h, active);
    assert_ne!(released, position(&h, held), "a normal release jumps the section");

    assert!(ring.load(0, &mut h.w));
    h.step(&[repress(), HELD]);
    assert!(h.w.fighter(held).rage.rage_charging);
    assert_eq!(position(&h, active), released, "the release precedes the fresh Special press");

    // Both releases occur while another binding holds Special. The active listener still receives Special.
    assert!(ring.load(0, &mut h.w));
    let mut both = HELD;
    both.release(AttackBtn::Attack);
    both.release(AttackBtn::Special);
    h.step(&[both, HELD]);
    assert_eq!(position(&h, active), released);
    assert_eq!(h.w.fighter(active).branching.button_states.unwrap_or(0) & 2, 0);
}

#[test]
fn starting_rage_reads_the_last_special_event_even_if_another_binding_is_held() {
    let Some(mut h) = shaggys() else { return };
    let (released, pressed) = (h.fighter(0), h.fighter(1));
    // Both press neutral Special. Only the first player's last event before the notify is a release.
    h.step(&[InputState { force_release: Some(AttackBtn::Special), ..HELD }, repress()]);
    assert_eq!(h.w.fighter(released).branching.button_states.unwrap_or(0) & 2, 0);
    assert_eq!(h.w.fighter(pressed).branching.button_states.unwrap_or(0) & 2, 2);
    for _ in 0..20 {
        h.step(&[HELD; 2]);
    }
    assert!(h.w.fighter(pressed).rage.rage_charging);
    assert!(!h.w.fighter(released).rage.rage_charging);
    assert!(h.w.fighter(released).rage.rage < h.w.fighter(pressed).rage.rage);
}
