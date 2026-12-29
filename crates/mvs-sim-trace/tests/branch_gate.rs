//! Comp_Pawn_BranchManager clears buffered windows when a branch is accepted, even when
//! BaseFighter's DoubleJumpAvailable or EvadeGate prevents the move.

use mvs_anim::montage::PROXY_NONE;
use mvs_sim::fighter::anim::{advance_montage, any_notify, open_windows, start_montage, window_press};
use mvs_sim::fighter::{control, moves, set_grounded};
use mvs_sim::input::{Btn, NO_INPUT};
use mvs_sim::registry::props::flag;
use mvs_sim::setup::{MatchPlayer, MatchSetup};
use mvs_sim_trace::harness;

fn gated_branch(button: Btn) {
    let player = MatchPlayer { character: Some("shaggy".to_owned()), bot: false, ..MatchPlayer::default() };
    let setup = MatchSetup { players: vec![player; 2], ..MatchSetup::default() };
    let Some(mut h) = harness::fresh(&setup, 1) else { return };
    for _ in 0..120 {
        h.step(&[NO_INPUT; 2]);
    }
    let f = h.fighter(0);
    let w = &mut h.w;
    set_grounded(w, f, false);
    w.fighter_mut(f).body.y += 600.0;
    w.fighter_mut(f).controls.inp.x = 1.0;
    if button == Btn::Jump {
        assert!(moves::try_jump(w, f));
    } else {
        assert!(control::try_dodge(w, f, false));
    }

    // Advance only the montage to overlap the immediate window with the second buffer.
    // No pawn ticks pass, so the first press's Delay is still running.
    let attack = w.lit("Shaggy_AirAttack_U_Montage");
    start_montage(w, f, attack, &PROXY_NONE, None);
    for _ in 0..20 {
        advance_montage(w, f, 0, 1.0);
    }
    let windows = open_windows(w, f, None);
    let immediate: Vec<_> =
        windows.iter().filter(|win| flag(&any_notify(w, f, win.n).unwrap().p, "Immediate")).map(|win| win.i).collect();
    assert!(!immediate.is_empty() && immediate.len() < windows.len());
    let before = w.fighter(f);
    assert!(!before.evade.evading);
    let used = (before.jump.jumps, before.air.air_evades, before.evade.evade_count);

    // BaseFighter BPI_StartJump @52-66 and BPI_EvadeFromBranch @118-141 both report success.
    assert!(window_press(w, f, button, false), "the immediate window takes the press");
    let after = w.fighter(f);
    assert_eq!(after.montages.montage.as_ref().map(|m| m.montage.name), Some(attack));
    assert_eq!((after.jump.jumps, after.air.air_evades, after.evade.evade_count), used);
    assert!(after.branching.queued.is_none(), "the buffered copy of the press is gone");

    // Comp_Pawn_BranchManager @7180-7372 routes both bot and player jumps through @7240.
    // The evade goes straight to @5768, so @5968-6036 clears the immediate window too.
    let left: Vec<_> = open_windows(w, f, None).into_iter().map(|win| win.i).collect();
    if button == Btn::Jump {
        assert_eq!(left, immediate);
    } else {
        assert!(left.is_empty());
    }
}

#[test]
fn gated_jump_keeps_only_the_immediate_window() {
    gated_branch(Btn::Jump);
}

#[test]
fn gated_dodge_clears_the_windows_without_stopping_the_attack() {
    gated_branch(Btn::Dodge);
}
