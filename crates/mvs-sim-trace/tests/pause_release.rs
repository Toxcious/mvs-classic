//! A buffered Special and its release reach ButtonStates in the same order during hitpause as in free play.

use mvs_sim::fighter::active_montage_name;
use mvs_sim::fighter::anim::QueuedBtn;
use mvs_sim::input::{AttackBtn, Btn, InputState, NO_INPUT, Order};
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

#[test]
fn releasing_one_special_binding_in_jab_hitpause_stops_the_buffered_charge() {
    let player =
        |team| MatchPlayer { character: Some("shaggy".to_owned()), team: Some(team), ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player(0), player(1)], ..MatchSetup::default() };
    for release_last in [false, true] {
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
        h.step(&[InputState { x: side, attack: true, ..NO_INPUT }, NO_INPUT]);
        for _ in 0..15 {
            h.step(&[NO_INPUT; 2]);
            if h.w.fighter(a).hit.hitpause > 0.0 {
                break;
            }
        }
        assert!(h.w.fighter(a).hit.hitpause > 0.0, "the jab hit");

        // Tap Special and hold Neutral Special. Swap the ordinary key's release and the neutral
        // key's press within the same device read. Both orders leave the physical level high.
        let held = InputState { special: true, ..NO_INPUT };
        let button = AttackBtn::Special;
        let order = Order {
            btns: [Some(Btn::Special), None, None, None, None],
            len: 1,
            repressed: (!release_last).then_some(button),
            ..Order::default()
        };
        let input = InputState {
            force_press: Some(button),
            force_dir: Some(4),
            force_release: release_last.then_some(button),
            order: Some(order),
            ..held
        };
        h.step(&[input, NO_INPUT]);
        let me = h.w.fighter(a);
        let queued = me.branching.queued.as_ref().expect("Special buffered during jab hitpause");
        assert_eq!(queued.press, QueuedBtn::Press(Btn::Special));
        assert_eq!(me.branching.button_states.unwrap_or(0) & 2 != 0, !release_last, "last Special event");

        // The builder reads the saved button state when its notify begins, after hitpause.
        let mut started = false;
        for _ in 0..40 {
            h.step(&[held, NO_INPUT]);
            started |= active_montage_name(&h.w, a).is_some_and(|m| h.w.names.str(m) == "Shaggy_RageBuilder_Montage");
        }
        assert!(started, "the jab branched to the charge");
        assert_eq!(h.w.fighter(a).rage.rage_charging, !release_last, "charge after hitpause");
    }
}
