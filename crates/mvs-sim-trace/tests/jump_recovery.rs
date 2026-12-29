//! Both of Gizmo's bow attacks are in Pawn_C023A.JumpStopMontageIgnorList. A jump during the
//! immediate branch window keeps charging the arrow. A dodge in the same window interrupts it.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::fighter::anim::{QueuedBtn, any_notify, open_windows};
use mvs_sim::fighter::common::data_of;
use mvs_sim::input::{Btn, InputState, NO_INPUT, Order};
use mvs_sim::registry::props::{arr, flag};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness::{self, Harness};

const ATTACK: InputState = InputState { attack: true, ..NO_INPUT };

fn draw_bow(air: bool, ticks: usize) -> Option<Harness> {
    let player = |c: &str| MatchPlayer { character: Some(c.to_owned()), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player("gizmo"), player("shaggy")], ..MatchSetup::default() };
    let mut h = harness::fresh(&setup, 1)?;
    let g = h.fighter(0);
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    if air {
        for _ in 0..5 {
            h.step(&[InputState { jump: true, ..NO_INPUT }, NO_INPUT]);
        }
    }
    // Both montages open their immediate jump and evade window at frame 18.684.
    for _ in 0..ticks {
        h.step(&[ATTACK, NO_INPUT]);
    }
    let bow = if air { "C023A_Bow_Attack_Air_Montage" } else { "C023A_Bow_Attack_Ground_Montage" };
    let ignored = arr(&data_of(&h.w, g).fighter.pawn, "JumpStopMontageIgnorList");
    assert!(ignored.iter().any(|entry| entry.as_str() == Some(bow)), "{bow} in {ignored:?}");
    assert_eq!(active_montage_name(&h.w, g), Some(h.w.lit(bow)));
    Some(h)
}

fn bow_branch(air: bool, dodge: bool) {
    let Some(mut h) = draw_bow(air, 24) else { return };
    let g = h.fighter(0);
    let montage = active_montage_name(&h.w, g);
    let timer = h.w.fighter(g).charge.hold_charge.as_ref().unwrap().timer;
    assert!(timer > 0.0);

    h.step(&[InputState { jump: !dodge, dodge, ..ATTACK }, NO_INPUT]);
    let fi = h.w.fighter(g);
    let left = fi.charge.hold_charge.as_ref().unwrap().timer;
    if dodge {
        assert!(fi.evade.evading);
        assert_ne!(active_montage_name(&h.w, g), montage);
        assert_eq!(left, 0.0);
    } else {
        assert_eq!(fi.jump.jumps, if air { 2 } else { 1 });
        assert_eq!(active_montage_name(&h.w, g), montage, "the bow survives the jump");
        assert!(left > 0.0 && left < timer, "the hold timer keeps running");
    }
}

#[test]
fn gizmo_jumps_while_drawing_the_bow() {
    bow_branch(false, false);
}

#[test]
fn gizmo_double_jumps_while_drawing_the_bow() {
    bow_branch(true, false);
}

#[test]
fn gizmo_can_still_dodge_out_of_the_bow() {
    bow_branch(false, true);
}

fn press(first: Btn, second: Btn) -> InputState {
    let order = Order { len: 2, btns: [Some(first), Some(second), None, None, None], ..Order::default() };
    InputState { jump: true, dodge: true, order: Some(order), ..ATTACK }
}

#[test]
fn a_dodge_after_jump_on_the_same_tick_interrupts_the_bow() {
    for ticks in [24, 85] {
        let Some(mut h) = draw_bow(false, ticks) else { return };
        let g = h.fighter(0);
        h.step(&[press(Btn::Jump, Btn::Dodge), NO_INPUT]);
        let fi = h.w.fighter(g);
        assert_eq!(fi.jump.jumps, 1, "the jump started first");
        assert!(fi.evade.evading && fi.invuln.invuln_count > 0, "dodge after {ticks} ticks of drawing");
        // BaseFighter EndJump @14455 cancels the scheduled jump before choosing the evade.
        assert!(fi.moves.ground_jump.is_none());
        assert_eq!(active_montage_name(&h.w, g), Some(h.w.lit("C023A_Evade_N_Ground_Montage")));
    }
}

#[test]
fn a_refused_bow_jump_leaves_the_buffer_and_the_immediate_dodge_available() {
    for dodge in [false, true] {
        let Some(mut h) = draw_bow(false, 85) else { return };
        let g = h.fighter(0);
        // Force BPI_StartJump's count check to fail while both kinds of window are open.
        let max = mvs_sim::math::to_int32(mvs_sim::fighter::moves::max_jumps(&h.w, g));
        h.w.fighter_mut(g).jump.jumps = max;
        let input = if dodge { press(Btn::Jump, Btn::Dodge) } else { InputState { jump: true, ..ATTACK } };
        h.step(&[input, NO_INPUT]);
        let fi = h.w.fighter(g);
        assert_eq!(fi.jump.jumps, max);
        assert_eq!(fi.evade.evading, dodge);
        let buffered = fi.branching.queued.as_ref().map(|q| q.press);
        assert_eq!(buffered, (!dodge).then_some(QueuedBtn::Press(Btn::Jump)));
    }
}

#[test]
fn a_jump_after_the_bow_dodge_still_cancels_invulnerability() {
    let Some(mut h) = draw_bow(false, 24) else { return };
    let g = h.fighter(0);
    h.step(&[press(Btn::Dodge, Btn::Jump), NO_INPUT]);
    let fi = h.w.fighter(g);
    assert_eq!(fi.evade.evade_count, mvs_sim::consts::EVADE_METER_COST);
    assert_eq!(fi.jump.jumps, 0);
    assert_eq!(fi.invuln.invuln_count, 0);
}

#[test]
fn a_jump_in_the_bow_loop_consumes_the_buffer_and_keeps_the_immediate_window() {
    // At Loop there are also buffered windows from frames 73.032 and 75.
    let Some(mut h) = draw_bow(false, 85) else { return };
    let g = h.fighter(0);
    let windows = open_windows(&mut h.w, g, None);
    let immediate: Vec<_> = windows
        .iter()
        .filter(|win| flag(&any_notify(&h.w, g, win.n).unwrap().p, "Immediate"))
        .map(|win| win.i)
        .collect();
    assert!(!immediate.is_empty() && immediate.len() < windows.len());
    let bow = active_montage_name(&h.w, g);
    h.step(&[InputState { jump: true, ..ATTACK }, NO_INPUT]);
    assert_eq!(h.w.fighter(g).jump.jumps, 1);
    assert_eq!(active_montage_name(&h.w, g), bow);
    // Comp_Pawn_BranchManager @7240 -> @5768 clears the buffered copy of this jump.
    assert!(h.w.fighter(g).branching.queued.is_none(), "the jump cannot trigger again at window end");
    let left: Vec<_> = open_windows(&mut h.w, g, None).into_iter().map(|win| win.i).collect();
    assert_eq!(left, immediate);
}
