//! Hitpause during Shaggy's first jab leaves its combo window open to each press in order.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::fighter::anim::QueuedBtn;
use mvs_sim::input::{Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn the_last_press_during_jab_hitpause_selects_the_follow_up() {
    for (first, last, expected) in [
        (Btn::Attack, Btn::Special, "Shaggy_Charge_Montage"),
        (Btn::Special, Btn::Attack, "Shaggy_NeutralAttack2_Montage"),
    ] {
        let player =
            |team| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(team), ..MatchPlayer::default() };
        let setup = MatchSetup { players: vec![player(0), player(1)], ..MatchSetup::default() };
        let Some(mut h) = harness::fresh(&setup, 1) else { return };
        for _ in 0..90 {
            h.step(&[NO_INPUT; 2]);
        }
        let (a, b) = (h.fighter(0), h.fighter(1));
        let body = &h.w.fighter(a).body;
        let side = body.facing_dir;
        let (x, y) = (body.x + 150.0 * side, body.y);
        let target = &mut h.w.fighter_mut(b).body;
        (target.x, target.prev_x, target.y, target.prev_y) = (x, x, y, y);
        for _ in 0..20 {
            h.step(&[NO_INPUT; 2]);
        }

        let jab = InputState { x: side, attack: true, ..NO_INPUT };
        h.step(&[jab, NO_INPUT]);
        for _ in 0..15 {
            h.step(&[NO_INPUT; 2]);
            if h.w.fighter(a).hit.hitpause > 0.0 {
                break;
            }
        }
        assert!(h.w.fighter(a).hit.hitpause > 0.0, "the jab hit");
        let start = active_montage_name(&h.w, a).expect("first jab");
        assert_eq!(h.w.names.str(start), "Shaggy_NeutralAttack1_Montage");

        // Comp_Pawn_BranchManager InputTriggered_Event @4674-4864 replaces the window's stored press.
        let order = Order { btns: [Some(first), Some(last), None, None, None], len: 2, ..Order::default() };
        h.step(&[InputState { special: true, order: Some(order), ..jab }, NO_INPUT]);
        let queued = h.w.fighter(a).branching.queued.as_ref().expect("buffered during hitpause");
        assert_eq!(queued.press, QueuedBtn::Press(last));
        for _ in 0..20 {
            h.step(&[NO_INPUT; 2]);
            if active_montage_name(&h.w, a) != Some(start) {
                break;
            }
        }
        let follow = active_montage_name(&h.w, a).expect("a buffered follow-up");
        assert_eq!(h.w.names.str(follow), expected);
    }
}
